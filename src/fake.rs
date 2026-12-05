//! A recording stand-in for the API (the PHP `FormsFake`): it runs the real manager and
//! remembers every call, for the `assert_*` methods.

use std::sync::{Mutex, MutexGuard, PoisonError};

use approvals_for_rust_laravel::ApprovalRequest;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::builders::FormBuilder;
use crate::contract::FormsApi;
use crate::data::{AssembledSubmission, Draft, FieldAnswer, FormDefinitionData, OpenReview, SubmissionResult, Submit};
use crate::error::FormsError;
use crate::input::SubmissionInput;
use crate::manager::FormsManager;
use crate::models::{Field, Form, FormSubmission, Group, Submission};
use crate::query::SubmissionQuery;

/// A submit or draft the fake saw.
#[derive(Debug, Clone)]
pub struct RecordedSubmission {
    /// The form.
    pub form: Form,
    /// What it stored.
    pub result: SubmissionResult,
    /// Who sent it.
    pub sender: Option<ModelRef>,
}

/// A review the fake saw opened.
#[derive(Debug, Clone)]
pub struct RecordedReview {
    /// The submission.
    pub submission: FormSubmission,
    /// The round.
    pub request: ApprovalRequest,
}

#[derive(Debug, Default)]
struct Records {
    defined: Vec<(String, String)>,
    created: Vec<Form>,
    updated: Vec<String>,
    submitted: Vec<RecordedSubmission>,
    drafted: Vec<RecordedSubmission>,
    finalized: Vec<(String, SubmissionResult)>,
    synced: Vec<Vec<String>>,
    created_submissions: Vec<Submission>,
    reviewed: Vec<RecordedReview>,
}

/// Runs the real manager and records what it did. Swap it in with
/// `app.swap_as(fake.clone() as Arc<dyn FormsApi>)`.
#[derive(Debug, Default)]
pub struct FormsFake {
    inner: FormsManager,
    records: Mutex<Records>,
}

impl FormsFake {
    /// An empty fake.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The submits it saw.
    #[must_use]
    pub fn submitted(&self) -> Vec<RecordedSubmission> {
        self.records().submitted.clone()
    }

    /// The drafts it saw.
    #[must_use]
    pub fn drafted(&self) -> Vec<RecordedSubmission> {
        self.records().drafted.clone()
    }

    /// The forms it created.
    #[must_use]
    pub fn created(&self) -> Vec<Form> {
        self.records().created.clone()
    }

    /// The reviews it opened.
    #[must_use]
    pub fn reviewed(&self) -> Vec<RecordedReview> {
        self.records().reviewed.clone()
    }

    fn for_form(records: &[RecordedSubmission], form: Option<&Form>) -> Vec<RecordedSubmission> {
        records
            .iter()
            .filter(|record| form.is_none_or(|form| record.form.key == form.key))
            .cloned()
            .collect()
    }

    /// Asserts a submit happened (for `form`, when given).
    ///
    /// # Panics
    ///
    /// When none did.
    #[track_caller]
    pub fn assert_submitted(&self, form: Option<&Form>) {
        let records = Self::for_form(&self.records().submitted, form);
        assert!(
            !records.is_empty(),
            "{}",
            form.map_or_else(
                || "Expected a form submission, but none were recorded.".to_owned(),
                |form| format!("Expected a submission for form [{}], but none were recorded.", form.key)
            )
        );
    }

    /// Asserts a submit (for `form`, when given) matched `check`.
    ///
    /// # Panics
    ///
    /// When none did.
    #[track_caller]
    pub fn assert_submitted_matching(&self, form: Option<&Form>, check: impl Fn(&SubmissionResult, &Form) -> bool) {
        self.assert_submitted(form);
        let records = Self::for_form(&self.records().submitted, form);
        assert!(
            records.iter().any(|record| check(&record.result, &record.form)),
            "Expected a submission matching the callback, but none did."
        );
    }

    /// Asserts no submit happened (for `form`, when given).
    ///
    /// # Panics
    ///
    /// When one did.
    #[track_caller]
    pub fn assert_not_submitted(&self, form: Option<&Form>) {
        let records = Self::for_form(&self.records().submitted, form);
        assert!(
            records.is_empty(),
            "{}",
            form.map_or_else(
                || "Expected no form submissions, but some were recorded.".to_owned(),
                |form| format!("Expected no submission for form [{}], but one was recorded.", form.key)
            )
        );
    }

    /// Asserts `count` submits happened.
    ///
    /// # Panics
    ///
    /// When another number did.
    #[track_caller]
    pub fn assert_submitted_count(&self, count: usize) {
        assert_eq!(self.records().submitted.len(), count, "Expected [{count}] submissions.");
    }

    /// Asserts no submit happened.
    ///
    /// # Panics
    ///
    /// When one did.
    #[track_caller]
    pub fn assert_nothing_submitted(&self) {
        assert!(self.records().submitted.is_empty(), "Expected nothing to be submitted.");
    }

    /// Asserts a draft was stored (for `form`, when given).
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_drafted(&self, form: Option<&Form>) {
        let records = Self::for_form(&self.records().drafted, form);
        assert!(
            !records.is_empty(),
            "{}",
            form.map_or_else(
                || "Expected a draft submission, but none were recorded.".to_owned(),
                |form| format!("Expected a draft for form [{}], but none were recorded.", form.key)
            )
        );
    }

    /// Asserts a draft (for `form`, when given) matched `check`.
    ///
    /// # Panics
    ///
    /// When none did.
    #[track_caller]
    pub fn assert_drafted_matching(&self, form: Option<&Form>, check: impl Fn(&SubmissionResult, &Form) -> bool) {
        self.assert_drafted(form);
        let records = Self::for_form(&self.records().drafted, form);
        assert!(
            records.iter().any(|record| check(&record.result, &record.form)),
            "Expected a draft matching the callback, but none did."
        );
    }

    /// Asserts no draft was stored.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_drafted(&self) {
        assert!(self.records().drafted.is_empty(), "Expected nothing to be drafted.");
    }

    /// Asserts a draft was finalized (`uuid`, when given).
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_finalized(&self, uuid: Option<&str>) {
        let records = self.records();
        match uuid {
            None => assert!(
                !records.finalized.is_empty(),
                "Expected a submission to be finalized, but none were."
            ),
            Some(uuid) => assert!(
                records.finalized.iter().any(|(finalized, _)| finalized == uuid),
                "Expected submission [{uuid}] to be finalized, but it was not."
            ),
        }
    }

    /// Asserts no draft was finalized.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_finalized(&self) {
        assert!(self.records().finalized.is_empty(), "Expected nothing to be finalized.");
    }

    /// Asserts the form `key` was defined or created.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_form_defined(&self, key: &str) {
        let records = self.records();
        let defined = records.defined.iter().any(|(defined, _)| defined == key)
            || records.created.iter().any(|form| form.key == key);
        assert!(defined, "Expected form [{key}] to be defined, but it was not.");
    }

    /// Asserts no form was defined.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_no_form_defined(&self) {
        assert!(self.records().defined.is_empty(), "Expected no form to be defined.");
    }

    /// Asserts a form was created.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_form_created(&self) {
        assert!(
            !self.records().created.is_empty(),
            "Expected a form to be created, but none were."
        );
    }

    /// Asserts a created form matched `check`.
    ///
    /// # Panics
    ///
    /// When none did.
    #[track_caller]
    pub fn assert_form_created_matching(&self, check: impl Fn(&Form) -> bool) {
        assert!(
            self.records().created.iter().any(check),
            "Expected a created form matching the callback, but none did."
        );
    }

    /// Asserts no form was created.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_no_form_created(&self) {
        assert!(self.records().created.is_empty(), "Expected no form to be created.");
    }

    /// Asserts the form `key` was updated.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_form_updated(&self, key: &str) {
        assert!(
            self.records().updated.iter().any(|updated| updated == key),
            "Expected form [{key}] to be updated, but it was not."
        );
    }

    /// Asserts no form was updated.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_no_form_updated(&self) {
        assert!(self.records().updated.is_empty(), "Expected no form to be updated.");
    }

    /// Asserts a submission row was written directly.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_submission_created(&self) {
        assert!(
            !self.records().created_submissions.is_empty(),
            "Expected a submission to be created, but none were."
        );
    }

    /// Asserts a directly written row matched `check`.
    ///
    /// # Panics
    ///
    /// When none did.
    #[track_caller]
    pub fn assert_submission_created_matching(&self, check: impl Fn(&Submission) -> bool) {
        assert!(
            self.records().created_submissions.iter().any(check),
            "Expected a created submission matching the callback, but none did."
        );
    }

    /// Asserts no row was written directly.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_no_submission_created(&self) {
        assert!(
            self.records().created_submissions.is_empty(),
            "Expected no submission row to be created."
        );
    }

    /// Asserts forms were synced.
    ///
    /// # Panics
    ///
    /// When they weren't.
    #[track_caller]
    pub fn assert_synced(&self) {
        assert!(
            !self.records().synced.is_empty(),
            "Expected forms to be synced, but sync() was never called."
        );
    }

    /// Asserts nothing was synced.
    ///
    /// # Panics
    ///
    /// When something was.
    #[track_caller]
    pub fn assert_nothing_synced(&self) {
        assert!(self.records().synced.is_empty(), "Expected nothing to be synced.");
    }

    /// Asserts a review was opened.
    ///
    /// # Panics
    ///
    /// When none was.
    #[track_caller]
    pub fn assert_review_opened(&self) {
        assert!(
            !self.records().reviewed.is_empty(),
            "Expected a review to be opened, but none were."
        );
    }

    /// Asserts an opened review matched `check`.
    ///
    /// # Panics
    ///
    /// When none did.
    #[track_caller]
    pub fn assert_review_opened_matching(&self, check: impl Fn(&ApprovalRequest, &FormSubmission) -> bool) {
        self.assert_review_opened();
        assert!(
            self.records()
                .reviewed
                .iter()
                .any(|review| check(&review.request, &review.submission)),
            "Expected a review matching the callback, but none did."
        );
    }

    /// Asserts no review was opened.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_reviewed(&self) {
        assert!(self.records().reviewed.is_empty(), "Expected no review to be opened.");
    }
}

#[async_trait]
impl FormsApi for FormsFake {
    fn define(&self, key: &str, name: &str) -> FormBuilder {
        self.records().defined.push((key.to_owned(), name.to_owned()));
        self.inner.define(key, name)
    }

    async fn find(&self, key: &str) -> Result<Form, FormsError> {
        self.inner.find(key).await
    }

    async fn create(&self, data: FormDefinitionData) -> Result<Form, FormsError> {
        let form = self.inner.create(data).await?;
        self.records().created.push(form.clone());
        Ok(form)
    }

    async fn update_from(&self, data: FormDefinitionData) -> Result<Form, FormsError> {
        let key = data.key.clone();
        let form = self.inner.update_from(data).await?;
        self.records().updated.push(key);
        Ok(form)
    }

    async fn sync(&self, definitions: Option<Vec<FormDefinitionData>>) -> Result<Vec<String>, FormsError> {
        let keys = self.inner.sync(definitions).await?;
        self.records().synced.push(keys.clone());
        Ok(keys)
    }

    async fn validate(&self, form: &Form, input: &SubmissionInput) -> Result<SubmissionInput, FormsError> {
        self.inner.validate(form, input).await
    }

    async fn submit(&self, form: &Form, submit: Submit) -> Result<SubmissionResult, FormsError> {
        let sender = submit.sender.clone();
        let result = self.inner.submit(form, submit).await?;
        self.records().submitted.push(RecordedSubmission {
            form: form.clone(),
            result: result.clone(),
            sender,
        });
        Ok(result)
    }

    async fn draft(&self, form: &Form, draft: Draft) -> Result<SubmissionResult, FormsError> {
        let sender = draft.sender.clone();
        let result = self.inner.draft(form, draft).await?;
        self.records().drafted.push(RecordedSubmission {
            form: form.clone(),
            result: result.clone(),
            sender,
        });
        Ok(result)
    }

    async fn finalize(&self, uuid: &str, bypass_closed: bool) -> Result<SubmissionResult, FormsError> {
        let result = self.inner.finalize(uuid, bypass_closed).await?;
        self.records().finalized.push((uuid.to_owned(), result.clone()));
        Ok(result)
    }

    async fn query_submissions(&self, query: &SubmissionQuery) -> Result<Vec<AssembledSubmission>, FormsError> {
        self.inner.query_submissions(query).await
    }

    async fn create_submission(&self, field: &Field, answer: FieldAnswer) -> Result<Submission, FormsError> {
        let submission = self.inner.create_submission(field, answer).await?;
        self.records().created_submissions.push(submission.clone());
        Ok(submission)
    }

    async fn find_submission(&self, uuid: &str) -> Result<FormSubmission, FormsError> {
        self.inner.find_submission(uuid).await
    }

    async fn open_review(
        &self,
        submission: &FormSubmission,
        review: OpenReview,
    ) -> Result<ApprovalRequest, FormsError> {
        let request = self.inner.open_review(submission, review).await?;
        self.records().reviewed.push(RecordedReview {
            submission: submission.clone(),
            request: request.clone(),
        });
        Ok(request)
    }

    async fn delete_form(&self, form: &Form, force: bool) -> Result<(), FormsError> {
        self.inner.delete_form(form, force).await
    }

    async fn restore_form(&self, form: &Form) -> Result<Form, FormsError> {
        self.inner.restore_form(form).await
    }

    async fn delete_group(&self, group: &Group, force: bool) -> Result<(), FormsError> {
        self.inner.delete_group(group, force).await
    }

    async fn restore_group(&self, group: &Group) -> Result<Group, FormsError> {
        self.inner.restore_group(group).await
    }

    async fn delete_field(&self, field: &Field, force: bool) -> Result<(), FormsError> {
        self.inner.delete_field(field, force).await
    }

    async fn restore_field(&self, field: &Field) -> Result<Field, FormsError> {
        self.inner.restore_field(field).await
    }

    async fn delete_submission(&self, submission: &FormSubmission, force: bool) -> Result<(), FormsError> {
        self.inner.delete_submission(submission, force).await
    }

    async fn restore_submission(&self, submission: &FormSubmission) -> Result<FormSubmission, FormsError> {
        self.inner.restore_submission(submission).await
    }
}
