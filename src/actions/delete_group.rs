use laravel::model::Model;

use super::trash;
use crate::error::FormsError;
use crate::events::GroupDeleted;
use crate::models::Group;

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
            // The model event becomes [`GroupDeleted`].
            group.clone().delete().await?;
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
