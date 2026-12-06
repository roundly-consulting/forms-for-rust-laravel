//! The host-model trait (the PHP `HasForms`): a sender's submissions, and submitting as it.

use std::future::Future;

use laravel::db::Builder;
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::{Draft, SubmissionResult, Submit};
use crate::error::FormsError;
use crate::helper::api;
use crate::input::SubmissionInput;
use crate::keys::HostKey;
use crate::models::{Form, Submission};

/// A host model that sends submissions. Its calls go through the API, so a fake sees them.
pub trait HasForms: Model<Key = HostKey> + Send + Sync + 'static {
    /// The model as a sender reference.
    fn as_sender(&self) -> ModelRef {
        ModelRef::new(Self::META.morph, *Self::META.key.get(self))
    }

    /// The submission rows it sent.
    fn form_submissions(&self) -> Builder<Submission> {
        Submission::query().filter(Submission::sent_by(&self.as_sender()) & Submission::kept())
    }

    /// Submits `input` to `form` as this model.
    fn submit_to(
        &self,
        form: &Form,
        input: SubmissionInput,
        bypass_closed: bool,
    ) -> impl Future<Output = Result<SubmissionResult, FormsError>> + Send {
        let mut submit = Submit::new(input).by(self.as_sender());
        submit.bypass_closed = bypass_closed;
        let form = form.clone();
        async move { api().await?.submit(&form, submit).await }
    }

    /// Stores (or, with `uuid`, replaces) a draft of `input` for `form` as this model.
    fn draft_to(
        &self,
        form: &Form,
        input: SubmissionInput,
        uuid: Option<String>,
        bypass_closed: bool,
    ) -> impl Future<Output = Result<SubmissionResult, FormsError>> + Send {
        let mut draft = Draft::new(input).by(self.as_sender());
        draft.uuid = uuid;
        draft.bypass_closed = bypass_closed;
        let form = form.clone();
        async move { api().await?.draft(&form, draft).await }
    }
}
