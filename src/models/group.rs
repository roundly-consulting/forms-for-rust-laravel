use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, HasMany, Hooks, IntoCreate, create, factory, model};
use laravel::str::Str;
use laravel::time::Timestamp;

use crate::models::{Field, Form, Submission};

/// A form's group (section): its key, name and position. Soft-deleted like the PHP twin's
/// ([`Group::kept`] is the live-rows filter); a trashed group gives its key up.
#[model(hooks)]
pub struct Group {
    /// The key.
    pub id: i64,
    /// Its form.
    pub form_id: i64,
    /// The name.
    pub name: String,
    /// The key, unique among its form's live groups.
    pub key: String,
    /// Its position.
    #[default]
    pub order: i64,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was deleted (soft).
    pub deleted_at: Option<Timestamp>,
    /// `0` while live, its own id once deleted.
    #[default]
    pub deleted_token: i64,
    /// Its form (deleted or not), when loaded.
    #[belongs_to]
    pub form: BelongsTo<Form>,
    /// Its fields (deleted ones too), when loaded.
    #[has_many]
    pub fields: HasMany<Field>,
}

/// Deleting the row for good (a plain `delete()` too) first deletes its group's submission rows,
/// each with its uploads: the database cascade fires no model event, so files and media rows
/// would stay behind (the PHP `PurgesSubmissionsWhenForceDeleted`).
impl Hooks for Group {
    async fn deleting(&self) -> laravel::Result<()> {
        crate::actions::purge_rows(Submission::group_id.eq(self.id))
            .await
            .map_err(crate::error::framework)
    }
}

impl Group {
    /// Live rows (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn kept() -> Condition {
        col("groups.deleted_at").is_null()
    }

    /// Whether it was deleted (soft).
    #[must_use]
    pub const fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }
}

/// Builds groups of a form (the PHP `GroupFactory`); point one at its form with
/// [`for_form`](Self::for_form), a new form otherwise.
#[factory(Group)]
pub struct GroupFactory;

impl GroupFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Group> {
        let name = fake.words(2);
        let key = name.slug();
        create!(Group {
            form: Form::factory(),
            name: name,
            key: key,
        })
    }

    /// In `form`.
    #[must_use]
    pub fn for_form(self, form: &Form) -> Self {
        let id = form.id;
        self.state(move |group, _| group.form_id(id))
    }
}
