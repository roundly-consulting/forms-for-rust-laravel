//! Reviews through the approvals engine: opening a round, the status it moves, and the events.

mod common;

use approvals_for_rust_laravel::{ApprovalRule, GivesApprovals};
use common::{r, reviewer, submitter};
use forms_for_rust_laravel::events::{SubmissionApproved, SubmissionRejected, SubmissionStatusChanged};
use forms_for_rust_laravel::{Draft, FormSubmission, FormsError, OpenReview, SubmissionStatus, Submit, forms};
use laravel::event;
use laravel::testing::prelude::*;
use serde_json::json;

async fn submitted() -> laravel::Result<FormSubmission> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let api = forms().await?;
    let result = api
        .submit(
            &form,
            Submit::new(common::input(json!({"contact": {"about": {"name": "Ann"}}}))).by(r(&sender)),
        )
        .await?;
    Ok(api.find_submission(&result.uuid).await?)
}

#[laravel::test(app = common::create_reviewing)]
async fn an_approved_round_approves_the_submission(_app: Application) -> laravel::Result<()> {
    let submission = submitted().await?;
    let events = event::fake()
        .only::<SubmissionStatusChanged>()
        .only::<SubmissionApproved>()
        .only::<SubmissionRejected>();
    let decider = reviewer().await?;
    let api = forms().await?;
    api.review(&submission)
        .requiring([r(&decider)])
        .unanimous()
        .open()
        .await?;
    assert!(
        api.find_submission(&submission.uuid.to_string())
            .await?
            .is_pending_approval()
    );
    assert_eq!(
        api.submissions(&submission_form(&submission).await?)
            .pending_approval()
            .count()
            .await?,
        1
    );
    decider.approve(&submission.model_ref(), None).await?;
    let approved = api.find_submission(&submission.uuid.to_string()).await?;
    assert!(approved.is_approved());
    events.assert_dispatched_times::<SubmissionStatusChanged>(2);
    events.assert_dispatched_where::<SubmissionApproved>(|event| event.submission.status == SubmissionStatus::Approved);
    events.assert_not_dispatched::<SubmissionRejected>();

    // A second decision moves nothing.
    decider.approve(&submission.model_ref(), None).await.ok();
    events.assert_dispatched_times::<SubmissionStatusChanged>(2);
    Ok(())
}

async fn submission_form(submission: &FormSubmission) -> laravel::Result<forms_for_rust_laravel::Form> {
    forms_for_rust_laravel::Form::query()
        .filter(forms_for_rust_laravel::Form::id.eq(submission.form_id))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no form"))
}

#[laravel::test(app = common::create_reviewing)]
async fn a_rejected_round_names_the_rejecting_reviewer(_app: Application) -> laravel::Result<()> {
    let submission = submitted().await?;
    let events = event::fake().only::<SubmissionRejected>();
    let (first, second) = (reviewer().await?, reviewer().await?);
    forms()
        .await?
        .open_review(
            &submission,
            OpenReview {
                approvers: vec![r(&first), r(&second)],
                rule: ApprovalRule::Unanimous,
                quorum: None,
            },
        )
        .await?;
    second.reject(&submission.model_ref(), Some("no".to_owned())).await?;
    events.assert_dispatched_where::<SubmissionRejected>(|event| event.actor == Some(r(&second)));
    let rejected = forms().await?.find_submission(&submission.uuid.to_string()).await?;
    assert!(rejected.is_rejected());
    Ok(())
}

#[laravel::test(app = common::create_reviewing)]
async fn quorum_and_weighted_rounds_are_set_up(_app: Application) -> laravel::Result<()> {
    let submission = submitted().await?;
    let (first, second) = (reviewer().await?, reviewer().await?);
    let request = forms()
        .await?
        .submission(&submission.uuid.to_string())
        .review()
        .await?
        .requiring([r(&first), r(&second)])
        .quorum(1)
        .open()
        .await?;
    assert_eq!(request.rule, ApprovalRule::Quorum);
    let other = submitted_again().await?;
    let request = forms()
        .await?
        .review(&other)
        .requiring([r(&first)])
        .weighted(1)
        .open()
        .await?;
    assert_eq!(request.rule, ApprovalRule::Weighted);
    let third = submitted_again().await?;
    let request = forms()
        .await?
        .review(&third)
        .requiring([r(&first)])
        .rule(ApprovalRule::Any)
        .open()
        .await?;
    assert_eq!(request.rule, ApprovalRule::Any);
    Ok(())
}

async fn submitted_again() -> laravel::Result<FormSubmission> {
    let form = forms().await?.find("contact").await?;
    let result = forms()
        .await?
        .submit(&form, Submit::new(common::input(json!({}))))
        .await?;
    Ok(forms().await?.find_submission(&result.uuid).await?)
}

#[laravel::test(app = common::create_reviewing)]
async fn drafts_and_rounds_without_reviewers_are_refused(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let api = forms().await?;
    let draft = api.draft(&form, Draft::new(common::input(json!({})))).await?;
    let draft = api.find_submission(&draft.uuid).await?;
    let decider = reviewer().await?;
    assert!(matches!(
        api.review(&draft).requiring([r(&decider)]).open().await,
        Err(FormsError::SubmissionNotReviewable { .. })
    ));
    let submission = submitted_again().await?;
    assert!(matches!(
        api.review(&submission).open().await,
        Err(FormsError::SubmissionReviewWithoutReviewers { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn reviews_are_off_by_default(_app: Application) -> laravel::Result<()> {
    let submission = submitted().await?;
    let decider = reviewer().await?;
    assert!(matches!(
        forms().await?.review(&submission).requiring([r(&decider)]).open().await,
        Err(FormsError::ReviewsDisabled)
    ));
    Ok(())
}
