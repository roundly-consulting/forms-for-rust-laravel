use approvals_for_rust_laravel::{ApprovalRequest, RequiresApproval};
use laravel::model::update;

use crate::config::FormsConfig;
use crate::data::OpenReview;
use crate::enums::SubmissionStatus;
use crate::error::FormsError;
use crate::events::SubmissionStatusChanged;
use crate::models::FormSubmission;

/// Sends a submission to its reviewers through the approvals engine (the PHP
/// `ReviewSubmissionAction`): a round opens, and the submission waits (`pending`) until it
/// resolves.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReviewSubmission;

impl ReviewSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The round it opened.
    ///
    /// # Errors
    ///
    /// [`FormsError::ReviewsDisabled`] while `FORMS_APPROVALS_ENABLED` is off,
    /// [`FormsError::SubmissionNotReviewable`] for a draft,
    /// [`FormsError::SubmissionReviewWithoutReviewers`] without reviewers, the approvals engine's
    /// refusal, or a database error.
    pub async fn execute(
        &self,
        submission: &FormSubmission,
        review: OpenReview,
    ) -> Result<ApprovalRequest, FormsError> {
        if !FormsConfig::current().approvals_enabled {
            return Err(FormsError::ReviewsDisabled);
        }
        let uuid = submission.uuid.to_string();
        if !submission.status.is_reviewable() {
            return Err(FormsError::SubmissionNotReviewable { uuid });
        }
        if review.approvers.is_empty() {
            return Err(FormsError::SubmissionReviewWithoutReviewers { uuid });
        }
        let request = submission
            .request_approval(review.approvers, review.rule, review.quorum)
            .await?;
        let from = submission.status;
        if from != SubmissionStatus::Pending {
            let mut moved = submission.clone();
            update!(moved {
                status: SubmissionStatus::Pending
            })
            .await?;
            SubmissionStatusChanged {
                submission: moved,
                from,
                to: SubmissionStatus::Pending,
            }
            .dispatch()
            .await?;
        }
        Ok(request)
    }
}
