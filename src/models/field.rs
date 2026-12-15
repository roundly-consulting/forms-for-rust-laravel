use std::sync::Arc;

use attributes_for_rust_laravel::{AttributeType, AttributeValue};
use laravel::db::{Condition, col};
use laravel::model::{BelongsTo, Faker, Hooks, IntoCreate, create, factory, model};
use laravel::str::Str;
use laravel::time::Timestamp;
use serde_json::Value;

use crate::config::FormsConfig;
use crate::error::FormsError;
use crate::layout::Layout;
use crate::models::{Form, Group, Submission};
use crate::php;
use crate::resolvers::{FieldResolver, registry};

/// A group's field: its key, name, type, help, autofill, options, validation rules, visibility
/// conditions and messages. Soft-deleted like the PHP twin's ([`Field::kept`] is the live-rows
/// filter); a trashed field gives its key up.
///
/// The JSON columns hold the PHP twin's arrays: `options` (value → label), `validations` (rule
/// strings), `conditions` (`[{field, operator, value}]`) and `messages` (rule → message).
#[model(hooks)]
pub struct Field {
    /// The key.
    pub id: i64,
    /// Its form.
    pub form_id: i64,
    /// Its group.
    pub group_id: i64,
    /// The name, also the validation label.
    pub name: String,
    /// The key, unique among its group's live fields.
    pub key: String,
    /// A help text.
    pub help: Option<String>,
    /// The type, which picks its resolver and its typed read.
    pub r#type: String,
    /// A registered autofill's name, or a literal default value.
    pub autofill: Option<String>,
    /// The options.
    pub options: Option<Value>,
    /// The validation rules.
    pub validations: Option<Value>,
    /// The visibility conditions.
    pub conditions: Option<Value>,
    /// Per-rule validation messages.
    pub messages: Option<Value>,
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
    /// Its group (deleted or not), when loaded.
    #[belongs_to]
    pub group: BelongsTo<Group>,
}

/// Deleting the row for good (a plain `delete()` too) first deletes its field's submission rows,
/// each with its uploads: the database cascade fires no model event, so files and media rows
/// would stay behind (the PHP `PurgesSubmissionsWhenForceDeleted`).
impl Hooks for Field {
    async fn deleting(&self) -> laravel::Result<()> {
        crate::actions::purge_rows(Submission::field_id.eq(self.id))
            .await
            .map_err(crate::error::framework)
    }
}

impl Field {
    /// Live rows (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn kept() -> Condition {
        col("fields.deleted_at").is_null()
    }

    /// Whether it was deleted (soft).
    #[must_use]
    pub const fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Its dotted input path: `form.group.field`.
    #[must_use]
    pub fn path_in(&self, form_key: &str, group_key: &str) -> String {
        format!("{form_key}.{group_key}.{}", self.key)
    }

    /// Its dotted input path within its form: `form.group.field` (the PHP `Field::path`).
    ///
    /// # Errors
    ///
    /// When its form is gone, or a database error.
    pub async fn path(&self) -> Result<String, FormsError> {
        Ok(Layout::load(&self.owning_form().await?).await?.path(self))
    }

    /// Whether it shows for `input` (the whole submitted payload, keyed by the form's key):
    /// every condition it holds matches, PHP's loose comparison included (the PHP
    /// `Field::isVisible`).
    ///
    /// # Errors
    ///
    /// When its form is gone, or a database error.
    pub async fn is_visible(&self, input: &Value) -> Result<bool, FormsError> {
        Ok(Layout::load(&self.owning_form().await?).await?.is_visible(self, input))
    }

    async fn owning_form(&self) -> Result<Form, FormsError> {
        Form::query()
            .filter(Form::id.eq(self.form_id))
            .first()
            .await?
            .ok_or_else(|| FormsError::FormNotFound {
                key: self.form_id.to_string(),
            })
    }

    /// The rules, as stored: a list's (or an object's) values in order; a `required|email`
    /// string split on `|`, as Laravel's validator reads one.
    #[must_use]
    pub fn rules(&self) -> Vec<Value> {
        rule_list(self.validations.as_ref())
    }

    /// Whether `required` is one of its rules.
    #[must_use]
    pub fn is_required(&self) -> bool {
        self.rules().iter().any(|rule| rule.as_str() == Some("required"))
    }

    /// Whether it has options.
    #[must_use]
    pub fn has_options(&self) -> bool {
        self.options.as_ref().is_some_and(|options| php::count(options) > 0)
    }

    /// Whether it has validation rules.
    #[must_use]
    pub fn has_validations(&self) -> bool {
        self.validations.as_ref().is_some_and(|rules| php::count(rules) > 0)
    }

    /// The attributes type its values are checked against and read back as (`FORMS_FIELD_TYPES`;
    /// an unmapped type is a string).
    #[must_use]
    pub fn attribute_type(&self) -> AttributeType {
        FormsConfig::current().field_type(&self.r#type)
    }

    /// A stored raw value read back as its type; a value that doesn't convert stays as stored.
    #[must_use]
    pub fn cast_stored_value(&self, raw: &Value) -> AttributeValue {
        crate::casts::cast(self.attribute_type(), raw)
    }

    /// The resolver of its type, or the `default` one.
    ///
    /// # Errors
    ///
    /// [`FormsError::UnresolvableField`] when neither is registered.
    pub async fn resolver(&self) -> Result<Arc<dyn FieldResolver>, FormsError> {
        registry().await.resolver(&self.r#type)
    }

    /// Its autofill value: a registered autofill's fill, else the stored text as it is.
    pub async fn autofill_value(&self) -> Value {
        let Some(autofill) = self.autofill.as_deref().filter(|name| !php::trim(name).is_empty()) else {
            return self.autofill.clone().map_or(Value::Null, Value::String);
        };
        let filler = registry().await.autofill(autofill);
        match filler {
            Some(filler) => filler.fill(self).await,
            None => Value::String(autofill.to_owned()),
        }
    }
}

/// Builds fields of a group (the PHP `FieldFactory`); point one at its group with
/// [`for_group`](Self::for_group), a new group otherwise.
#[factory(Field)]
pub struct FieldFactory;

impl FieldFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Field> {
        let name = fake.words(2);
        let key = format!("{}-{}", name.slug(), laravel::str::random(6).to_lowercase());
        create!(Field {
            form: Form::factory(),
            group: Group::factory(),
            name: name,
            key: key,
            r#type: "text",
        })
    }

    /// In `group` (and its form).
    #[must_use]
    pub fn for_group(self, group: &Group) -> Self {
        let (form, id) = (group.form_id, group.id);
        self.state(move |field, _| field.form_id(form).group_id(id))
    }

    /// Of `field_type`.
    #[must_use]
    pub fn of_type(self, field_type: &str) -> Self {
        let field_type = field_type.to_owned();
        self.state(move |field, _| field.r#type(&field_type))
    }
}

/// Stored `validations` as a rule list: a `|`-separated string split, a list as it is.
pub(crate) fn rule_list(validations: Option<&Value>) -> Vec<Value> {
    match validations {
        Some(Value::String(rules)) => rules.split('|').map(|rule| Value::String(rule.to_owned())).collect(),
        Some(rules) => php::elements(rules).into_iter().cloned().collect(),
        None => Vec::new(),
    }
}
