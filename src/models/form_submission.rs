use approvals_for_rust_laravel::{HasApprovals, RequiresApproval};
use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::enums::SubmissionStatus;
use crate::keys::HostKey;
use crate::models::{Form, sender_of};

/// A whole submission (the aggregate a review targets): its uuid, sender, form and status.
/// Soft-deleted like the PHP twin's.
///
/// Stored in the approvals engine under the morph name `form_submission`.
#[model(morph = "form_submission")]
pub struct FormSubmission {
    /// The key.
    pub id: i64,
    /// The uuid its rows share.
    pub uuid: Uuid,
    /// The sender's morph name.
    pub sender_type: Option<String>,
    /// The sender's key.
    pub sender_id: Option<HostKey>,
    /// Its form.
    pub form_id: i64,
    /// Where it is in its lifecycle.
    pub status: SubmissionStatus,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was deleted (soft).
    pub deleted_at: Option<Timestamp>,
    /// Its form (deleted or not), when loaded.
    #[belongs_to]
    pub form: BelongsTo<Form>,
}

impl HasApprovals for FormSubmission {}

impl RequiresApproval for FormSubmission {}

impl FormSubmission {
    /// Live rows (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn kept() -> Condition {
        col("form_submissions.deleted_at").is_null()
    }

    /// Submissions waiting for their reviewers (the PHP `pendingApproval` scope).
    #[must_use]
    pub fn pending_approval() -> Condition {
        Self::status.eq(SubmissionStatus::Pending)
    }

    /// Whether it is a draft.
    #[must_use]
    pub fn is_draft(&self) -> bool {
        self.status.is_draft()
    }

    /// Whether it waits for its reviewers.
    #[must_use]
    pub fn is_pending_approval(&self) -> bool {
        self.status.is_pending_approval()
    }

    /// Whether it is approved.
    #[must_use]
    pub fn is_approved(&self) -> bool {
        self.status.is_approved()
    }

    /// Whether it is rejected.
    #[must_use]
    pub fn is_rejected(&self) -> bool {
        self.status.is_rejected()
    }

    /// The sender.
    #[must_use]
    pub fn sender(&self) -> Option<ModelRef> {
        sender_of(self.sender_type.as_ref(), self.sender_id.as_ref())
    }

    /// This submission as a host-model reference (`form_submission`, its key): what the
    /// approvals engine stores.
    #[must_use]
    pub fn model_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, RefKey::Int(self.id))
    }
}

/// Builds whole submissions (the PHP `FormSubmissionFactory`): final, of a new form.
#[factory(FormSubmission)]
pub struct FormSubmissionFactory;

impl FormSubmissionFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<FormSubmission> {
        create!(FormSubmission {
            uuid: laravel::str::uuid7(),
            form: Form::factory(),
            status: SubmissionStatus::Final,
        })
    }

    /// A draft.
    #[must_use]
    pub fn draft(self) -> Self {
        self.state(|row, _| row.status(SubmissionStatus::Draft))
    }

    /// Waiting for its reviewers.
    #[must_use]
    pub fn pending(self) -> Self {
        self.state(|row, _| row.status(SubmissionStatus::Pending))
    }

    /// Of `form`.
    #[must_use]
    pub fn for_form(self, form: &Form) -> Self {
        let id = form.id;
        self.state(move |row, _| row.form_id(id))
    }
}
