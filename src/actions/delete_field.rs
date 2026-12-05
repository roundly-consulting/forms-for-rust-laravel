use laravel::model::Model;

use super::{purge_rows, transaction, trash};
use crate::error::FormsError;
use crate::events::FieldDeleted;
use crate::models::{Field, Submission};

/// Deletes a field (the PHP `$field->delete()` / `forceDelete()`): softly, giving its key up
/// for reuse, or for good, when its submissions go with it. Either way [`FieldDeleted`] follows.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteField;

impl DeleteField {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Deletes `field`: for good with `force`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, field: &Field, force: bool) -> Result<(), FormsError> {
        if force {
            // Its submission rows first, each with its uploads; then the model event becomes
            // [`FieldDeleted`].
            transaction(async || {
                purge_rows(Submission::field_id.eq(field.id)).await?;
                field.clone().delete().await?;
                Ok(())
            })
            .await?;
            return Ok(());
        }
        trash(<Field as Model>::META.table, field.id).await?;
        let trashed = Field::query().filter(Field::id.eq(field.id)).first().await?;
        if let Some(field) = trashed {
            FieldDeleted { field }.dispatch().await?;
        }
        Ok(())
    }
}
