use laravel::model::Model;

use super::{purge_rows, transaction, trash};
use crate::error::FormsError;
use crate::events::FormDeleted;
use crate::models::{Form, Submission};

/// Deletes a form (the PHP `$form->delete()` / `forceDelete()`): softly, giving its key up
/// for reuse, or for good, when its groups, fields and submissions go with it. Either way [`FormDeleted`] follows.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteForm;

impl DeleteForm {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Deletes `form`: for good with `force`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, form: &Form, force: bool) -> Result<(), FormsError> {
        if force {
            // Its submission rows first, each with its uploads; then the model event becomes
            // [`FormDeleted`].
            transaction(async || {
                purge_rows(Submission::form_id.eq(form.id)).await?;
                form.clone().delete().await?;
                Ok(())
            })
            .await?;
            return Ok(());
        }
        trash(<Form as Model>::META.table, form.id).await?;
        let trashed = Form::query().filter(Form::id.eq(form.id)).first().await?;
        if let Some(form) = trashed {
            FormDeleted { form }.dispatch().await?;
        }
        Ok(())
    }
}
