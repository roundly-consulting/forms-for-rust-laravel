use laravel::model::Model;

use super::untrash;
use crate::error::FormsError;
use crate::events::FormUpdated;
use crate::models::Form;

/// Restores a deleted form, taking its key back (the PHP `$form->restore()`); [`FormUpdated`]
/// follows.
#[derive(Debug, Clone, Copy, Default)]
pub struct RestoreForm;

impl RestoreForm {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The restored (a live one comes back as it is) form.
    ///
    /// # Errors
    ///
    /// A database error: a live form holds the key again, say.
    pub async fn execute(&self, form: &Form) -> Result<Form, FormsError> {
        if !form.trashed() {
            // Nothing to restore: nothing changes, so nothing fires.
            return Ok(form.clone());
        }
        untrash(<Form as Model>::META.table, form.id).await?;
        let restored = Form::query()
            .filter(Form::id.eq(form.id))
            .first()
            .await?
            .unwrap_or_else(|| form.clone());
        FormUpdated { form: restored.clone() }.dispatch().await?;
        Ok(restored)
    }
}
