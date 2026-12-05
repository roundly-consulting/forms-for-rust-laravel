use super::delete_submission::stamp;
use crate::error::FormsError;
use crate::models::FormSubmission;

/// Restores a softly deleted submission and its rows (the PHP `restore()`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RestoreSubmission;

impl RestoreSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The restored submission (a live one comes back as it is).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, submission: &FormSubmission) -> Result<FormSubmission, FormsError> {
        if submission.deleted_at.is_none() {
            return Ok(submission.clone());
        }
        stamp(submission.id, None).await?;
        Ok(FormSubmission::query()
            .filter(FormSubmission::id.eq(submission.id))
            .first()
            .await?
            .unwrap_or_else(|| submission.clone()))
    }
}
