use laravel::model::{create, update};
use laravel::str::Uuid;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::SubmissionStatus;
use crate::error::FormsError;
use crate::models::{Form, FormSubmission, sender_columns};

/// Writes the whole submission of a uuid: created, or updated to the form, sender and status
/// given (the PHP `CreateFormSubmissionAction`'s `updateOrCreate`).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CreateFormSubmission;

impl CreateFormSubmission {
    pub(crate) async fn execute(
        &self,
        form: &Form,
        uuid: Uuid,
        sender: Option<&ModelRef>,
        status: SubmissionStatus,
    ) -> Result<FormSubmission, FormsError> {
        let (sender_type, sender_id) = sender_columns(sender)?;
        let existing = FormSubmission::query()
            .filter(FormSubmission::uuid.eq(uuid) & FormSubmission::kept())
            .first()
            .await?;
        if let Some(mut submission) = existing {
            update!(submission {
                form_id: form.id,
                sender_type: sender_type,
                sender_id: sender_id,
                status: status,
            })
            .await?;
            return Ok(submission);
        }
        Ok(create!(FormSubmission {
            uuid: uuid,
            form_id: form.id,
            sender_type: sender_type,
            sender_id: sender_id,
            status: status,
        })
        .await?)
    }
}
