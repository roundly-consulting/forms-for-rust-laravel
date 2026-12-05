//! The package's API: what the [`forms()`](crate::forms) helper resolves.

use approvals_for_rust_laravel::ApprovalRequest;
use package_toolkit_for_rust_laravel::async_trait;

use crate::builders::{FormBuilder, UpdateFormBuilder};
use crate::data::{AssembledSubmission, Draft, FieldAnswer, FormDefinitionData, OpenReview, SubmissionResult, Submit};
use crate::error::FormsError;
use crate::handles::{PendingSubmissionReview, SubmissionHandle, SubmissionTarget};
use crate::input::SubmissionInput;
use crate::models::{Field, Form, FormSubmission, Group, Submission};
use crate::query::SubmissionQuery;

/// Everything the package does: forms defined, found, synced and deleted; submissions validated,
/// stored, drafted, finalized, read back and reviewed. Senders and reviewers are host models as
/// `{type, id}` references.
#[async_trait]
pub trait FormsApi: Send + Sync {
    /// Starts defining a form: [`FormBuilder::create`] writes it.
    fn define(&self, key: &str, name: &str) -> FormBuilder {
        FormBuilder::new(key, name)
    }

    /// The live form of `key`, with its live groups and fields in order.
    async fn find(&self, key: &str) -> Result<Form, FormsError>;

    /// Creates a form with its groups and fields.
    async fn create(&self, data: FormDefinitionData) -> Result<Form, FormsError>;

    /// Starts changing the live form of `key`: [`UpdateFormBuilder::save`] writes it.
    async fn update(&self, key: &str) -> Result<UpdateFormBuilder, FormsError> {
        Ok(UpdateFormBuilder::new(self.find(key).await?))
    }

    /// Updates the live form of the definition's key from it.
    async fn update_from(&self, data: FormDefinitionData) -> Result<Form, FormsError>;

    /// Creates or updates forms from definitions (`FORMS_DEFINITIONS` when `None`): the keys.
    async fn sync(&self, definitions: Option<Vec<FormDefinitionData>>) -> Result<Vec<String>, FormsError>;

    /// Validates a submission: the validated input, or [`FormsError::Invalid`].
    async fn validate(&self, form: &Form, input: &SubmissionInput) -> Result<SubmissionInput, FormsError>;

    /// Stores a final submission (validate it first).
    async fn submit(&self, form: &Form, submit: Submit) -> Result<SubmissionResult, FormsError>;

    /// Stores a draft, or replaces one.
    async fn draft(&self, form: &Form, draft: Draft) -> Result<SubmissionResult, FormsError>;

    /// Validates a draft and makes it final.
    async fn finalize(&self, uuid: &str, bypass_closed: bool) -> Result<SubmissionResult, FormsError>;

    /// A form's submissions, to narrow and [`get`](SubmissionQuery::get).
    fn submissions(&self, form: &Form) -> SubmissionQuery {
        SubmissionQuery::new(form)
    }

    /// Runs a submissions query.
    async fn query_submissions(&self, query: &SubmissionQuery) -> Result<Vec<AssembledSubmission>, FormsError>;

    /// Writes one field's answer straight to a final submission.
    async fn create_submission(&self, field: &Field, answer: FieldAnswer) -> Result<Submission, FormsError>;

    /// The whole submission of `uuid`.
    async fn find_submission(&self, uuid: &str) -> Result<FormSubmission, FormsError>;

    /// Opens a submission's review round.
    async fn open_review(&self, submission: &FormSubmission, review: OpenReview)
    -> Result<ApprovalRequest, FormsError>;

    /// Deletes a form: softly (its key freed for reuse), or for good with `force`.
    async fn delete_form(&self, form: &Form, force: bool) -> Result<(), FormsError>;

    /// Restores a deleted form.
    async fn restore_form(&self, form: &Form) -> Result<Form, FormsError>;

    /// Deletes a group: softly, or for good with `force`.
    async fn delete_group(&self, group: &Group, force: bool) -> Result<(), FormsError>;

    /// Restores a deleted group.
    async fn restore_group(&self, group: &Group) -> Result<Group, FormsError>;

    /// Deletes a field: softly, or for good with `force`.
    async fn delete_field(&self, field: &Field, force: bool) -> Result<(), FormsError>;

    /// Restores a deleted field.
    async fn restore_field(&self, field: &Field) -> Result<Field, FormsError>;

    /// Deletes a whole submission and its rows: softly (hidden from every read), or for good
    /// with `force`, its uploads purged.
    async fn delete_submission(&self, submission: &FormSubmission, force: bool) -> Result<(), FormsError>;

    /// Restores a softly deleted submission and its rows.
    async fn restore_submission(&self, submission: &FormSubmission) -> Result<FormSubmission, FormsError>;
}

impl dyn FormsApi {
    /// One submission's handle, by the uuid `submit()` / `draft()` returned or by its model (the
    /// PHP `Forms::submission(string|FormSubmission)`).
    pub fn submission(&self, submission: impl Into<SubmissionTarget>) -> SubmissionHandle {
        SubmissionHandle::from(submission.into())
    }

    /// Sets up a submission's review, by its model or its uuid (the PHP
    /// `Forms::review(string|FormSubmission)`). A uuid is looked up when the review opens, which
    /// gives [`FormsError::SubmissionNotFound`] for one that names no submission.
    pub fn review(&self, submission: impl Into<SubmissionTarget>) -> PendingSubmissionReview {
        PendingSubmissionReview::of(submission.into())
    }
}
