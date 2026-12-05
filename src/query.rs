//! A form's submissions, put back together (the PHP `SubmissionQuery`).

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::AssembledSubmission;
use crate::enums::SubmissionStatus;
use crate::error::FormsError;
use crate::helper::api;
use crate::models::Form;

/// Which of a form's submissions to read: final ones (drafts too with
/// [`with_drafts`](Self::with_drafts)), newest first (oldest with [`oldest`](Self::oldest)),
/// optionally one sender's, one uuid, or one review status. Run it with [`get`](Self::get).
#[derive(Debug, Clone)]
pub struct SubmissionQuery {
    /// The form.
    pub form: Form,
    /// Only this sender's.
    pub sender: Option<ModelRef>,
    /// Newest first (else oldest first).
    pub latest: bool,
    /// Drafts too.
    pub include_drafts: bool,
    /// Only this uuid.
    pub uuid: Option<String>,
    /// Only whole submissions in this status.
    pub status: Option<SubmissionStatus>,
}

impl SubmissionQuery {
    /// The final submissions of `form`, newest first.
    #[must_use]
    pub fn new(form: &Form) -> Self {
        Self {
            form: form.clone(),
            sender: None,
            latest: true,
            include_drafts: false,
            uuid: None,
            status: None,
        }
    }

    /// Only `sender`'s.
    #[must_use]
    pub fn for_sender(mut self, sender: ModelRef) -> Self {
        self.sender = Some(sender);
        self
    }

    /// Newest first (the default).
    #[must_use]
    pub const fn latest(mut self) -> Self {
        self.latest = true;
        self
    }

    /// Oldest first.
    #[must_use]
    pub const fn oldest(mut self) -> Self {
        self.latest = false;
        self
    }

    /// Drafts too, or not.
    #[must_use]
    pub const fn with_drafts(mut self, with_drafts: bool) -> Self {
        self.include_drafts = with_drafts;
        self
    }

    /// Only `uuid` (none for a uuid that isn't one).
    #[must_use]
    pub fn where_uuid(mut self, uuid: impl Into<String>) -> Self {
        self.uuid = Some(uuid.into());
        self
    }

    /// Only submissions waiting for their reviewers.
    #[must_use]
    pub const fn pending_approval(self) -> Self {
        self.where_status(SubmissionStatus::Pending)
    }

    /// Only approved submissions.
    #[must_use]
    pub const fn approved(self) -> Self {
        self.where_status(SubmissionStatus::Approved)
    }

    /// Only rejected submissions.
    #[must_use]
    pub const fn rejected(self) -> Self {
        self.where_status(SubmissionStatus::Rejected)
    }

    const fn where_status(mut self, status: SubmissionStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// The submissions.
    ///
    /// # Errors
    ///
    /// A database error, or the provider isn't registered.
    pub async fn get(&self) -> Result<Vec<AssembledSubmission>, FormsError> {
        api().await?.query_submissions(self).await
    }

    /// The first submission.
    ///
    /// # Errors
    ///
    /// As [`get`](Self::get).
    pub async fn first(&self) -> Result<Option<AssembledSubmission>, FormsError> {
        Ok(self.get().await?.into_iter().next())
    }

    /// How many there are.
    ///
    /// # Errors
    ///
    /// As [`get`](Self::get).
    pub async fn count(&self) -> Result<usize, FormsError> {
        Ok(self.get().await?.len())
    }
}
