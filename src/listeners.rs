//! The package's listeners: the structure models' writes become the package's events (the PHP
//! `$dispatchesEvents`), and a closed approval round moves its submission's status (the PHP
//! `SyncSubmissionStatusFromApproval`).

use approvals_for_rust_laravel::events::ApprovalRequestResolved;
use approvals_for_rust_laravel::{Approval, ApprovalRequest, ApprovalStatus};
use laravel::event::Event;
use laravel::model::{Created, Deleted, Model, Updated, update};
use media_library_for_rust_laravel::HasMedia;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::FormsConfig;
use crate::enums::SubmissionStatus;
use crate::error::{FormsError, framework};
use crate::events::{
    FieldCreated, FieldDeleted, FieldUpdated, FormCreated, FormDeleted, FormUpdated, GroupCreated, GroupDeleted,
    GroupUpdated, SubmissionApproved, SubmissionRejected, SubmissionStatusChanged,
};
use crate::models::{Field, Form, FormSubmission, Group, Submission};

pub(crate) async fn form_created(event: Event<Created<Form>>) -> laravel::Result<()> {
    FormCreated {
        form: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn form_updated(event: Event<Updated<Form>>) -> laravel::Result<()> {
    FormUpdated {
        form: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn form_deleted(event: Event<Deleted<Form>>) -> laravel::Result<()> {
    FormDeleted {
        form: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn group_created(event: Event<Created<Group>>) -> laravel::Result<()> {
    GroupCreated {
        group: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn group_updated(event: Event<Updated<Group>>) -> laravel::Result<()> {
    GroupUpdated {
        group: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn group_deleted(event: Event<Deleted<Group>>) -> laravel::Result<()> {
    GroupDeleted {
        group: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn field_created(event: Event<Created<Field>>) -> laravel::Result<()> {
    FieldCreated {
        field: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn field_updated(event: Event<Updated<Field>>) -> laravel::Result<()> {
    FieldUpdated {
        field: event.model.clone(),
    }
    .dispatch()
    .await
}

pub(crate) async fn field_deleted(event: Event<Deleted<Field>>) -> laravel::Result<()> {
    FieldDeleted {
        field: event.model.clone(),
    }
    .dispatch()
    .await
}

/// Moves a reviewed submission to `approved` or `rejected` when its round closes that way, while
/// `FORMS_APPROVALS_ENABLED` is on. A move another writer already made is skipped, so the events
/// fire once.
pub(crate) async fn sync_submission_status(event: Event<ApprovalRequestResolved>) -> laravel::Result<()> {
    sync(&event.request).await.map_err(framework)
}

async fn sync(request: &ApprovalRequest) -> Result<(), FormsError> {
    if !FormsConfig::current().approvals_enabled {
        return Ok(());
    }
    let Some(subject) = request.subject() else {
        return Ok(());
    };
    if subject.kind != <FormSubmission as Model>::META.morph {
        return Ok(());
    }
    // The form submission's own id, an integer.
    let Some(id) = subject.int_key() else {
        return Ok(());
    };
    let target = match request.status {
        ApprovalStatus::Approved => SubmissionStatus::Approved,
        ApprovalStatus::Rejected => SubmissionStatus::Rejected,
        ApprovalStatus::Pending | ApprovalStatus::Cancelled | ApprovalStatus::Expired => return Ok(()),
    };
    // A trashed submission is left alone, as PHP's soft-delete scoped `subject` resolves null.
    let Some(submission) = FormSubmission::query()
        .filter(FormSubmission::id.eq(id) & FormSubmission::kept())
        .first()
        .await?
    else {
        return Ok(());
    };
    let from = submission.status;
    if from == target || !from.can_transition_to(target) {
        return Ok(());
    }
    let moved = update!(FormSubmission::query().filter(
        FormSubmission::id.eq(id) & FormSubmission::status.eq(from) & FormSubmission::kept()
    ) {
        status: target,
    })
    .await?;
    if moved != 1 {
        return Ok(());
    }
    let Some(submission) = FormSubmission::query()
        .filter(FormSubmission::id.eq(id))
        .first()
        .await?
    else {
        return Ok(());
    };
    SubmissionStatusChanged {
        submission: submission.clone(),
        from,
        to: target,
    }
    .dispatch()
    .await?;
    if target == SubmissionStatus::Approved {
        SubmissionApproved {
            submission: submission.clone(),
        }
        .dispatch()
        .await?;
    }
    if target == SubmissionStatus::Rejected {
        let actor = rejecting_actor(request).await?;
        SubmissionRejected { submission, actor }.dispatch().await?;
    }
    Ok(())
}

/// The approver of the round's latest rejection.
async fn rejecting_actor(request: &ApprovalRequest) -> Result<Option<ModelRef>, FormsError> {
    let decision = request
        .decisions()
        .filter(Approval::status.eq(ApprovalStatus::Rejected))
        .order_by(Approval::id.desc())
        .first()
        .await?;
    Ok(decision.map(|decision| decision.actor()))
}

/// Deletes a submission row's uploads with the row (the PHP `HasSubmissionMedia`'s
/// `forceDeleted` hook).
pub(crate) async fn clear_attachments(event: Event<Deleted<Submission>>) -> laravel::Result<()> {
    event
        .model
        .clear_media_bucket(&Submission::attachment_bucket())
        .await
        .map(|_| ())
        .map_err(|error| framework(FormsError::from(error)))
}
