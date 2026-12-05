//! Fluent form definitions (the PHP `FormBuilder`, `GroupBuilder`, `FieldBuilder` and
//! `UpdateFormBuilder`): each builds a [`FormDefinitionData`] and hands it to the API.

use laravel::time::Timestamp;
use serde_json::{Map, Value, json};

use crate::data::{FieldDefinitionData, FormDefinitionData, GroupDefinitionData};
use crate::error::FormsError;
use crate::helper::api;
use crate::models::Form;

/// A new form: [`create`](Self::create) writes it.
///
/// ```no_run
/// # async fn example() -> Result<(), forms_for_rust_laravel::FormsError> {
/// let form = forms_for_rust_laravel::forms()
///     .await?
///     .define("contact", "Contact us")
///     .public(true)
///     .group("about", "About you", |group| {
///         group.field("name", "Name").required();
///         group.field("email", "Email").email();
///     })
///     .create()
///     .await?;
/// # let _ = form;
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct FormBuilder {
    key: String,
    name: String,
    expires_at: Option<Timestamp>,
    is_public: bool,
    groups: Vec<GroupBuilder>,
}

impl FormBuilder {
    /// A private form without expiry or groups.
    #[must_use]
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            expires_at: None,
            is_public: false,
            groups: Vec::new(),
        }
    }

    /// Takes submissions, or not.
    #[must_use]
    pub const fn public(mut self, public: bool) -> Self {
        self.is_public = public;
        self
    }

    /// Stops taking submissions at `expires_at`.
    #[must_use]
    pub const fn expires_at(mut self, expires_at: Timestamp) -> Self {
        self.expires_at = Some(expires_at);
        self
    }

    /// Adds a group, filled by `build`.
    #[must_use]
    pub fn group(
        mut self,
        key: impl Into<String>,
        name: impl Into<String>,
        build: impl FnOnce(&mut GroupBuilder),
    ) -> Self {
        let mut group = GroupBuilder::new(key, name);
        build(&mut group);
        self.groups.push(group);
        self
    }

    /// The definition.
    #[must_use]
    pub fn to_data(&self) -> FormDefinitionData {
        FormDefinitionData {
            key: self.key.clone(),
            name: self.name.clone(),
            expires_at: self.expires_at,
            is_public: self.is_public,
            groups: groups_data(&self.groups),
        }
    }

    /// Creates the form.
    ///
    /// # Errors
    ///
    /// As [`FormsApi::create`](crate::FormsApi::create).
    pub async fn create(self) -> Result<Form, FormsError> {
        api().await?.create(self.to_data()).await
    }
}

fn groups_data(groups: &[GroupBuilder]) -> Vec<GroupDefinitionData> {
    groups
        .iter()
        .enumerate()
        .map(|(position, group)| group.to_data(position))
        .collect()
}

/// A group of a form being defined.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupBuilder {
    key: String,
    name: String,
    order: Option<i64>,
    fields: Vec<FieldBuilder>,
}

impl GroupBuilder {
    fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            order: None,
            fields: Vec::new(),
        }
    }

    /// Adds a `text` field; the returned builder refines it.
    pub fn field(&mut self, key: impl Into<String>, name: impl Into<String>) -> &mut FieldBuilder {
        self.fields.push(FieldBuilder::new(key, name));
        let last = self.fields.len() - 1;
        &mut self.fields[last]
    }

    /// Places it at `order` (its position by default).
    pub const fn order(&mut self, order: i64) -> &mut Self {
        self.order = Some(order);
        self
    }

    fn to_data(&self, position: usize) -> GroupDefinitionData {
        GroupDefinitionData {
            key: self.key.clone(),
            name: self.name.clone(),
            order: Some(
                self.order
                    .unwrap_or_else(|| i64::try_from(position).unwrap_or(i64::MAX)),
            ),
            fields: self
                .fields
                .iter()
                .enumerate()
                .map(|(position, field)| field.to_data(position))
                .collect(),
        }
    }
}

/// A field of a group being defined.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldBuilder {
    key: String,
    name: String,
    field_type: String,
    help: Option<String>,
    autofill: Option<String>,
    options: Option<Value>,
    rules: Option<Vec<Value>>,
    messages: Option<Map<String, Value>>,
    conditions: Vec<Value>,
    order: Option<i64>,
}

impl FieldBuilder {
    fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            field_type: "text".to_owned(),
            help: None,
            autofill: None,
            options: None,
            rules: None,
            messages: None,
            conditions: Vec::new(),
            order: None,
        }
    }

    /// Its type (a `FORMS_FIELD_TYPES` name, or any resolver's).
    pub fn r#type(&mut self, field_type: impl Into<String>) -> &mut Self {
        self.field_type = field_type.into();
        self
    }

    /// Its help text.
    pub fn help(&mut self, help: impl Into<String>) -> &mut Self {
        self.help = Some(help.into());
        self
    }

    /// Its autofill: a registered autofill's name, or a literal default.
    pub fn autofill(&mut self, autofill: impl Into<String>) -> &mut Self {
        self.autofill = Some(autofill.into());
        self
    }

    /// Its options (value → label).
    pub fn options(&mut self, options: Value) -> &mut Self {
        self.options = Some(options);
        self
    }

    /// Its validation rules (Laravel's: `"max:50"`, or `["max", 50]`), replacing any; with
    /// messages by rule.
    pub fn rules<R: Into<Value>>(
        &mut self,
        rules: impl IntoIterator<Item = R>,
        messages: Map<String, Value>,
    ) -> &mut Self {
        self.rules = Some(rules.into_iter().map(Into::into).collect());
        if !messages.is_empty() {
            self.messages(messages);
        }
        self
    }

    /// Messages by rule (`"max" => "At most :max, please."`), merged over earlier ones.
    pub fn messages(&mut self, messages: Map<String, Value>) -> &mut Self {
        self.messages.get_or_insert_with(Map::new).extend(messages);
        self
    }

    /// Required.
    pub fn required(&mut self) -> &mut Self {
        self.with_rule("required");
        self
    }

    /// An `email` field with the `email` rule.
    pub fn email(&mut self) -> &mut Self {
        self.with_rule("email");
        self.r#type("email")
    }

    /// A `textarea` field.
    pub fn textarea(&mut self) -> &mut Self {
        self.r#type("textarea")
    }

    /// A `checkbox` field with the `boolean` rule.
    pub fn checkbox(&mut self) -> &mut Self {
        self.with_rule("boolean");
        self.r#type("checkbox")
    }

    /// A `number` field with the `numeric` rule.
    pub fn number(&mut self) -> &mut Self {
        self.with_rule("numeric");
        self.r#type("number")
    }

    /// A `date` field with the `date` rule.
    pub fn date(&mut self) -> &mut Self {
        self.with_rule("date");
        self.r#type("date")
    }

    /// A `file` field (stored in the media library).
    pub fn file(&mut self) -> &mut Self {
        self.r#type("file")
    }

    /// A `select` field with its options.
    pub fn select(&mut self, options: Value) -> &mut Self {
        self.r#type("select").options(options)
    }

    /// Shows only while the field `field` (a key in the form, or `group.field`) compares to
    /// `value` by `operator` (`=`, `!=`, `in`, `not_in`, `filled`, `empty`).
    pub fn visible_when(&mut self, field: impl Into<String>, value: impl Into<Value>, operator: &str) -> &mut Self {
        self.conditions
            .push(json!({ "field": field.into(), "operator": operator, "value": value.into() }));
        self
    }

    /// Required, and shown only while the condition holds.
    pub fn required_when(&mut self, field: impl Into<String>, value: impl Into<Value>, operator: &str) -> &mut Self {
        self.required();
        self.visible_when(field, value, operator)
    }

    /// Places it at `order` (its position by default).
    pub const fn order(&mut self, order: i64) -> &mut Self {
        self.order = Some(order);
        self
    }

    fn with_rule(&mut self, rule: &str) {
        let rules = self.rules.get_or_insert_with(Vec::new);
        if !rules.iter().any(|existing| existing.as_str() == Some(rule)) {
            rules.push(Value::String(rule.to_owned()));
        }
    }

    fn to_data(&self, position: usize) -> FieldDefinitionData {
        FieldDefinitionData {
            key: self.key.clone(),
            name: self.name.clone(),
            field_type: self.field_type.clone(),
            help: self.help.clone(),
            autofill: self.autofill.clone(),
            options: self.options.clone(),
            validations: self.rules.clone().map(Value::Array),
            order: Some(
                self.order
                    .unwrap_or_else(|| i64::try_from(position).unwrap_or(i64::MAX)),
            ),
            conditions: if self.conditions.is_empty() {
                None
            } else {
                Some(Value::Array(self.conditions.clone()))
            },
            messages: self.messages.clone().map(Value::Object),
        }
    }
}

/// Changes to a live form: [`save`](Self::save) writes them. What isn't set keeps its value;
/// groups and fields are matched by key, added when new.
#[derive(Debug, Clone)]
pub struct UpdateFormBuilder {
    form: Form,
    name: Option<String>,
    expires_at: Option<Timestamp>,
    is_public: Option<bool>,
    groups: Vec<GroupBuilder>,
}

impl UpdateFormBuilder {
    /// Changes to `form`.
    #[must_use]
    pub const fn new(form: Form) -> Self {
        Self {
            form,
            name: None,
            expires_at: None,
            is_public: None,
            groups: Vec::new(),
        }
    }

    /// Renames it.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Takes submissions, or not.
    #[must_use]
    pub const fn public(mut self, public: bool) -> Self {
        self.is_public = Some(public);
        self
    }

    /// Stops taking submissions at `expires_at`.
    #[must_use]
    pub const fn expires_at(mut self, expires_at: Timestamp) -> Self {
        self.expires_at = Some(expires_at);
        self
    }

    /// Adds or changes a group, filled by `build`.
    #[must_use]
    pub fn group(
        mut self,
        key: impl Into<String>,
        name: impl Into<String>,
        build: impl FnOnce(&mut GroupBuilder),
    ) -> Self {
        let mut group = GroupBuilder::new(key, name);
        build(&mut group);
        self.groups.push(group);
        self
    }

    /// The definition.
    #[must_use]
    pub fn to_data(&self) -> FormDefinitionData {
        FormDefinitionData {
            key: self.form.key.clone(),
            name: self.name.clone().unwrap_or_else(|| self.form.name.clone()),
            expires_at: self.expires_at.or(self.form.expires_at),
            is_public: self.is_public.unwrap_or(self.form.is_public),
            groups: groups_data(&self.groups),
        }
    }

    /// Writes the changes.
    ///
    /// # Errors
    ///
    /// As [`FormsApi::update_from`](crate::FormsApi::update_from).
    pub async fn save(self) -> Result<Form, FormsError> {
        api().await?.update_from(self.to_data()).await
    }
}
