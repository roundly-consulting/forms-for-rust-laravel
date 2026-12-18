//! Review fixes: trashed submissions left alone by reviews, inputs read the way PHP reads them,
//! rules run on every engine, big result sets, uploads purged with their form, after-commit
//! failures, concurrent draft resumes, and `current_password`.

mod common;

use approvals_for_rust_laravel::GivesApprovals;
use common::{input, r, reviewer, submitter};
use forms_for_rust_laravel::events::{FormSubmitted, SubmissionApproved, SubmissionStatusChanged};
use forms_for_rust_laravel::{
    Draft, Form, FormSubmission, FormsError, Submission, SubmissionInput, SubmissionStatus, Submit, Upload, forms,
};
use laravel::event::{self, Event};
use laravel::model::Created;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test(app = common::create_reviewing)]
async fn a_decided_round_leaves_a_trashed_submission_alone(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let api = forms().await?;
    let result = api
        .submit(
            &form,
            Submit::new(input(json!({"contact": {"about": {"name": "Ann"}}}))).by(r(&sender)),
        )
        .await?;
    let submission = api.find_submission(&result.uuid).await?;
    let decider = reviewer().await?;
    api.review(&submission).requiring([r(&decider)]).open().await?;
    api.delete_submission(&api.find_submission(&result.uuid).await?, false)
        .await?;
    let events = event::fake()
        .only::<SubmissionStatusChanged>()
        .only::<SubmissionApproved>();
    decider.approve(&submission.model_ref(), None).await?;
    events.assert_nothing_dispatched();
    let stored = FormSubmission::query()
        .filter(FormSubmission::id.eq(submission.id))
        .first()
        .await?
        .unwrap_or_else(|| panic!("the trashed submission is gone"));
    assert_eq!(stored.status, SubmissionStatus::Pending);
    Ok(())
}

fn invalid_at(result: Result<impl std::fmt::Debug, FormsError>, path: &str) {
    match result {
        Err(FormsError::Invalid(errors)) => {
            let json = serde_json::to_value(&errors).unwrap_or_default();
            assert!(json.get(path).is_some(), "no error at {path}: {json}");
        }
        other => panic!("expected Invalid at {path}, got {other:?}"),
    }
}

#[laravel::test(app = common::create)]
async fn a_relative_date_past_any_calendar_is_invalid_not_a_panic(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    api.define("trip", "Trip")
        .public(true)
        .group("plan", "Plan", |group| {
            group.field("on", "On").date();
            group
                .field("after", "After")
                .rules(["after:today"], serde_json::Map::new());
        })
        .create()
        .await?;
    let form = api.find("trip").await?;
    for text in ["20000 years", "9223372036854775807 fortnights", "8000000 days"] {
        invalid_at(
            api.validate(&form, &input(json!({"trip": {"plan": {"on": text, "after": text}}})))
                .await,
            "trip.plan.on",
        );
    }
    Ok(())
}

/// A form whose `kind` is required and whose `vat` is required while `kind` is `business`.
async fn company() -> laravel::Result<Form> {
    let api = forms().await?;
    api.define("co", "Company")
        .public(true)
        .group("about", "About", |group| {
            group.field("kind", "Kind").required();
            group.field("vat", "VAT").required_when("kind", json!("business"), "=");
        })
        .create()
        .await?;
    Ok(api.find("co").await?)
}

#[laravel::test(app = common::create)]
async fn a_literal_dotted_key_is_not_read_as_the_field(_app: Application) -> laravel::Result<()> {
    let form = company().await?;
    let api = forms().await?;
    // The validator, the stored value and the conditions all ignore it, as PHP's `data_get` does.
    let literal = || input(json!({"co.about.kind": "business"}));
    invalid_at(api.validate(&form, &literal()).await, "co.about.kind");
    api.submit(&form, Submit::new(literal())).await?;
    let rows = Submission::query().get().await?;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.raw_value().is_null()), "{rows:?}");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn exists_and_unique_compare_ids_sent_as_text(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    let target = common::contact().await?;
    let id = target.id.to_string();
    api.define("pick", "Pick")
        .public(true)
        .group("one", "One", |group| {
            group
                .field("form", "Form")
                .rules(["exists:forms,id"], serde_json::Map::new());
            group
                .field("fresh", "Fresh")
                .rules(["unique:forms,id"], serde_json::Map::new());
            group
                .field("other", "Other")
                .rules([format!("unique:forms,key,{id},id")], serde_json::Map::new());
        })
        .create()
        .await?;
    let form = api.find("pick").await?;
    api.validate(
        &form,
        &input(json!({"pick": {"one": {"form": id, "fresh": "999999", "other": "contact"}}})),
    )
    .await?;
    api.validate(&form, &input(json!({"pick": {"one": {"form": target.id}}})))
        .await?;
    invalid_at(
        api.validate(&form, &input(json!({"pick": {"one": {"form": "999999", "fresh": id}}})))
            .await,
        "pick.one.form",
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_pattern_the_engine_cannot_run_is_refused_when_defined(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    let defined = api
        .define("pw", "Password")
        .group("set", "Set", |group| {
            group
                .field("new", "New")
                .rules([r"regex:/^(?=.*\d)(?=.*[A-Z]).{8,}$/"], serde_json::Map::new());
        })
        .create()
        .await;
    assert!(
        matches!(&defined, Err(FormsError::UnsupportedRule { rule }) if rule.starts_with("regex:")),
        "{defined:?}"
    );
    assert!(Form::query().first().await?.is_none());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_field_of_a_trashed_group_keeps_its_path(_app: Application) -> laravel::Result<()> {
    common::contact().await?;
    let api = forms().await?;
    let form = api.find("contact").await?;
    let group = form.groups.try_loaded().unwrap_or_default()[0].clone();
    let field = group.fields.try_loaded().unwrap_or_default()[0].clone();
    api.delete_group(&group, false).await?;
    assert_eq!(field.path().await?, format!("contact.about.{}", field.key));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn many_submissions_read_back_without_a_parameter_per_row(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    let sent = api
        .submit(
            &form,
            Submit::new(input(json!({"contact": {"about": {"name": "Ann"}}}))),
        )
        .await?;
    // 3 rows × 22,500 (150²): past PostgreSQL's and MySQL's 65,535 and SQLite's 32,766 bound
    // parameters. Two joined counts of 150 stay under MySQL's `cte_max_recursion_depth` (1,000).
    laravel::db::query!(
        "INSERT INTO submissions (uuid, sender_type, sender_id, form_id, group_id, field_id, value, status, \
         form_submission_id, created_at, updated_at) \
         SELECT s.uuid, s.sender_type, s.sender_id, s.form_id, s.group_id, s.field_id, s.value, s.status, \
         s.form_submission_id, s.created_at, s.updated_at \
         FROM submissions s CROSS JOIN (WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n \
         WHERE i < 150) SELECT a.i FROM n a CROSS JOIN n b) copies"
    )
    .statement()
    .await?;
    let read = api.submissions(&form).get().await?;
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].uuid, sent.uuid);
    assert_eq!(api.submissions(&form).count().await?, 1);
    assert_eq!(api.submissions(&form).approved().count().await?, 0);
    Ok(())
}

async fn resume_form() -> laravel::Result<Form> {
    let api = forms().await?;
    api.define("cv", "CV")
        .public(true)
        .group("apply", "Apply", |group| {
            group.field("name", "Name").rules(["max:10"], serde_json::Map::new());
            group.field("doc", "Doc").file();
        })
        .create()
        .await?;
    Ok(api.find("cv").await?)
}

#[laravel::test(app = common::create)]
async fn an_upload_never_stands_in_for_a_plain_value(_app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let form = resume_form().await?;
    let api = forms().await?;
    let sneaky = SubmissionInput::for_form("cv", [("apply.name", json!("x".repeat(100)))])
        .with_upload("cv.apply.name", Upload::from_bytes(b"1".to_vec(), "a.txt"));
    invalid_at(api.validate(&form, &sneaky).await, "cv.apply.name");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn force_deleting_a_form_purges_its_uploads(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let api = forms().await?;
    let mut paths = Vec::new();
    for key in ["a", "b", "c"] {
        api.define(key, "Uploads")
            .public(true)
            .group("g", "G", |group| {
                group.field("doc", "Doc").file();
            })
            .create()
            .await?;
        let form = api.find(key).await?;
        let upload = SubmissionInput::for_form(key, [("g.x", json!(1))]).with_upload(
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
        paths.push(media[0].original_path());
    }
    let form = api.find("a").await?;
    api.delete_form(&form, true).await?;
    let group = api.find("b").await?.groups.try_loaded().unwrap_or_default()[0].clone();
    api.delete_group(&group, true).await?;
    let field = api.find("c").await?.groups.try_loaded().unwrap_or_default()[0]
        .fields
        .try_loaded()
        .unwrap_or_default()[0]
        .clone();
    api.delete_field(&field, true).await?;
    for path in &paths {
        disk.assert_missing(path).await;
    }
    assert_eq!(Submission::query().count().await?, 0);
    assert_eq!(laravel::db::table("media").count().await?, 0);
    Ok(())
}

async fn host_listener_fails(_event: Event<Created<Submission>>) -> laravel::Result<()> {
    Err(laravel::Error::msg("host listener failed"))
}

fn failing_host_listener() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(host_listener_fails);
        })
        .create()
}

#[laravel::test(app = failing_host_listener)]
async fn a_failing_listener_after_the_commit_never_fails_a_stored_submission(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    let events = event::fake().only::<FormSubmitted>();
    let sent = api
        .submit(
            &form,
            Submit::new(input(json!({"contact": {"about": {"name": "Ann"}}}))),
        )
        .await?;
    assert_eq!(sent.field_count, 3);
    events.assert_dispatched_times::<FormSubmitted>(1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn concurrent_resumes_of_one_draft_leave_one_row_per_field(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let api = forms().await?;
    let named = |name: &str| input(json!({"contact": {"about": {"name": name}}}));
    let draft = api.draft(&form, Draft::new(named("Ann")).by(r(&sender))).await?;
    for _ in 0..5 {
        let (one, two) = tokio::join!(
            api.draft(&form, Draft::new(named("Bob")).by(r(&sender)).resuming(&draft.uuid)),
            api.draft(&form, Draft::new(named("Cy")).by(r(&sender)).resuming(&draft.uuid)),
        );
        // A loser may fail on the lock (a deadlock or serialization error); it never doubles rows.
        assert!(one.is_ok() || two.is_ok(), "{one:?} {two:?}");
        assert_eq!(Submission::query().count().await?, 3);
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn current_password_checks_the_given_hash(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    api.define("acct", "Account")
        .group("me", "Me", |group| {
            group
                .field("pw", "Password")
                .rules(["current_password"], serde_json::Map::new());
        })
        .create()
        .await?;
    let form = api.find("acct").await?;
    let hash = laravel::hash::make("secret").await?;
    let typed = |text: &str| input(json!({"acct": {"me": {"pw": text}}}));
    api.validate(&form, &typed("secret").with_current_password(hash.clone()))
        .await?;
    invalid_at(
        api.validate(&form, &typed("wrong").with_current_password(hash)).await,
        "acct.me.pw",
    );
    // No hash: a guest, which fails.
    invalid_at(api.validate(&form, &typed("secret")).await, "acct.me.pw");
    Ok(())
}

#[laravel::test(app = common::create_reviewing)]
async fn review_and_submission_take_a_model_or_a_uuid(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let decider = reviewer().await?;
    let api = forms().await?;
    let sent = api
        .submit(
            &form,
            Submit::new(input(json!({"contact": {"about": {"name": "Ann"}}}))).by(r(&sender)),
        )
        .await?;
    api.review(sent.uuid.as_str()).requiring([r(&decider)]).open().await?;
    let model = api.submission(sent.uuid.clone()).model().await?;
    assert!(model.is_pending_approval());
    assert_eq!(api.submission(&model).uuid(), sent.uuid);
    assert!(matches!(
        api.review("0193e6a4-0000-7000-8000-00000000ffff").open().await,
        Err(FormsError::SubmissionNotFound { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create)]
#[allow(clippy::unused_async)]
async fn disabled_reviews_name_the_env_setting(_app: Application) -> laravel::Result<()> {
    let message = FormsError::ReviewsDisabled.to_string();
    assert!(message.contains("FORMS_APPROVALS_ENABLED"), "{message}");
    package_toolkit_for_rust_laravel::locale::set("sk");
    let message = FormsError::ReviewsDisabled.to_string();
    package_toolkit_for_rust_laravel::locale::set("en");
    assert!(message.contains("FORMS_APPROVALS_ENABLED"), "{message}");
    Ok(())
}
