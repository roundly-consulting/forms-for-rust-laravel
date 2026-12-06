//! Submissions: validate, submit, drafts resumed and finalized, direct rows, the query, the
//! handle, the host trait, and untrusted senders.

mod common;

use attributes_for_rust_laravel::AttributeValue;
use common::{input, r, submitter};
use forms_for_rust_laravel::events::FormSubmitted;
use forms_for_rust_laravel::{
    Draft, FieldAnswer, FormSubmission, FormsError, HasForms, Submission, SubmissionHandle, SubmissionInput,
    SubmissionStatus, Submit, forms,
};
use laravel::event;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

fn ann() -> SubmissionInput {
    input(json!({"contact": {"about": {"name": "Ann", "email": "ann@example.com", "age": "41"}}}))
}

#[laravel::test(app = common::create)]
async fn a_submission_is_stored_and_read_back_typed(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let events = event::fake().only::<FormSubmitted>();
    let api = forms().await?;
    let result = api.submit(&form, Submit::new(ann()).by(r(&sender))).await?;
    assert_eq!(result.field_count, 3);
    events.assert_dispatched_where::<FormSubmitted>(|event| event.uuid == result.uuid && event.field_count == 3);

    let rows = Submission::query().get().await?;
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|row| row.status == Some(SubmissionStatus::Final) && !row.is_draft())
    );
    assert_eq!(rows[0].sender(), Some(r(&sender)));
    assert_eq!(sender.form_submissions().count().await?, 3);

    let assembled = api.submission(&result.uuid).get().await?;
    assert_eq!(assembled.values["age"], AttributeValue::Int(41));
    assert_eq!(
        assembled.value("missing", AttributeValue::Int(1)),
        AttributeValue::Int(1)
    );
    assert_eq!(assembled.sender(), Some(r(&sender)));
    let aggregate = api.find_submission(&result.uuid).await?;
    assert_eq!(aggregate.status, SubmissionStatus::Final);
    assert_eq!(aggregate.sender(), Some(r(&sender)));
    assert!(!aggregate.is_draft() && !aggregate.is_pending_approval());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_closed_form_takes_nothing_unless_bypassed(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let api = forms().await?;
    let closed = api
        .define("closed", "Closed")
        .group("g", "G", |group| {
            group.field("f", "F");
        })
        .create()
        .await?;
    let past: Timestamp = "2000-01-01T00:00:00Z".parse()?;
    let expired = api.define("old", "Old").public(true).expires_at(past).create().await?;
    for form in [&closed, &expired] {
        assert!(matches!(
            api.submit(form, Submit::new(SubmissionInput::new())).await,
            Err(FormsError::SubmissionClosed { .. })
        ));
        assert!(matches!(
            api.draft(form, Draft::new(SubmissionInput::new())).await,
            Err(FormsError::SubmissionClosed { .. })
        ));
    }
    let stored = api
        .submit(&closed, Submit::new(SubmissionInput::new()).bypass_closed())
        .await?;
    assert_eq!(stored.field_count, 1);
    // A draft without rows is no draft, as in PHP.
    let empty = api
        .draft(&expired, Draft::new(SubmissionInput::new()).bypass_closed())
        .await?;
    assert!(matches!(
        api.finalize(&empty.uuid, true).await,
        Err(FormsError::DraftNotFound { .. })
    ));
    let drafted = api
        .draft(&closed, Draft::new(SubmissionInput::new()).bypass_closed())
        .await?;
    assert!(matches!(
        api.finalize(&drafted.uuid, false).await,
        Err(FormsError::SubmissionClosed { .. })
    ));
    api.finalize(&drafted.uuid, true).await?;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_draft_is_resumed_then_finalized(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let api = forms().await?;
    let draft = api
        .draft(
            &form,
            Draft::new(input(json!({"contact": {"about": {"name": "Bo"}}}))).by(r(&sender)),
        )
        .await?;
    assert_eq!(api.find_submission(&draft.uuid).await?.status, SubmissionStatus::Draft);
    assert!(api.submissions(&form).get().await?.is_empty(), "drafts are hidden");

    // Someone else can't resume it; an unknown or malformed uuid isn't a draft.
    let other = submitter().await?;
    for (uuid, by) in [
        (draft.uuid.clone(), Some(r(&other))),
        (draft.uuid.clone(), None),
        ("not-a-uuid".to_owned(), Some(r(&sender))),
    ] {
        let mut resume = Draft::new(SubmissionInput::new()).resuming(uuid);
        resume.sender = by;
        assert!(matches!(
            api.draft(&form, resume).await,
            Err(FormsError::DraftNotFound { .. })
        ));
    }

    let resumed = api
        .draft(&form, Draft::new(ann()).by(r(&sender)).resuming(draft.uuid.clone()))
        .await?;
    assert_eq!(resumed.uuid, draft.uuid);
    assert_eq!(Submission::query().filter(Submission::drafts()).count().await?, 3);

    // Finalizing validates the stored values.
    let invalid = api
        .draft(
            &form,
            Draft::new(input(json!({"contact": {"about": {"email": "x"}}}))).by(r(&sender)),
        )
        .await?;
    assert!(matches!(
        api.finalize(&invalid.uuid, false).await,
        Err(FormsError::Invalid(_))
    ));

    let handle = api.submission(&draft.uuid);
    assert_eq!(handle.uuid(), draft.uuid);
    let finalized = handle.finalize(false).await?;
    assert_eq!(finalized.uuid, draft.uuid);
    assert_eq!(api.find_submission(&draft.uuid).await?.status, SubmissionStatus::Final);
    assert!(matches!(
        api.finalize(&draft.uuid, false).await,
        Err(FormsError::DraftNotFound { .. })
    ));
    assert!(matches!(
        api.finalize("nope", false).await,
        Err(FormsError::DraftNotFound { .. })
    ));
    assert_eq!(api.submissions(&form).count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn direct_rows_join_a_final_submission(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    let form = api.find(&form.key).await?;
    let fields: Vec<_> = form.groups.try_loaded().unwrap_or_default()[0]
        .fields
        .try_loaded()
        .unwrap_or_default()
        .to_vec();
    let sender = submitter().await?;
    let first = api
        .create_submission(&fields[0], FieldAnswer::new(json!({"value": "Ann"})).by(r(&sender)))
        .await?;
    let uuid = first.uuid.to_string();
    api.create_submission(
        &fields[2],
        FieldAnswer::new(json!({"value": "41"})).joining(uuid.clone()),
    )
    .await?;
    let assembled = api.submissions(&form).where_uuid(uuid.clone()).first().await?;
    assert_eq!(assembled.map(|submission| submission.values.len()), Some(2));
    assert_eq!(
        first.typed_value_for(&fields[0]),
        AttributeValue::String("Ann".to_owned())
    );
    assert_eq!(first.raw_value(), json!("Ann"));

    // A draft or another form's submission can't be joined.
    let draft = api.draft(&form, Draft::new(ann())).await?;
    assert!(matches!(
        api.create_submission(&fields[0], FieldAnswer::new(json!({"value": 1})).joining(draft.uuid))
            .await,
        Err(FormsError::SubmissionNotFound { .. })
    ));
    assert!(matches!(
        api.create_submission(&fields[0], FieldAnswer::new(json!({"value": 1})).joining("junk"))
            .await,
        Err(FormsError::SubmissionNotFound { .. })
    ));
    let closed = api.define("closed", "Closed").group("g", "G", |group| {
        group.field("f", "F");
    });
    let closed = closed.create().await?;
    let closed = api.find(&closed.key).await?;
    let field = closed.groups.try_loaded().unwrap_or_default()[0]
        .fields
        .try_loaded()
        .unwrap_or_default()[0]
        .clone();
    assert!(matches!(
        api.create_submission(&field, FieldAnswer::new(json!({"value": 1})))
            .await,
        Err(FormsError::SubmissionClosed { .. })
    ));
    api.create_submission(&field, FieldAnswer::new(json!({"value": 1})).bypass_closed())
        .await?;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_query_narrows_and_orders(app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    let (ann_sender, bo_sender) = (submitter().await?, submitter().await?);
    app.travel_to("2026-01-01T09:00:00Z".parse::<Timestamp>()?);
    let first = api.submit(&form, Submit::new(ann()).by(r(&ann_sender))).await?;
    app.travel_to("2026-01-01T10:00:00Z".parse::<Timestamp>()?);
    let second = api.submit(&form, Submit::new(ann()).by(r(&bo_sender))).await?;
    let draft = api.draft(&form, Draft::new(ann()).by(r(&ann_sender))).await?;

    let latest = api.submissions(&form).latest().get().await?;
    assert_eq!(
        latest.iter().map(|s| s.uuid.as_str()).collect::<Vec<_>>(),
        [second.uuid.as_str(), first.uuid.as_str()]
    );
    let oldest = api.submissions(&form).oldest().first().await?;
    assert_eq!(oldest.map(|s| s.uuid), Some(first.uuid.clone()));
    let mine = api
        .submissions(&form)
        .for_sender(r(&ann_sender))
        .with_drafts(true)
        .get()
        .await?;
    assert_eq!(mine.len(), 2);
    assert!(mine.iter().any(|s| s.uuid == draft.uuid));
    assert_eq!(api.submissions(&form).pending_approval().count().await?, 0);
    assert_eq!(api.submissions(&form).approved().count().await?, 0);
    assert_eq!(api.submissions(&form).rejected().count().await?, 0);
    assert!(api.submissions(&form).where_uuid("nope").first().await?.is_none());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_host_trait_submits_and_drafts_as_itself(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let result = sender.submit_to(&form, ann(), false).await?;
    assert_eq!(
        forms().await?.find_submission(&result.uuid).await?.sender(),
        Some(sender.as_sender())
    );
    let draft = sender.draft_to(&form, ann(), None, false).await?;
    let resumed = sender.draft_to(&form, ann(), Some(draft.uuid.clone()), false).await?;
    assert_eq!(resumed.uuid, draft.uuid);
    assert_eq!(sender.form_submissions().count().await?, 6);
    Ok(())
}

// Integer senders; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` builds.
#[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
#[laravel::test(app = common::create)]
async fn a_sender_key_must_be_an_integer(_app: Application) -> laravel::Result<()> {
    use package_toolkit_for_rust_laravel::reference::ModelRef;

    let form = common::contact().await?;
    let api = forms().await?;
    let canonical = api
        .submit(&form, Submit::new(ann()).by(ModelRef::new("submitter", "5")))
        .await?;
    let aggregate = api.find_submission(&canonical.uuid).await?;
    assert_eq!(aggregate.sender_id, Some(5));
    // Only the canonical spelling names a key: `05`, `+5`, ` 5` and `-5` aren't key 5.
    for key in ["abc", "", "1.5", "99999999999999999999", "05", "+5", " 5", "-5"] {
        assert!(matches!(
            api.submit(&form, Submit::new(ann()).by(ModelRef::new("submitter", key)))
                .await,
            Err(FormsError::UnsupportedKey(_))
        ));
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn untrusted_input_is_refused_without_panicking(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    for junk in [
        json!(null),
        json!([1, 2]),
        json!({"contact": "x"}),
        json!({"contact": {"about": [1]}}),
        json!({"contact": {"about": {"name": {"deep": [1, {"x": null}]}, "email": 5, "age": [true]}}}),
        json!({"contact": {"about": {"name": "x".repeat(10_000), "email": "a@b.c"}}}),
    ] {
        let outcome = api.validate(&form, &input(junk.clone())).await;
        assert!(matches!(outcome, Ok(_) | Err(FormsError::Invalid(_))), "{junk}");
    }
    assert!(matches!(
        api.find_submission("x").await,
        Err(FormsError::SubmissionNotFound { .. })
    ));
    assert!(matches!(
        SubmissionHandle::new("0193e6a4-0000-7000-8000-00000000ffff")
            .model()
            .await,
        Err(FormsError::SubmissionNotFound { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn input_helpers_read_paths(_app: Application) -> laravel::Result<()> {
    let flat = SubmissionInput::for_form("contact", [("about.name", json!("Ann")), ("about.tags", json!(["a"]))]);
    assert_eq!(flat.input("contact.about.name"), Some(&json!("Ann")));
    assert_eq!(flat.input("contact.about.missing"), None);
    assert_eq!(flat.values().len(), 1);
    let upload = forms_for_rust_laravel::Upload::from_bytes(b"hello".to_vec(), "Note.TXT");
    assert_eq!(upload.client_extension(), "TXT");
    assert_eq!(upload.size(), 5);
    assert_eq!(upload.bytes(), b"hello");
    assert!(format!("{upload:?}").contains("Note.TXT"));
    let with = flat.with_upload("contact.about.cv", upload);
    assert_eq!(
        with.file("contact.about.cv").map(forms_for_rust_laravel::Upload::name),
        Some("Note.TXT")
    );
    assert_eq!(with.uploads().len(), 1);
    assert_eq!(with.all_json()["contact"]["about"]["cv"], json!({"upload": "Note.TXT"}));
    let aggregate = FormSubmission::factory().pending().create().await?;
    assert!(aggregate.is_pending_approval());
    assert_ne!(SubmissionHandle::of(aggregate.clone()).uuid(), "");
    let row = Submission::factory().draft().create().await?;
    assert!(row.is_draft());
    let row = Submission::factory().final_row().create().await?;
    assert!(!row.is_draft());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_submission_is_trashed_restored_and_deleted_for_good(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    let result = api.submit(&form, Submit::new(ann())).await?;
    let submission = api.find_submission(&result.uuid).await?;

    api.delete_submission(&submission, false).await?;
    assert!(matches!(
        api.find_submission(&result.uuid).await,
        Err(FormsError::SubmissionNotFound { .. })
    ));
    assert_eq!(
        api.submissions(&form).get().await?,
        [] as [forms_for_rust_laravel::AssembledSubmission; 0]
    );
    assert_eq!(Submission::query().filter(Submission::kept()).count().await?, 0);
    let trashed = FormSubmission::query()
        .filter(FormSubmission::id.eq(submission.id))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("gone"))?;
    assert!(trashed.deleted_at.is_some());

    let restored = api.restore_submission(&trashed).await?;
    assert!(restored.deleted_at.is_none());
    assert_eq!(api.restore_submission(&restored).await?.id, restored.id);
    assert_eq!(api.submissions(&form).count().await?, 1);

    api.delete_submission(&restored, true).await?;
    assert_eq!(FormSubmission::query().count().await?, 0);
    assert_eq!(Submission::query().count().await?, 0);
    Ok(())
}
