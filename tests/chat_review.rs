//! Regression pins for the claude.ai chat review (2026-12-15).

mod common;

use forms_for_rust_laravel::{
    Draft, FieldAnswer, Form, FormsError, Submission, SubmissionInput, Submit, Upload, forms,
};
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::{Map, json};

/// A form `docs` whose group `g` holds a file field `doc`, with one submission storing an upload;
/// the upload's path.
async fn submitted_upload(key: &str) -> laravel::Result<(Form, String)> {
    let api = forms().await?;
    api.define(key, "Uploads")
        .public(true)
        .group("g", "G", |group| {
            group.field("doc", "Doc").file();
        })
        .create()
        .await?;
    let form = api.find(key).await?;
    let upload = SubmissionInput::new().with_upload(
        format!("{key}.g.doc"),
        Upload::from_bytes(b"%PDF-1.4".to_vec(), "a.pdf"),
    );
    api.submit(&form, Submit::new(upload)).await?;
    let row = Submission::query()
        .filter(Submission::form_id.eq(form.id))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no row"))?;
    let media = row.attachments().await?;
    assert_eq!(media.len(), 1);
    Ok((form, media[0].original_path()))
}

#[laravel::test(app = common::create)]
async fn f2_a_model_delete_purges_the_submissions_with_their_uploads(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (form, form_path) = submitted_upload("a").await?;
    let (group_form, group_path) = submitted_upload("b").await?;
    let (field_form, field_path) = submitted_upload("c").await?;

    form.delete().await?;
    let group = group_form.groups.try_loaded().unwrap_or_default()[0].clone();
    group.delete().await?;
    let field = field_form.groups.try_loaded().unwrap_or_default()[0]
        .fields
        .try_loaded()
        .unwrap_or_default()[0]
        .clone();
    field.delete().await?;

    for path in [&form_path, &group_path, &field_path] {
        disk.assert_missing(path).await;
    }
    assert_eq!(Submission::query().count().await?, 0);
    assert_eq!(laravel::db::table("media").count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn f2_a_row_deleted_without_model_events_still_drops_its_uploads(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (form, path) = submitted_upload("a").await?;
    let row = Submission::query()
        .filter(Submission::form_id.eq(form.id))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no row"))?;
    laravel::model::without_events(async move { row.delete().await }).await?;

    disk.assert_missing(&path).await;
    assert_eq!(laravel::db::table("media").count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn f3_resuming_a_trashed_draft_is_not_found(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    let draft = api.draft(&form, Draft::new(common::input(json!({})))).await?;
    api.delete_submission(&api.find_submission(&draft.uuid).await?, false)
        .await?;

    let resumed = api
        .draft(&form, Draft::new(common::input(json!({}))).resuming(draft.uuid.clone()))
        .await;
    assert!(
        matches!(&resumed, Err(FormsError::DraftNotFound { uuid }) if *uuid == draft.uuid),
        "{resumed:?}"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn f4_joining_a_trashed_submission_is_not_found(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    let result = api
        .submit(
            &form,
            Submit::new(common::input(json!({"contact": {"about": {"name": "Ann"}}}))),
        )
        .await?;
    api.delete_submission(&api.find_submission(&result.uuid).await?, false)
        .await?;
    let form = api.find(&form.key).await?;
    let field = form.groups.try_loaded().unwrap_or_default()[0]
        .fields
        .try_loaded()
        .unwrap_or_default()[0]
        .clone();

    let joined = api
        .create_submission(
            &field,
            FieldAnswer::new(json!({"value": "x"})).joining(result.uuid.clone()),
        )
        .await;
    assert!(
        matches!(&joined, Err(FormsError::SubmissionNotFound { uuid }) if *uuid == result.uuid),
        "{joined:?}"
    );
    Ok(())
}

/// Defines `f5` with one field `g.x` holding `rules`.
async fn define(rules: &[&str]) -> Result<Form, FormsError> {
    forms()
        .await
        .map_err(FormsError::from)?
        .define("f5", "F5")
        .group("g", "G", |group| {
            group.field("x", "X").rules(rules.iter().copied(), Map::new());
        })
        .create()
        .await
}

#[laravel::test(app = common::create)]
async fn f5_a_rule_the_validator_cant_run_is_refused_when_defined(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    for rules in [
        &["email:rfc,dns"][..],
        &["email:spoof"],
        &["requird"],
        &["timezone:mars"],
    ] {
        let refused = define(rules).await;
        assert!(
            matches!(&refused, Err(FormsError::UnsupportedRule { rule }) if rule == rules[0]),
            "{rules:?}: {refused:?}"
        );
    }
    for rules in [&["max"][..], &["required_if:a"], &["between:1"]] {
        let refused = define(rules).await;
        assert!(
            matches!(&refused, Err(FormsError::InvalidRule { .. })),
            "{rules:?}: {refused:?}"
        );
    }
    assert_eq!(Form::query().count().await?, 0);

    // Updating a form checks its rules too.
    let form = common::contact().await?;
    let updated = api
        .update(&form.key)
        .await?
        .group("about", "About", |group| {
            group.field("name", "Name").rules(["requird"], Map::new());
        })
        .save()
        .await;
    assert!(
        matches!(updated, Err(FormsError::UnsupportedRule { .. })),
        "{updated:?}"
    );

    // What the validator runs still defines.
    let form = define(&[
        "required",
        "email:rfc,filter",
        "max:5",
        "timezone:per_country,SK",
        "nullable",
    ])
    .await?;
    let input = SubmissionInput::for_form("f5", [("g.x", "a@b.sk")]);
    api.validate(&form, &input)
        .await
        .map(|_| ())
        .or_else(|error| match error {
            FormsError::Invalid(_) => Ok(()),
            other => Err(other),
        })?;
    Ok(())
}
