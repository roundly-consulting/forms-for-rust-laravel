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

use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::error::FormsError;

/// The morph name and key of a sender, from its columns.
pub(crate) fn sender_of(kind: Option<&String>, id: Option<i64>) -> Option<ModelRef> {
    match (kind, id) {
        (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), RefKey::Int(id))),
        _ => None,
    }
}

/// A host model's integer key: the sender columns hold integers. A text key counts only in its
/// canonical form (`"5"`; never `"05"`, `"+5"`, `" 5"` or `"-5"`), so one row never answers to
/// many spellings.
pub(crate) fn integer_key(model: &ModelRef) -> Option<i64> {
    model.int_key()
}

/// The sender columns of `sender`: `(type, id)`.
pub(crate) fn sender_columns(sender: Option<&ModelRef>) -> Result<(Option<String>, Option<i64>), FormsError> {
    match sender {
        None => Ok((None, None)),
        Some(sender) => integer_key(sender)
            .map(|id| (Some(sender.kind.clone()), Some(id)))
            .ok_or_else(|| FormsError::UnsupportedKey(sender.clone())),
    }
}
