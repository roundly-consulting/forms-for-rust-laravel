use laravel::model::Model;

use super::{purge_rows, transaction, trash};
use crate::error::FormsError;
use crate::events::GroupDeleted;
use crate::models::{Group, Submission};

/// Deletes a group (the PHP `$group->delete()` / `forceDelete()`): softly, giving its key up
/// for reuse, or for good, when its fields and their submissions go with it. Either way [`GroupDeleted`] follows.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteGroup;

impl DeleteGroup {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Deletes `group`: for good with `force`.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, group: &Group, force: bool) -> Result<(), FormsError> {
        if force {
            // Its submission rows first, each with its uploads; then the model event becomes
            // [`GroupDeleted`].
            transaction(async || {
                purge_rows(Submission::group_id.eq(group.id)).await?;
                group.clone().delete().await?;
                Ok(())
            })
            .await?;
            return Ok(());
        }
        trash(<Group as Model>::META.table, group.id).await?;
        let trashed = Group::query().filter(Group::id.eq(group.id)).first().await?;
        if let Some(group) = trashed {
            GroupDeleted { group }.dispatch().await?;
        }
        Ok(())
    }
}
