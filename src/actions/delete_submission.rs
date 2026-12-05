use laravel::db::{self, Values, col};
use laravel::time::Timestamp;

use super::{now, transaction};
use crate::error::FormsError;
use crate::models::{FormSubmission, Submission};

/// Deletes a whole submission (the PHP `SoftDeletes` on `FormSubmission` and its `Submission`
/// rows): softly, its rows and itself stamped `deleted_at` so every package read skips them; or
/// for good with `force`, each row's uploads purged with it, as PHP's `forceDeleted` hook does.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteSubmission;

impl DeleteSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Deletes `submission` and its rows.
    ///
    /// # Errors
    ///
    /// A database or media error.
    pub async fn execute(&self, submission: &FormSubmission, force: bool) -> Result<(), FormsError> {
        transaction(async || {
            if force {
                let rows = Submission::query()
                    .filter(Submission::form_submission_id.eq(submission.id))
                    .get()
                    .await?;
                for row in rows {
                    // The model event purges the row's uploads.
                    row.delete().await?;
                }
                submission.clone().delete().await?;
                return Ok(());
            }
            stamp(submission.id, Some(now())).await
        })
        .await
    }
}

/// Sets (or clears) `deleted_at` on the submission `id` and its rows.
pub(crate) async fn stamp(id: i64, deleted_at: Option<Timestamp>) -> Result<(), FormsError> {
    let values = || Values::new().set("deleted_at", deleted_at).set("updated_at", now());
    db::table("submissions")
        .filter(col("form_submission_id").eq(id))
        .update(values())
        .await?;
    db::table("form_submissions")
        .filter(col("id").eq(id))
        .update(values())
        .await?;
    Ok(())
}
