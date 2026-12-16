//! The package's models, with a factory under each.

mod field;
mod form;
mod form_submission;
mod group;
mod submission;

pub(crate) use field::rule_list;
pub use field::{Field, FieldFactory};
pub use form::{Form, FormFactory};
pub use form_submission::{FormSubmission, FormSubmissionFactory};
pub use group::{Group, GroupFactory};
pub use submission::{Submission, SubmissionFactory};

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::FormsError;
use crate::keys::{self, HostKey};

/// The morph name and key of a sender, from its columns.
pub(crate) fn sender_of(kind: Option<&String>, id: Option<&HostKey>) -> Option<ModelRef> {
    match (kind, id) {
        (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), keys::to_ref(id))),
        _ => None,
    }
}

/// A sender's key as the sender columns store it ([`HostKey`], `FORMS_KEY_TYPE`). A key counts
/// only in its canonical form (`"5"`, never `"05"`, `"+5"`, `" 5"` or `"-5"`; a lowercase UUID;
/// a ULID in one case, read as its lower-case key), so one row never answers to two keys.
pub(crate) fn sender_key(model: &ModelRef) -> Option<HostKey> {
    keys::parse(&model.id)
}

/// The sender columns of `sender`: `(type, id)`.
pub(crate) fn sender_columns(sender: Option<&ModelRef>) -> Result<(Option<String>, Option<HostKey>), FormsError> {
    match sender {
        None => Ok((None, None)),
        Some(sender) => sender_key(sender)
            .map(|id| (Some(sender.kind.clone()), Some(id)))
            .ok_or_else(|| FormsError::UnsupportedKey(sender.clone())),
    }
}
