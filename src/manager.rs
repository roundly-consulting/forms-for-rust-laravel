//! The contract's implementation: thin methods that run an action each.

use approvals_for_rust_laravel::ApprovalRequest;
use package_toolkit_for_rust_laravel::async_trait;

use crate::actions::{
    CreateForm, CreateSubmission, DeleteField, DeleteForm, DeleteGroup, DeleteSubmission, DraftSubmission,
    FinalizeSubmission, FindForm, FindSubmission, QuerySubmissions, RestoreField, RestoreForm, RestoreGroup,
    RestoreSubmission, ReviewSubmission, StoreSubmission, SyncForms, UpdateForm, ValidateSubmission,
};
use crate::contract::FormsApi;
use crate::data::{AssembledSubmission, Draft, FieldAnswer, FormDefinitionData, OpenReview, SubmissionResult, Submit};
use crate::error::FormsError;
use crate::input::SubmissionInput;
use crate::models::{Field, Form, FormSubmission, Group, Submission};
use crate::query::SubmissionQuery;

/// The package's API (the PHP `FormsManager`).
#[derive(Debug, Clone, Copy, Default)]
pub struct FormsManager;

#[async_trait]
impl FormsApi for FormsManager {
    async fn find(&self, key: &str) -> Result<Form, FormsError> {
        FindForm::new().execute(key).await
    }

    async fn create(&self, data: FormDefinitionData) -> Result<Form, FormsError> {
        CreateForm::new().execute(data).await
    }

    async fn update_from(&self, data: FormDefinitionData) -> Result<Form, FormsError> {
        UpdateForm::new().execute(data).await
    }

    async fn sync(&self, definitions: Option<Vec<FormDefinitionData>>) -> Result<Vec<String>, FormsError> {
        SyncForms::new().execute(definitions).await
    }

    async fn validate(&self, form: &Form, input: &SubmissionInput) -> Result<SubmissionInput, FormsError> {
        ValidateSubmission::new().execute(form, input).await
    }

    async fn submit(&self, form: &Form, submit: Submit) -> Result<SubmissionResult, FormsError> {
        StoreSubmission::new().execute(form, submit).await
    }

    async fn draft(&self, form: &Form, draft: Draft) -> Result<SubmissionResult, FormsError> {
        DraftSubmission::new().execute(form, draft).await
    }

    async fn finalize(&self, uuid: &str, bypass_closed: bool) -> Result<SubmissionResult, FormsError> {
        FinalizeSubmission::new().execute(uuid, bypass_closed).await
    }

    async fn query_submissions(&self, query: &SubmissionQuery) -> Result<Vec<AssembledSubmission>, FormsError> {
        QuerySubmissions::new().execute(query).await
    }

    async fn create_submission(&self, field: &Field, answer: FieldAnswer) -> Result<Submission, FormsError> {
        CreateSubmission::new().answer(field, answer).await
    }

    async fn find_submission(&self, uuid: &str) -> Result<FormSubmission, FormsError> {
        FindSubmission::new().execute(uuid).await
    }

    async fn open_review(
        &self,
        submission: &FormSubmission,
        review: OpenReview,
    ) -> Result<ApprovalRequest, FormsError> {
        ReviewSubmission::new().execute(submission, review).await
    }

    async fn delete_form(&self, form: &Form, force: bool) -> Result<(), FormsError> {
        DeleteForm::new().execute(form, force).await
    }

    async fn restore_form(&self, form: &Form) -> Result<Form, FormsError> {
        RestoreForm::new().execute(form).await
    }

    async fn delete_group(&self, group: &Group, force: bool) -> Result<(), FormsError> {
        DeleteGroup::new().execute(group, force).await
    }

    async fn restore_group(&self, group: &Group) -> Result<Group, FormsError> {
        RestoreGroup::new().execute(group).await
    }

    async fn delete_field(&self, field: &Field, force: bool) -> Result<(), FormsError> {
        DeleteField::new().execute(field, force).await
    }

    async fn restore_field(&self, field: &Field) -> Result<Field, FormsError> {
        RestoreField::new().execute(field).await
    }

    async fn delete_submission(&self, submission: &FormSubmission, force: bool) -> Result<(), FormsError> {
        DeleteSubmission::new().execute(submission, force).await
    }

    async fn restore_submission(&self, submission: &FormSubmission) -> Result<FormSubmission, FormsError> {
        RestoreSubmission::new().execute(submission).await
    }
}
