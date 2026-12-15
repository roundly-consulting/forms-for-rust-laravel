use attributes_for_rust_laravel::AttributeValue;
use laravel::db::{Condition, any, col};
use laravel::model::{BelongsTo, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde_json::{Value, json};

use crate::enums::SubmissionStatus;
use crate::keys::HostKey;
use crate::models::{Field, Form, FormSubmission, Group, sender_key, sender_of};

/// One answered field of a submission: the submission's uuid, the sender, the field and its
/// stored value (`{"value": …}`). Soft-deleted like the PHP twin's ([`Submission::kept`] is the
/// live-rows filter).
///
/// Stored in the media library under the morph name `submission`: a row owns its upload.
#[model(hooks, morph = "submission")]
pub struct Submission {
    /// The key.
    pub id: i64,
    /// The whole submission's uuid, shared by its rows.
    pub uuid: Uuid,
    /// The whole submission's row.
    pub form_submission_id: Option<i64>,
    /// The sender's morph name.
    pub sender_type: Option<String>,
    /// The sender's key.
    pub sender_id: Option<HostKey>,
    /// Its form.
    pub form_id: i64,
    /// Its group.
    pub group_id: i64,
    /// Its field.
    pub field_id: i64,
    /// The stored value, `{"value": …}` (a resolver's storable).
    pub value: Value,
    /// Its status; `None` on rows older than drafts, read as final.
    pub status: Option<SubmissionStatus>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was deleted (soft).
    pub deleted_at: Option<Timestamp>,
    /// Its form (deleted or not), when loaded.
    #[belongs_to]
    pub form: BelongsTo<Form>,
    /// Its group (deleted or not), when loaded.
    #[belongs_to]
    pub group: BelongsTo<Group>,
    /// Its field (deleted or not), when loaded.
    #[belongs_to]
    pub field: BelongsTo<Field>,
    /// The whole submission, when loaded.
    #[belongs_to]
    pub form_submission: BelongsTo<Option<FormSubmission>>,
}

/// Deleting the row for good takes its uploads with it (the PHP `HasSubmissionMedia`'s
/// `forceDeleted` hook). A hook, not an event listener, so a delete under
/// `laravel::model::without_events` purges them too.
impl Hooks for Submission {
    async fn deleting(&self) -> laravel::Result<()> {
        media_library_for_rust_laravel::HasMedia::clear_media_bucket(self, &Self::attachment_bucket())
            .await
            .map(|_| ())
            .map_err(|error| crate::error::framework(crate::error::FormsError::from(error)))
    }
}

impl Submission {
    /// Live rows (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn kept() -> Condition {
        col("submissions.deleted_at").is_null()
    }

    /// Final rows, or rows without a status (the PHP `final` scope).
    #[must_use]
    pub fn final_rows() -> Condition {
        any([Self::status.is_null(), Self::status.eq(Some(SubmissionStatus::Final))])
    }

    /// Draft rows (the PHP `draft` scope).
    #[must_use]
    pub fn drafts() -> Condition {
        Self::status.eq(Some(SubmissionStatus::Draft))
    }

    /// Rows sent by `sender` (`whereMorphedTo`). A canonical text key reads as its integer (`"5"`
    /// is 5, `"05"` isn't); any other key matches nothing.
    #[must_use]
    pub fn sent_by(sender: &ModelRef) -> Condition {
        match sender_key(sender) {
            Some(id) => Self::sender_type.eq(Some(sender.kind.clone())) & Self::sender_id.eq(Some(id)),
            None => any(Vec::<Condition>::new()),
        }
    }

    /// Whether it is a draft.
    #[must_use]
    pub fn is_draft(&self) -> bool {
        self.status == Some(SubmissionStatus::Draft)
    }

    /// Whether it was deleted (soft).
    #[must_use]
    pub const fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// The sender.
    #[must_use]
    pub fn sender(&self) -> Option<ModelRef> {
        sender_of(self.sender_type.as_ref(), self.sender_id.as_ref())
    }

    /// The stored raw value (`value.value`).
    #[must_use]
    pub fn raw_value(&self) -> Value {
        self.value.get("value").cloned().unwrap_or(Value::Null)
    }

    /// The value read back as its field's type (the field must be loaded, or is given).
    #[must_use]
    pub fn typed_value_for(&self, field: &Field) -> AttributeValue {
        let raw = self.raw_value();
        if raw.is_null() {
            return AttributeValue::Null;
        }
        field.cast_stored_value(&raw)
    }

    /// This row as a host-model reference (`submission`, its key): what the media library
    /// stores.
    #[must_use]
    pub fn model_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, RefKey::Int(self.id))
    }
}

/// Builds submission rows of a field (the PHP `SubmissionFactory`); point one at its field with
/// [`for_field`](Self::for_field).
#[factory(Submission)]
pub struct SubmissionFactory;

impl SubmissionFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Submission> {
        create!(Submission {
            uuid: laravel::str::uuid7(),
            form: Form::factory(),
            group: Group::factory(),
            field: Field::factory(),
            value: json!({ "value": fake.word() }),
        })
    }

    /// Of `field` (its form and group too).
    #[must_use]
    pub fn for_field(self, field: &Field) -> Self {
        let (form, group, id) = (field.form_id, field.group_id, field.id);
        self.state(move |row, _| row.form_id(form).group_id(group).field_id(id))
    }

    /// A draft row.
    #[must_use]
    pub fn draft(self) -> Self {
        self.state(|row, _| row.status(Some(SubmissionStatus::Draft)))
    }

    /// A final row.
    #[must_use]
    pub fn final_row(self) -> Self {
        self.state(|row, _| row.status(Some(SubmissionStatus::Final)))
    }
}
