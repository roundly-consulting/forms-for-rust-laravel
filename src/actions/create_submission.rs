use laravel::model::create;
use laravel::str::Uuid;

use super::transaction;
use crate::data::{FieldAnswer, SubmissionData};
use crate::enums::SubmissionStatus;
use crate::error::FormsError;
use crate::models::{Field, Form, FormSubmission, Submission, sender_columns};
use crate::php;

/// Writes one submission row (the PHP `CreateSubmissionAction`). A row without its whole
/// submission joins the final one of its uuid, created when new; a draft's, or another form's,
/// is refused.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateSubmission;

impl CreateSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The row.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionNotFound`] for a uuid that isn't one, or names a draft or another
    /// form's submission; [`FormsError::UnsupportedKey`] for a sender without an integer key; a
    /// database error.
    pub async fn execute(&self, data: SubmissionData) -> Result<Submission, FormsError> {
        transaction(async || {
            let form_submission_id = match data.form_submission_id {
                Some(id) => id,
                None => aggregate_for(&data).await?.id,
            };
            let uuid = parse_uuid(&data.uuid).ok_or_else(|| FormsError::SubmissionNotFound {
                uuid: data.uuid.clone(),
            })?;
            let (sender_type, sender_id) = sender_columns(data.sender.as_ref())?;
            Ok(create!(Submission {
                uuid: uuid,
                form_submission_id: Some(form_submission_id),
                sender_type: sender_type,
                sender_id: sender_id,
                form_id: data.form_id,
                group_id: data.group_id,
                field_id: data.field_id,
                value: data.value.clone(),
                status: data.status,
            })
            .await?)
        })
        .await
    }
}

impl CreateSubmission {
    /// Writes one field's answer (the PHP `FormsManager::createSubmission`): into the final
    /// submission it names, or a new one.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionClosed`] for a form that doesn't take submissions (unless
    /// bypassed), then as [`execute`](Self::execute).
    pub async fn answer(&self, field: &Field, answer: FieldAnswer) -> Result<Submission, FormsError> {
        if !answer.bypass_closed {
            let form = Form::query()
                .filter(Form::id.eq(field.form_id))
                .first()
                .await?
                .ok_or_else(|| FormsError::FormNotFound {
                    key: field.form_id.to_string(),
                })?;
            form.ensure_accepting_submissions()?;
        }
        let uuid = answer
            .uuid
            .filter(|uuid| !uuid.is_empty())
            .unwrap_or_else(|| laravel::str::uuid7().to_string());
        self.execute(SubmissionData::for_field(field, uuid, answer.value, answer.sender))
            .await
    }
}

/// A uuid in Laravel's `Str::isUuid` shape.
pub(crate) fn parse_uuid(text: &str) -> Option<Uuid> {
    if php::is_uuid(text) {
        Uuid::parse_str(text).ok()
    } else {
        None
    }
}

/// The final whole submission of the row's uuid (`createOrFirst`).
async fn aggregate_for(data: &SubmissionData) -> Result<FormSubmission, FormsError> {
    let not_found = || FormsError::SubmissionNotFound {
        uuid: data.uuid.clone(),
    };
    let uuid = parse_uuid(&data.uuid).ok_or_else(not_found)?;
    let aggregate = if let Some(aggregate) = find(uuid).await? {
        aggregate
    } else {
        let (sender_type, sender_id) = sender_columns(data.sender.as_ref())?;
        // In a savepoint, so a lost race leaves the caller's transaction usable.
        let created = transaction(async || {
            Ok(create!(FormSubmission {
                uuid: uuid,
                form_id: data.form_id,
                sender_type: sender_type.clone(),
                sender_id: sender_id,
                status: SubmissionStatus::Final,
            })
            .await?)
        })
        .await;
        match created {
            Ok(aggregate) => aggregate,
            // Another writer created it first: take theirs.
            Err(error) => find(uuid).await?.ok_or(error)?,
        }
    };
    // A trashed submission still holds its uuid (the column is unique): joining it is refused
    // rather than left to fail on the insert.
    if aggregate.deleted_at.is_some() || aggregate.form_id != data.form_id || aggregate.is_draft() {
        return Err(not_found());
    }
    Ok(aggregate)
}

/// The whole submission of `uuid`, trashed or not.
async fn find(uuid: Uuid) -> Result<Option<FormSubmission>, FormsError> {
    Ok(FormSubmission::query()
        .filter(FormSubmission::uuid.eq(uuid))
        .first()
        .await?)
}
