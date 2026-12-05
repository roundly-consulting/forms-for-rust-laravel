//! The recording fake: it still performs, and every assertion passes and fails as it should.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use common::{r, reviewer, submitter};
use forms_for_rust_laravel::{Draft, FieldAnswer, FormsApi, FormsFake, HasForms, OpenReview, Submit, forms};
use laravel::testing::prelude::*;
use serde_json::json;

fn fails(check: impl FnOnce()) -> bool {
    catch_unwind(AssertUnwindSafe(check)).is_err()
}

#[laravel::test(app = common::create)]
async fn a_fresh_fake_has_seen_nothing(app: Application) -> laravel::Result<()> {
    let fake = Arc::new(FormsFake::new());
    app.swap_as(fake.clone() as Arc<dyn FormsApi>);
    forms().await?;
    fake.assert_nothing_submitted();
    fake.assert_nothing_drafted();
    fake.assert_nothing_finalized();
    fake.assert_no_form_defined();
    fake.assert_no_form_created();
    fake.assert_no_form_updated();
    fake.assert_no_submission_created();
    fake.assert_nothing_synced();
    fake.assert_nothing_reviewed();
    fake.assert_submitted_count(0);
    fake.assert_not_submitted(None);
    assert!(fails(|| fake.assert_submitted(None)));
    assert!(fails(|| fake.assert_submitted_matching(None, |_, _| true)));
    assert!(fails(|| fake.assert_drafted(None)));
    assert!(fails(|| fake.assert_drafted_matching(None, |_, _| true)));
    assert!(fails(|| fake.assert_finalized(None)));
    assert!(fails(|| fake.assert_form_defined("x")));
    assert!(fails(|| fake.assert_form_created()));
    assert!(fails(|| fake.assert_form_created_matching(|_| true)));
    assert!(fails(|| fake.assert_form_updated("x")));
    assert!(fails(|| fake.assert_submission_created()));
    assert!(fails(|| fake.assert_submission_created_matching(|_| true)));
    assert!(fails(|| fake.assert_synced()));
    assert!(fails(|| fake.assert_review_opened()));
    assert!(fails(|| fake.assert_review_opened_matching(|_, _| true)));
    assert!(fails(|| fake.assert_submitted_count(1)));
    Ok(())
}

fn create_reviewing() -> Application {
    common::create_reviewing()
}

#[laravel::test(app = create_reviewing)]
async fn the_fake_records_every_call_through_the_helper(app: Application) -> laravel::Result<()> {
    let fake = Arc::new(FormsFake::new());
    app.swap_as(fake.clone() as Arc<dyn FormsApi>);

    let form = common::contact().await?;
    fake.assert_form_defined("contact");
    fake.assert_form_created_matching(|created| created.key == "contact");
    assert_eq!(fake.created().len(), 1);

    let api = forms().await?;
    let update = api.update("contact").await?.name("Contact us");
    update.save().await?;
    fake.assert_form_updated("contact");
    api.sync(Some(vec![api.update("contact").await?.to_data()])).await?;
    fake.assert_synced();

    let sender = submitter().await?;
    let input = common::input(json!({"contact": {"about": {"name": "Ann", "email": "ann@example.com", "age": 41}}}));
    let validated = api.validate(&form, &input).await?;
    let submitted = sender.submit_to(&form, validated, false).await?;
    fake.assert_submitted(Some(&form));
    fake.assert_submitted_matching(Some(&form), |result, _| result.uuid == submitted.uuid);
    fake.assert_submitted_count(1);
    assert_eq!(fake.submitted()[0].sender, Some(r(&sender)));
    let other = api.define("other", "Other").create().await?;
    fake.assert_not_submitted(Some(&other));
    assert!(fails(|| fake.assert_not_submitted(Some(&form))));
    assert!(fails(|| fake.assert_nothing_submitted()));

    let draft = api.draft(&form, Draft::new(input.clone()).by(r(&sender))).await?;
    fake.assert_drafted(Some(&form));
    fake.assert_drafted_matching(None, |result, _| result.uuid == draft.uuid);
    assert_eq!(fake.drafted().len(), 1);
    api.finalize(&draft.uuid, false).await?;
    fake.assert_finalized(Some(&draft.uuid));
    fake.assert_finalized(None);
    assert!(fails(|| fake.assert_finalized(Some("other"))));

    let found = api.find("contact").await?;
    let field = found.groups.try_loaded().unwrap_or_default()[0]
        .fields
        .try_loaded()
        .unwrap_or_default()[0]
        .clone();
    api.create_submission(&field, FieldAnswer::new(json!({"value": "x"})))
        .await?;
    fake.assert_submission_created();
    fake.assert_submission_created_matching(|row| row.field_id == field.id);

    let decider = reviewer().await?;
    let aggregate = api.find_submission(&submitted.uuid).await?;
    api.open_review(&aggregate, OpenReview::new([r(&decider)])).await?;
    fake.assert_review_opened();
    fake.assert_review_opened_matching(|_, submission| submission.uuid == aggregate.uuid);
    assert_eq!(fake.reviewed().len(), 1);

    assert_eq!(api.query_submissions(&api.submissions(&found)).await?.len(), 3);
    let group = found.groups.try_loaded().unwrap_or_default()[0].clone();
    api.delete_field(&field, false).await?;
    api.restore_field(&field).await?;
    api.delete_group(&group, false).await?;
    api.restore_group(&group).await?;
    api.delete_form(&other, false).await?;
    api.restore_form(&other).await?;
    assert!(
        api.create(api.update("contact").await?.to_data()).await.is_err(),
        "the key is taken"
    );
    let _ = Submit::new(common::input(json!({})));
    Ok(())
}
