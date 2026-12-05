use laravel::model::Model;

use super::untrash;
use crate::error::FormsError;
use crate::events::GroupUpdated;
use crate::models::Group;

/// Restores a deleted group, taking its key back (the PHP `$group->restore()`); [`GroupUpdated`]
/// follows.
#[derive(Debug, Clone, Copy, Default)]
pub struct RestoreGroup;

impl RestoreGroup {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The restored (a live one comes back as it is) group.
    ///
    /// # Errors
    ///
    /// A database error: a live group holds the key again, say.
    pub async fn execute(&self, group: &Group) -> Result<Group, FormsError> {
        if !group.trashed() {
            // Nothing to restore: nothing changes, so nothing fires.
            return Ok(group.clone());
        }
        untrash(<Group as Model>::META.table, group.id).await?;
        let restored = Group::query()
            .filter(Group::id.eq(group.id))
            .first()
            .await?
            .unwrap_or_else(|| group.clone());
        GroupUpdated {
            group: restored.clone(),
        }
        .dispatch()
        .await?;
        Ok(restored)
    }
}
