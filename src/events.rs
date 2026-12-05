//! The package's events, with the PHP twin's names and fields. Each runs its listeners where it
//! is dispatched, as PHP's synchronous events do. The structure events (form, group, field
//! created, updated, deleted) follow every write of those models, the host's own `create!` /
//! `update!` / `delete` included, as the PHP model events do.

use laravel::event::Event;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::SubmissionStatus;
use crate::models::{Field, Form, FormSubmission, Group};

/// A form was created.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct FormCreated {
    /// The form.
    pub form: Form,
}

/// A form changed (a restore too).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct FormUpdated {
    /// The form, as saved.
    pub form: Form,
}

/// A form was deleted, softly or for good.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct FormDeleted {
    /// The form.
    pub form: Form,
}

/// A group was created.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct GroupCreated {
    /// The group.
    pub group: Group,
}

/// A group changed (a restore too).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct GroupUpdated {
    /// The group, as saved.
    pub group: Group,
}

/// A group was deleted, softly or for good.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct GroupDeleted {
    /// The group.
    pub group: Group,
}

/// A field was created.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct FieldCreated {
    /// The field.
    pub field: Field,
}

/// A field changed (a restore too).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct FieldUpdated {
    /// The field, as saved.
    pub field: Field,
}

/// A field was deleted, softly or for good.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct FieldDeleted {
    /// The field.
    pub field: Field,
}

/// A submission was stored final: by a submit, or by finalizing a draft.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct FormSubmitted {
    /// The form.
    pub form: Form,
    /// The submission's uuid.
    pub uuid: String,
    /// The rows it holds: one per field.
    pub field_count: usize,
}

/// A submission's status moved.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubmissionStatusChanged {
    /// The submission, as saved.
    pub submission: FormSubmission,
    /// The status it left.
    pub from: SubmissionStatus,
    /// The status it took.
    pub to: SubmissionStatus,
}

/// A submission's review approved it.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubmissionApproved {
    /// The submission.
    pub submission: FormSubmission,
}

/// A submission's review rejected it.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct SubmissionRejected {
    /// The submission.
    pub submission: FormSubmission,
    /// The approver whose rejection decided it, when one did.
    pub actor: Option<ModelRef>,
}
