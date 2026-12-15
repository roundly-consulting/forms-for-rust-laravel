use laravel::db::{Condition, any, col};
use laravel::model::{Faker, HasMany, Hooks, IntoCreate, create, factory, model};
use laravel::str::Str;
use laravel::time::{Timestamp, ToSpan};

use crate::error::FormsError;
use crate::models::{Group, Submission};

/// A form: its key and name, when it stops taking submissions and whether it takes them at all.
/// Soft-deleted like the PHP twin's: `Form::query()` sees every row, [`Form::kept`] is the
/// live-rows filter. A trashed form gives its key up (`deleted_token` = its id).
#[model(hooks)]
pub struct Form {
    /// The key.
    pub id: i64,
    /// The key it is found by, unique among live forms.
    pub key: String,
    /// The name.
    pub name: String,
    /// When it stops taking submissions.
    pub expires_at: Option<Timestamp>,
    /// Whether it takes submissions.
    #[default]
    pub is_public: bool,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was deleted (soft).
    pub deleted_at: Option<Timestamp>,
    /// `0` while live, its own id once deleted.
    #[default]
    pub deleted_token: i64,
    /// Its groups (deleted ones too), when loaded; [`crate::FormsApi::find`] loads the live ones
    /// in order, each with its live fields.
    #[has_many]
    pub groups: HasMany<Group>,
}

/// Deleting the row for good (a plain `delete()` too) first deletes its form's submission rows,
/// each with its uploads: the database cascade fires no model event, so files and media rows
/// would stay behind (the PHP `PurgesSubmissionsWhenForceDeleted`).
impl Hooks for Form {
    async fn deleting(&self) -> laravel::Result<()> {
        crate::actions::purge_rows(Submission::form_id.eq(self.id))
            .await
            .map_err(crate::error::framework)
    }
}

impl Form {
    /// Live rows (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn kept() -> Condition {
        col("forms.deleted_at").is_null()
    }

    /// Deleted rows only (the PHP `onlyTrashed()`).
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("forms.deleted_at").is_not_null()
    }

    /// Public forms (the PHP `public` scope).
    #[must_use]
    pub fn public() -> Condition {
        Self::is_public.eq(true)
    }

    /// Forms without an expiry or expiring later (the PHP `active` scope).
    #[must_use]
    pub fn active() -> Condition {
        any([
            Self::expires_at.is_null(),
            Self::expires_at.gt(Some(crate::actions::now())),
        ])
    }

    /// Forms that expired (the PHP `expired` scope).
    #[must_use]
    pub fn expired() -> Condition {
        Self::expires_at.is_not_null() & Self::expires_at.le(Some(crate::actions::now()))
    }

    /// Forms with the key (the PHP `forKey` scope).
    #[must_use]
    pub fn for_key(key: &str) -> Condition {
        Self::key.eq(key.to_owned())
    }

    /// Whether its expiry passed.
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.expires_at
            .is_some_and(|expires_at| expires_at < crate::actions::instant())
    }

    /// Whether it takes submissions: public and not expired.
    #[must_use]
    pub fn is_accepting_submissions(&self) -> bool {
        self.is_public && !self.is_expired()
    }

    /// Fails unless it takes submissions.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionClosed`].
    pub fn ensure_accepting_submissions(&self) -> Result<(), FormsError> {
        if self.is_accepting_submissions() {
            Ok(())
        } else {
            Err(FormsError::SubmissionClosed { key: self.key.clone() })
        }
    }

    /// Whether it was deleted (soft).
    #[must_use]
    pub const fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }
}

/// Builds forms: a named one keyed by its slug, private, without expiry (the PHP `FormFactory`).
#[factory(Form)]
pub struct FormFactory;

impl FormFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Form> {
        let name = fake.sentence();
        let key = name.slug();
        create!(Form {
            key: key,
            name: name,
            expires_at: None::<Timestamp>,
        })
    }

    /// With an expiry date.
    #[must_use]
    pub fn with_expiration(self) -> Self {
        self.state(|form, fake| form.expires_at(Some(fake.past(30.days()))))
    }

    /// Public.
    #[must_use]
    pub fn public(self) -> Self {
        self.state(|form, _| form.is_public(true))
    }
}
