use laravel::model::Model;

use super::untrash;
use crate::error::FormsError;
use crate::events::FieldUpdated;
use crate::models::Field;

/// Restores a deleted field, taking its key back (the PHP `$field->restore()`); [`FieldUpdated`]
/// follows.
#[derive(Debug, Clone, Copy, Default)]
pub struct RestoreField;

impl RestoreField {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The restored (a live one comes back as it is) field.
    ///
    /// # Errors
    ///
    /// A database error: a live field holds the key again, say.
    pub async fn execute(&self, field: &Field) -> Result<Field, FormsError> {
        if !field.trashed() {
            // Nothing to restore: nothing changes, so nothing fires.
            return Ok(field.clone());
        }
        untrash(<Field as Model>::META.table, field.id).await?;
        let restored = Field::query()
            .filter(Field::id.eq(field.id))
            .first()
            .await?
            .unwrap_or_else(|| field.clone());
        FieldUpdated {
            field: restored.clone(),
        }
        .dispatch()
        .await?;
        Ok(restored)
    }
}
