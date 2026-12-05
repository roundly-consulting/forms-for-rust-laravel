//! Uploads: stored in the submission row's attachment bucket, served by signed URLs while
//! private, validated again when a draft is finalized, purged with the row.

mod common;

use common::{r, submitter};
use forms_for_rust_laravel::{
    Draft, Form, FormsError, MediaFileResolver, Submission, SubmissionInput, Submit, Upload, forms,
};
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

fn png() -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(PNG)
        .unwrap_or_default()
}

fn pdf() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec()
}

async fn job_form() -> laravel::Result<Form> {
    let api = forms().await?;
    api.define("job", "Job")
        .public(true)
        .group("apply", "Apply", |group| {
            group.field("name", "Name").required();
            group
                .field("cv", "CV")
                .file()
                .rules(["required", "mimes:pdf"], serde_json::Map::new());
            group.field("photo", "Photo").r#type("image");
        })
        .create()
        .await?;
    Ok(api.find("job").await?)
}

fn application(cv: Vec<u8>, name: &str) -> SubmissionInput {
    SubmissionInput::for_form("job", [("apply.name", json!("Ann"))])
        .with_upload("job.apply.cv", Upload::from_bytes(cv, name))
        .with_upload("job.apply.photo", Upload::from_bytes(png(), "me.png"))
}

fn field(form: &Form, key: &str) -> forms_for_rust_laravel::Field {
    form.groups.try_loaded().unwrap_or_default()[0]
        .fields
        .try_loaded()
        .unwrap_or_default()
        .iter()
        .find(|field| field.key == key)
        .cloned()
        .unwrap_or_else(|| panic!("no field {key}"))
}

#[laravel::test(app = common::create)]
async fn an_upload_lands_privately_and_is_served_signed(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let form = job_form().await?;
    let sender = submitter().await?;
    let api = forms().await?;
    let input = api.validate(&form, &application(pdf(), "cv.pdf")).await?;
    let result = api.submit(&form, Submit::new(input).by(r(&sender))).await?;
    assert_eq!(result.field_count, 3);

    let cv = field(&form, "cv");
    let row = Submission::query()
        .filter(Submission::field_id.eq(cv.id))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no row"))?;
    assert!(row.has_attachments().await?);
    let media = row.attachments().await?;
    assert_eq!(media.len(), 1);
    assert_eq!(media[0].disk, "local");
    disk.assert_exists(&media[0].original_path()).await;
    assert_eq!(row.raw_value(), json!(media[0].uuid.to_string()));
    assert_eq!(Submission::attachment_bucket(), "attachment");

    let url = row.attachment_url("").await?.unwrap_or_default();
    assert!(url.contains("signature="), "{url}");
    assert_eq!(row.attachment_urls("").await?.len(), 1);
    assert!(row.attachment_temporary_url("").await?.is_some());
    assert!(MediaFileResolver::url(&cv, Some(&r(&sender)), "").await?.is_some());
    assert!(MediaFileResolver::temporary_url(&cv, None, "").await?.is_some());
    assert_eq!(
        cv.resolver().await?.from_storage(&cv, None).await?,
        json!(media[0].uuid.to_string())
    );

    // A row without uploads has no URL.
    let name_row = Submission::query()
        .filter(Submission::field_id.eq(field(&form, "name").id))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no row"))?;
    assert_eq!(name_row.attachment_url("").await?, None);
    assert_eq!(name_row.attachment_temporary_url("").await?, None);
    assert_eq!(MediaFileResolver::url(&field(&form, "name"), None, "").await?, None);

    // Deleting the row purges its uploads.
    row.delete().await?;
    disk.assert_missing(&media[0].original_path()).await;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_upload_of_the_wrong_kind_is_refused(_app: Application) -> laravel::Result<()> {
    let form = job_form().await?;
    match forms().await?.validate(&form, &application(png(), "cv.png")).await {
        Err(FormsError::Invalid(invalid)) => {
            assert_eq!(
                invalid.errors()["job.apply.cv"],
                ["The CV field must be a file of type: pdf."]
            );
        }
        other => panic!("expected the message, got {other:?}"),
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_drafted_upload_is_validated_again_when_finalized(_app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let form = job_form().await?;
    let api = forms().await?;
    let good = api.draft(&form, Draft::new(application(pdf(), "cv.pdf"))).await?;
    // Resuming replaces the draft's rows and their uploads.
    let good = api
        .draft(
            &form,
            Draft::new(application(pdf(), "cv2.pdf")).resuming(good.uuid.clone()),
        )
        .await?;
    api.finalize(&good.uuid, false).await?;
    let assembled = api.submission(&good.uuid).get().await?;
    assert!(
        matches!(&assembled.values["cv"], attributes_for_rust_laravel::AttributeValue::String(uuid) if !uuid.is_empty())
    );

    let bad = api.draft(&form, Draft::new(application(png(), "cv.png"))).await?;
    assert!(matches!(
        api.finalize(&bad.uuid, false).await,
        Err(FormsError::Invalid(_))
    ));
    let missing = api
        .draft(
            &form,
            Draft::new(SubmissionInput::for_form("job", [("apply.name", "Bo")])),
        )
        .await?;
    assert!(matches!(
        api.finalize(&missing.uuid, false).await,
        Err(FormsError::Invalid(_))
    ));
    Ok(())
}

fn create_public() -> Application {
    common::create_with(&[
        ("FORMS_MEDIA_VISIBILITY", "public"),
        ("FORMS_MEDIA_BUCKET", "files"),
        ("FORMS_MEDIA_ACCEPTED_MIME_TYPES", "application/pdf"),
        ("FORMS_MEDIA_MAX_FILE_SIZE", "4096"),
        ("FORMS_MEDIA_RESPONSIVE_WIDTHS", "8,16"),
        ("FORMS_MEDIA_TEMPORARY_URL_LIFETIME", "5"),
    ])
}

#[laravel::test(app = create_public)]
async fn public_uploads_use_plain_urls_and_the_bucket_settings(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let api = forms().await?;
    api.define("docs", "Docs")
        .public(true)
        .group("g", "G", |group| {
            group.field("doc", "Doc").file();
        })
        .create()
        .await?;
    let form = api.find("docs").await?;
    let input = SubmissionInput::new().with_upload("docs.g.doc", Upload::from_bytes(pdf(), "a.pdf"));
    api.submit(&form, Submit::new(input)).await?;
    let row = Submission::query()
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no row"))?;
    assert_eq!(Submission::attachment_bucket(), "files");
    let media = row.attachments().await?;
    disk.assert_exists(&media[0].original_path()).await;
    let url = row.attachment_url("").await?.unwrap_or_default();
    assert!(!url.contains("signature="), "{url}");

    // The bucket refuses a type it doesn't accept.
    let refused = api
        .submit(
            &form,
            Submit::new(SubmissionInput::new().with_upload("docs.g.doc", Upload::from_bytes(png(), "a.png"))),
        )
        .await;
    assert!(
        refused.as_ref().err().and_then(FormsError::media).is_some(),
        "{refused:?}"
    );
    let _: Value = json!(null);
    Ok(())
}
