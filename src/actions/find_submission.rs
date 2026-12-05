use super::create_submission::parse_uuid;
use crate::error::FormsError;
use crate::models::FormSubmission;

/// Finds a whole submission by uuid (the PHP `FindSubmissionAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct FindSubmission;

impl FindSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The submission.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionNotFound`] for a uuid that isn't one or names none, or a database
    /// error.
    pub async fn execute(&self, uuid: &str) -> Result<FormSubmission, FormsError> {
        let not_found = || FormsError::SubmissionNotFound { uuid: uuid.to_owned() };
        let id = parse_uuid(uuid).ok_or_else(not_found)?;
        FormSubmission::query()
            .filter(FormSubmission::uuid.eq(id) & FormSubmission::kept())
            .first()
            .await?
            .ok_or_else(not_found)
    }
}
