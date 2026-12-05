//! One submission's handle (the PHP `SubmissionHandle`) and a review being set up (the PHP
//! `PendingSubmissionReview`).

use approvals_for_rust_laravel::{ApprovalRequest, ApprovalRule};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::{AssembledSubmission, OpenReview, SubmissionResult};
use crate::error::FormsError;
use crate::helper::api;
use crate::models::{Form, FormSubmission};
use crate::query::SubmissionQuery;

/// A submission named by its uuid or given as its model: what
/// [`submission`](crate::FormsApi) and [`review`](crate::FormsApi) take.
#[derive(Debug, Clone)]
pub enum SubmissionTarget {
    /// The uuid `submit()` / `draft()` returned.
    Uuid(String),
    /// The whole submission.
    Model(Box<FormSubmission>),
}

impl From<&str> for SubmissionTarget {
    fn from(uuid: &str) -> Self {
        Self::Uuid(uuid.to_owned())
    }
}

impl From<String> for SubmissionTarget {
    fn from(uuid: String) -> Self {
        Self::Uuid(uuid)
    }
}

impl From<&String> for SubmissionTarget {
    fn from(uuid: &String) -> Self {
        Self::Uuid(uuid.clone())
    }
}

impl From<FormSubmission> for SubmissionTarget {
    fn from(model: FormSubmission) -> Self {
        Self::Model(Box::new(model))
    }
}

impl From<&FormSubmission> for SubmissionTarget {
    fn from(model: &FormSubmission) -> Self {
        Self::Model(Box::new(model.clone()))
    }
}

impl From<SubmissionTarget> for SubmissionHandle {
    fn from(target: SubmissionTarget) -> Self {
        match target {
            SubmissionTarget::Uuid(uuid) => Self::new(uuid),
            SubmissionTarget::Model(model) => Self::of(*model),
        }
    }
}

/// A submission by uuid: read it, finalize it, review it.
#[derive(Debug, Clone)]
pub struct SubmissionHandle {
    uuid: String,
    model: Option<FormSubmission>,
}

impl SubmissionHandle {
    /// The submission `uuid`.
    #[must_use]
    pub fn new(uuid: impl Into<String>) -> Self {
        Self {
            uuid: uuid.into(),
            model: None,
        }
    }

    /// The submission `model`.
    #[must_use]
    pub fn of(model: FormSubmission) -> Self {
        Self {
            uuid: model.uuid.to_string(),
            model: Some(model),
        }
    }

    /// The uuid.
    #[must_use]
    pub fn uuid(&self) -> &str {
        &self.uuid
    }

    /// The whole submission.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionNotFound`], or a database error.
    pub async fn model(&self) -> Result<FormSubmission, FormsError> {
        match &self.model {
            Some(model) => Ok(model.clone()),
            None => api().await?.find_submission(&self.uuid).await,
        }
    }

    /// Its values, put back together (a draft's too).
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionNotFound`], or a database error.
    pub async fn get(&self) -> Result<AssembledSubmission, FormsError> {
        let model = self.model().await?;
        let form = Form::query()
            .filter(Form::id.eq(model.form_id))
            .first()
            .await?
            .ok_or_else(|| self.not_found())?;
        SubmissionQuery::new(&form)
            .with_drafts(true)
            .where_uuid(self.uuid.clone())
            .first()
            .await?
            .ok_or_else(|| self.not_found())
    }

    /// Finalizes it, a draft.
    ///
    /// # Errors
    ///
    /// As [`FormsApi::finalize`](crate::FormsApi::finalize).
    pub async fn finalize(&self, bypass_closed: bool) -> Result<SubmissionResult, FormsError> {
        api().await?.finalize(&self.uuid, bypass_closed).await
    }

    /// Sets up its review.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionNotFound`], or a database error.
    pub async fn review(&self) -> Result<PendingSubmissionReview, FormsError> {
        Ok(PendingSubmissionReview::new(self.model().await?))
    }

    fn not_found(&self) -> FormsError {
        FormsError::SubmissionNotFound {
            uuid: self.uuid.clone(),
        }
    }
}

/// A review being set up: name the reviewers with [`requiring`](Self::requiring), pick the rule,
/// then [`open`](Self::open) it.
#[derive(Debug, Clone)]
pub struct PendingSubmissionReview {
    submission: SubmissionTarget,
    review: OpenReview,
}

impl PendingSubmissionReview {
    /// A unanimous review of `submission`, without reviewers yet.
    #[must_use]
    pub fn new(submission: FormSubmission) -> Self {
        Self::of(submission.into())
    }

    /// A unanimous review of the submission `target` names, looked up when it opens.
    #[must_use]
    pub fn of(target: SubmissionTarget) -> Self {
        Self {
            submission: target,
            review: OpenReview::default(),
        }
    }

    /// The reviewers.
    #[must_use]
    pub fn requiring(mut self, approvers: impl IntoIterator<Item = ModelRef>) -> Self {
        self.review.approvers = approvers.into_iter().collect();
        self
    }

    /// How their decisions resolve it.
    #[must_use]
    pub const fn rule(mut self, rule: ApprovalRule) -> Self {
        self.review.rule = rule;
        self
    }

    /// Every reviewer must approve (the default).
    #[must_use]
    pub const fn unanimous(self) -> Self {
        self.rule(ApprovalRule::Unanimous)
    }

    /// One approval resolves it.
    #[must_use]
    pub const fn any(self) -> Self {
        self.rule(ApprovalRule::Any)
    }

    /// `quorum` approvals resolve it.
    #[must_use]
    pub const fn quorum(mut self, quorum: i64) -> Self {
        self.review.rule = ApprovalRule::Quorum;
        self.review.quorum = Some(quorum);
        self
    }

    /// Approvals weighing `threshold` together resolve it.
    #[must_use]
    pub const fn weighted(mut self, threshold: i64) -> Self {
        self.review.rule = ApprovalRule::Weighted;
        self.review.quorum = Some(threshold);
        self
    }

    /// Opens the round.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionNotFound`] for a uuid that names no submission, or as
    /// [`FormsApi::open_review`](crate::FormsApi::open_review).
    pub async fn open(self) -> Result<ApprovalRequest, FormsError> {
        let api = api().await?;
        let submission = match self.submission {
            SubmissionTarget::Model(model) => *model,
            SubmissionTarget::Uuid(uuid) => api.find_submission(&uuid).await?,
        };
        api.open_review(&submission, self.review).await
    }
}
