use laravel::db::Condition;
use laravel::model::Relation;

use crate::error::FormsError;
use crate::models::{Field, Form, Group};

/// Finds the live form of a key, with its live groups in order, each with its live fields in
/// order (the PHP `FindFormAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct FindForm;

impl FindForm {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The form.
    ///
    /// # Errors
    ///
    /// [`FormsError::FormNotFound`] when no live form has the key,
    /// [`FormsError::MultipleFormsFound`] when several do, or a database error.
    pub async fn execute(&self, key: &str) -> Result<Form, FormsError> {
        let mut forms = load(Form::for_key(key) & Form::kept()).await?;
        if forms.len() > 1 {
            return Err(FormsError::MultipleFormsFound { key: key.to_owned() });
        }
        forms
            .pop()
            .ok_or_else(|| FormsError::FormNotFound { key: key.to_owned() })
    }
}

/// The forms matching `condition` (two at most), each with its live groups and fields in order.
pub(crate) async fn load(condition: Condition) -> Result<Vec<Form>, FormsError> {
    Ok(Form::query()
        .filter(condition)
        .order_by(Form::id.asc())
        .limit(2)
        .with(
            Form::groups
                .query(|groups| {
                    groups
                        .filter(Group::kept())
                        .order_by(Group::order.asc())
                        .order_by(Group::id.asc())
                })
                .with(Group::fields.query(|fields| {
                    fields
                        .filter(Field::kept())
                        .order_by(Field::order.asc())
                        .order_by(Field::id.asc())
                })),
        )
        .get()
        .await?)
}
