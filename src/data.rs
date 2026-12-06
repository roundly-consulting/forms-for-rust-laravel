//! Input and output structs: the PHP twin's DTOs.

use approvals_for_rust_laravel::ApprovalRule;
use attributes_for_rust_laravel::AttributeValue;
use indexmap::IndexMap;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

use crate::enums::SubmissionStatus;
use crate::error::FormsError;
use crate::input::SubmissionInput;
use crate::keys::HostKey;
use crate::models::Field;
use crate::php;

/// A form as declared: its key, name, expiry, public switch and groups (the PHP
/// `FormDefinitionData`). Build one with [`FormDefinitionData::new`] or read the PHP twin's array
/// shape with [`FormDefinitionData::from_value`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FormDefinitionData {
    /// The key a form is found by.
    pub key: String,
    /// The name.
    pub name: String,
    /// When it stops taking submissions.
    pub expires_at: Option<Timestamp>,
    /// Whether it takes submissions.
    pub is_public: bool,
    /// Its groups, in order.
    pub groups: Vec<GroupDefinitionData>,
}

/// A group (section) as declared (the PHP `GroupDefinitionData`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GroupDefinitionData {
    /// The key, unique within its form.
    pub key: String,
    /// The name.
    pub name: String,
    /// Its position; `None`: its index in the definition.
    pub order: Option<i64>,
    /// Its fields, in order.
    pub fields: Vec<FieldDefinitionData>,
}

/// A field as declared (the PHP `FieldDefinitionData`). The JSON columns hold the PHP twin's
/// arrays as given: `options` (value → label), `validations` (Laravel rule strings),
/// `conditions` (`[{field, operator, value}]`) and `messages` (rule → message).
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDefinitionData {
    /// The key, unique within its group.
    pub key: String,
    /// The name, also the validation label.
    pub name: String,
    /// The type (`text` by default), which picks its resolver and its typed read.
    pub field_type: String,
    /// A help text.
    pub help: Option<String>,
    /// A registered autofill's name, or a literal default value.
    pub autofill: Option<String>,
    /// The options.
    pub options: Option<Value>,
    /// The validation rules.
    pub validations: Option<Value>,
    /// Its position; `None`: its index in the group.
    pub order: Option<i64>,
    /// The visibility conditions.
    pub conditions: Option<Value>,
    /// Per-rule validation messages.
    pub messages: Option<Value>,
}

impl Default for FieldDefinitionData {
    fn default() -> Self {
        Self {
            key: String::new(),
            name: String::new(),
            field_type: "text".to_owned(),
            help: None,
            autofill: None,
            options: None,
            validations: None,
            order: None,
            conditions: None,
            messages: None,
        }
    }
}

fn invalid(message: impl Into<String>) -> FormsError {
    FormsError::InvalidDefinition(message.into())
}

/// `(string) $data[$key]` for a required scalar.
fn required_string(data: &Map<String, Value>, key: &str, what: &str) -> Result<String, FormsError> {
    match data.get(key) {
        Some(value @ (Value::String(_) | Value::Number(_) | Value::Bool(_))) => Ok(php::string(value)),
        Some(Value::Null) | None => Err(invalid(format!("a {what} needs a `{key}`"))),
        Some(_) => Err(invalid(format!("a {what}'s `{key}` must be a string"))),
    }
}

/// `isset($data[$key]) ? (string) $data[$key] : null`.
fn optional_string(data: &Map<String, Value>, key: &str, what: &str) -> Result<Option<String>, FormsError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value @ (Value::String(_) | Value::Number(_) | Value::Bool(_))) => Ok(Some(php::string(value))),
        Some(_) => Err(invalid(format!("a {what}'s `{key}` must be a string"))),
    }
}

/// `isset($data['order']) ? (int) $data['order'] : null`.
fn optional_order(data: &Map<String, Value>) -> Option<i64> {
    data.get("order").filter(|value| !value.is_null()).map(php::int_value)
}

/// An array column (`?array`): absent or null is `None`, an array or object is kept as given.
fn optional_array(value: Option<&Value>, key: &str) -> Result<Option<Value>, FormsError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(array @ (Value::Array(_) | Value::Object(_))) => Ok(Some(array.clone())),
        Some(_) => Err(invalid(format!("a field's `{key}` must be an array"))),
    }
}

/// A list of definition objects (`array_map` over a PHP array's values).
fn objects<'a>(value: Option<&'a Value>, what: &str) -> Result<Vec<&'a Map<String, Value>>, FormsError> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_object()
                    .ok_or_else(|| invalid(format!("every {what} must be an array")))
            })
            .collect(),
        Some(Value::Object(map)) => map
            .values()
            .map(|item| {
                item.as_object()
                    .ok_or_else(|| invalid(format!("every {what} must be an array")))
            })
            .collect(),
        Some(_) => Err(invalid(format!("the {what}s must be an array"))),
    }
}

impl FormDefinitionData {
    /// A definition with no expiry, not public, without groups.
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    /// Reads the PHP twin's definition array (`FormDefinitionData::fromArray`): `key`, `name`,
    /// `expiresAt`/`expires_at` (a date string, a Unix timestamp or null), `isPublic`/`is_public`
    /// and `groups`.
    ///
    /// # Errors
    ///
    /// [`FormsError::InvalidDefinition`] for a definition that isn't an object, misses a key or a
    /// name, or holds an expiry that isn't a date.
    pub fn from_value(value: &Value) -> Result<Self, FormsError> {
        let data = value
            .as_object()
            .ok_or_else(|| invalid("a form definition must be an array"))?;
        let expires_at = data
            .get("expiresAt")
            .filter(|value| !value.is_null())
            .or_else(|| data.get("expires_at"));
        let is_public = data
            .get("isPublic")
            .filter(|value| !value.is_null())
            .or_else(|| data.get("is_public"));
        Ok(Self {
            key: required_string(data, "key", "form")?,
            name: required_string(data, "name", "form")?,
            expires_at: expiry(expires_at)?,
            is_public: is_public.is_some_and(php::truthy),
            groups: objects(data.get("groups"), "group")?
                .into_iter()
                .map(GroupDefinitionData::from_map)
                .collect::<Result<_, _>>()?,
        })
    }

    /// Takes submissions.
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

    /// Adds a group.
    #[must_use]
    pub fn group(mut self, group: GroupDefinitionData) -> Self {
        self.groups.push(group);
        self
    }
}

/// `expiresAt`: null or blank → none, an integer → a Unix timestamp, a string → a parsed date.
fn expiry(value: Option<&Value>) -> Result<Option<Timestamp>, FormsError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if php::trim(text).is_empty() => Ok(None),
        Some(Value::Number(number)) if number.is_i64() => number
            .as_i64()
            .and_then(|seconds| Timestamp::from_second(seconds).ok())
            .map(Some)
            .ok_or_else(|| invalid("a form definition's expires_at is out of range")),
        Some(Value::String(text)) => crate::validation::dates::parse(text)
            .map(Some)
            .ok_or_else(|| invalid(format!("a form definition's expires_at [{text}] is not a date"))),
        Some(_) => Err(invalid(
            "a form definition's expires_at must be a date string, a timestamp or a date",
        )),
    }
}

impl GroupDefinitionData {
    /// A group without fields, ordered by its position.
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    /// Reads the PHP twin's group array (`GroupDefinitionData::fromArray`).
    ///
    /// # Errors
    ///
    /// [`FormsError::InvalidDefinition`] for a group that isn't an object or misses a key or a
    /// name.
    pub fn from_value(value: &Value) -> Result<Self, FormsError> {
        Self::from_map(
            value
                .as_object()
                .ok_or_else(|| invalid("every group must be an array"))?,
        )
    }

    fn from_map(data: &Map<String, Value>) -> Result<Self, FormsError> {
        Ok(Self {
            key: required_string(data, "key", "group")?,
            name: required_string(data, "name", "group")?,
            order: optional_order(data),
            fields: objects(data.get("fields"), "field")?
                .into_iter()
                .map(FieldDefinitionData::from_map)
                .collect::<Result<_, _>>()?,
        })
    }

    /// Places it at `order`.
    #[must_use]
    pub const fn order(mut self, order: i64) -> Self {
        self.order = Some(order);
        self
    }

    /// Adds a field.
    #[must_use]
    pub fn field(mut self, field: FieldDefinitionData) -> Self {
        self.fields.push(field);
        self
    }
}

impl FieldDefinitionData {
    /// A `text` field.
    pub fn new(key: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            ..Self::default()
        }
    }

    /// Reads the PHP twin's field array (`FieldDefinitionData::fromArray`); `rules` is read when
    /// `validations` isn't given.
    ///
    /// # Errors
    ///
    /// [`FormsError::InvalidDefinition`] for a field that isn't an object, misses a key or a
    /// name, or holds a non-array in an array column.
    pub fn from_value(value: &Value) -> Result<Self, FormsError> {
        Self::from_map(
            value
                .as_object()
                .ok_or_else(|| invalid("every field must be an array"))?,
        )
    }

    fn from_map(data: &Map<String, Value>) -> Result<Self, FormsError> {
        let validations = data
            .get("validations")
            .filter(|value| !value.is_null())
            .or_else(|| data.get("rules"));
        Ok(Self {
            key: required_string(data, "key", "field")?,
            name: required_string(data, "name", "field")?,
            field_type: optional_string(data, "type", "field")?.unwrap_or_else(|| "text".to_owned()),
            help: optional_string(data, "help", "field")?,
            autofill: optional_string(data, "autofill", "field")?,
            options: optional_array(data.get("options"), "options")?,
            validations: optional_array(validations, "validations")?,
            order: optional_order(data),
            conditions: optional_array(data.get("conditions"), "conditions")?,
            messages: optional_array(data.get("messages"), "messages")?,
        })
    }
}

/// What a submit, draft or finalize did (the PHP `SubmissionResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmissionResult {
    /// The submission's uuid.
    pub uuid: String,
    /// The rows it wrote: one per field.
    pub field_count: usize,
    /// When.
    pub submitted_at: Timestamp,
}

/// One submission put back together (the PHP `AssembledSubmission`): its values by field key, in
/// group then field order. A key two groups share reads `group.field`.
#[derive(Debug, Clone, PartialEq)]
pub struct AssembledSubmission {
    /// The uuid.
    pub uuid: String,
    /// The values, typed by their field types.
    pub values: IndexMap<String, AttributeValue>,
    /// The sender's key.
    pub sender_id: Option<HostKey>,
    /// The sender's morph name.
    pub sender_type: Option<String>,
    /// When it was submitted (its first row's creation).
    pub submitted_at: Option<Timestamp>,
}

impl AssembledSubmission {
    /// The value under `key`, or `default`.
    #[must_use]
    pub fn value(&self, key: &str, default: AttributeValue) -> AttributeValue {
        match self.values.get(key) {
            Some(value) if !value.is_null() => value.clone(),
            _ => default,
        }
    }

    /// The sender.
    #[must_use]
    pub fn sender(&self) -> Option<ModelRef> {
        crate::models::sender_of(self.sender_type.as_ref(), self.sender_id.as_ref())
    }
}

/// A submission to store final (the PHP `submit($form, $request, $sender, $bypassClosed)`).
#[derive(Debug, Clone, Default)]
pub struct Submit {
    /// The input: the form's values under `form.group.field`, and the uploads.
    pub input: SubmissionInput,
    /// Who sends it.
    pub sender: Option<ModelRef>,
    /// Stores it even when the form doesn't take submissions.
    pub bypass_closed: bool,
}

impl Submit {
    /// The input, sent anonymously.
    #[must_use]
    pub fn new(input: SubmissionInput) -> Self {
        Self {
            input,
            ..Self::default()
        }
    }

    /// Sent by `sender`.
    #[must_use]
    pub fn by(mut self, sender: ModelRef) -> Self {
        self.sender = Some(sender);
        self
    }

    /// Stored even when the form is closed.
    #[must_use]
    pub const fn bypass_closed(mut self) -> Self {
        self.bypass_closed = true;
        self
    }
}

/// A draft to store, or to resume (the PHP `draft($form, $request, $sender, $uuid,
/// $bypassClosed)`).
#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// The input.
    pub input: SubmissionInput,
    /// Who sends it.
    pub sender: Option<ModelRef>,
    /// The draft it replaces: the same form's, the same sender's.
    pub uuid: Option<String>,
    /// Stores it even when the form doesn't take submissions.
    pub bypass_closed: bool,
}

impl Draft {
    /// A new draft of the input, sent anonymously.
    #[must_use]
    pub fn new(input: SubmissionInput) -> Self {
        Self {
            input,
            ..Self::default()
        }
    }

    /// Sent by `sender`.
    #[must_use]
    pub fn by(mut self, sender: ModelRef) -> Self {
        self.sender = Some(sender);
        self
    }

    /// Replaces the draft `uuid`.
    #[must_use]
    pub fn resuming(mut self, uuid: impl Into<String>) -> Self {
        self.uuid = Some(uuid.into());
        self
    }

    /// Stored even when the form is closed.
    #[must_use]
    pub const fn bypass_closed(mut self) -> Self {
        self.bypass_closed = true;
        self
    }
}

/// One field's answer, written straight to a final submission (the PHP
/// `createSubmission($field, $value, $sender, $uuid, $bypassClosed)`).
#[derive(Debug, Clone, PartialEq)]
pub struct FieldAnswer {
    /// The stored value: `{"value": …}`.
    pub value: Value,
    /// Who sends it.
    pub sender: Option<ModelRef>,
    /// The final submission it joins (a new one when it doesn't exist yet).
    pub uuid: Option<String>,
    /// Stores it even when the form doesn't take submissions.
    pub bypass_closed: bool,
}

impl FieldAnswer {
    /// The stored value (`{"value": …}`), in a new submission, sent anonymously.
    #[must_use]
    pub const fn new(value: Value) -> Self {
        Self {
            value,
            sender: None,
            uuid: None,
            bypass_closed: false,
        }
    }

    /// Sent by `sender`.
    #[must_use]
    pub fn by(mut self, sender: ModelRef) -> Self {
        self.sender = Some(sender);
        self
    }

    /// Joins the final submission `uuid`.
    #[must_use]
    pub fn joining(mut self, uuid: impl Into<String>) -> Self {
        self.uuid = Some(uuid.into());
        self
    }

    /// Stored even when the form is closed.
    #[must_use]
    pub const fn bypass_closed(mut self) -> Self {
        self.bypass_closed = true;
        self
    }
}

/// The round a review opens: who decides, and how they resolve it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenReview {
    /// The reviewers.
    pub approvers: Vec<ModelRef>,
    /// How their decisions resolve the round.
    pub rule: ApprovalRule,
    /// The approvals (or the weight) a quorum or weighted round needs.
    pub quorum: Option<i64>,
}

impl OpenReview {
    /// A unanimous round of `approvers`.
    #[must_use]
    pub fn new(approvers: impl IntoIterator<Item = ModelRef>) -> Self {
        Self {
            approvers: approvers.into_iter().collect(),
            ..Self::default()
        }
    }
}

/// One submission row to write (the PHP `SubmissionData`).
#[derive(Debug, Clone, PartialEq)]
pub struct SubmissionData {
    /// The submission's uuid.
    pub uuid: String,
    /// Who sends it.
    pub sender: Option<ModelRef>,
    /// The field's form.
    pub form_id: i64,
    /// The field's group.
    pub group_id: i64,
    /// The field.
    pub field_id: i64,
    /// The stored value: `{"value": …}`.
    pub value: Value,
    /// The row's status (`null` reads as final).
    pub status: Option<SubmissionStatus>,
    /// The whole submission it belongs to; found or created by uuid when absent.
    pub form_submission_id: Option<i64>,
}

impl SubmissionData {
    /// A row answering `field`.
    #[must_use]
    pub fn for_field(field: &Field, uuid: impl Into<String>, value: Value, sender: Option<ModelRef>) -> Self {
        Self {
            uuid: uuid.into(),
            sender,
            form_id: field.form_id,
            group_id: field.group_id,
            field_id: field.id,
            value,
            status: None,
            form_submission_id: None,
        }
    }

    /// With the row's status.
    #[must_use]
    pub const fn status(mut self, status: SubmissionStatus) -> Self {
        self.status = Some(status);
        self
    }

    /// Belonging to the whole submission `id`.
    #[must_use]
    pub const fn in_submission(mut self, id: i64) -> Self {
        self.form_submission_id = Some(id);
        self
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_the_php_shape() {
        let definition = FormDefinitionData::from_value(&json!({
            "key": "contact", "name": 5, "isPublic": "1", "expires_at": 0,
            "groups": [{"key": "g", "name": "G", "order": "3x", "fields": [
                {"key": "a", "name": "A", "rules": ["required"], "type": null},
                {"key": "b", "name": "B", "validations": ["email"], "rules": ["required"], "order": 2},
            ]}],
        }))
        .unwrap();
        assert_eq!(definition.name, "5");
        assert!(definition.is_public);
        assert_eq!(definition.expires_at, Timestamp::from_second(0).ok());
        assert_eq!(definition.groups[0].order, Some(3));
        assert_eq!(definition.groups[0].fields[0].field_type, "text");
        assert_eq!(definition.groups[0].fields[0].validations, Some(json!(["required"])));
        assert_eq!(definition.groups[0].fields[1].validations, Some(json!(["email"])));
        assert_eq!(definition.groups[0].fields[1].order, Some(2));
    }

    #[test]
    fn refuses_broken_definitions() {
        for broken in [
            json!("x"),
            json!({"name": "A"}),
            json!({"key": "a", "name": "A", "expires_at": "not a date"}),
            json!({"key": "a", "name": "A", "expires_at": [1]}),
            json!({"key": "a", "name": "A", "groups": "x"}),
            json!({"key": "a", "name": "A", "groups": ["x"]}),
            json!({"key": "a", "name": "A", "groups": [{"key": "g", "name": "G", "fields": [{"key": "f", "name": "F", "options": "x"}]}]}),
            json!({"key": ["a"], "name": "A"}),
            json!({"key": "a", "name": "A", "groups": [{"key": "g", "name": "G", "fields": [{"key": "f", "name": "F", "help": []}]}]}),
        ] {
            assert!(matches!(
                FormDefinitionData::from_value(&broken),
                Err(FormsError::InvalidDefinition(_))
            ));
        }
        assert!(GroupDefinitionData::from_value(&json!(1)).is_err());
        assert!(FieldDefinitionData::from_value(&json!(1)).is_err());
        let blank = FormDefinitionData::from_value(&json!({"key": "a", "name": "A", "expires_at": " "})).unwrap();
        assert_eq!(blank.expires_at, None);
        let dated =
            FormDefinitionData::from_value(&json!({"key": "a", "name": "A", "expiresAt": "2099-01-02 03:04:05"}));
        assert_eq!(dated.unwrap().expires_at, Timestamp::from_second(4_071_006_245).ok());
    }

    #[test]
    fn builders_and_assembled_values() {
        let definition = FormDefinitionData::new("k", "K").public(true).group(
            GroupDefinitionData::new("g", "G")
                .order(2)
                .field(FieldDefinitionData::new("f", "F")),
        );
        assert!(definition.is_public);
        assert_eq!(definition.groups[0].fields[0].field_type, "text");
        #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
        let sender: HostKey = 3;
        #[cfg(feature = "uuid-keys")]
        let sender = laravel::str::uuid7();
        #[cfg(feature = "ulid-keys")]
        let sender = laravel::str::ulid();
        let assembled = AssembledSubmission {
            uuid: "u".to_owned(),
            values: IndexMap::from([
                ("a".to_owned(), AttributeValue::Null),
                ("b".to_owned(), AttributeValue::Int(1)),
            ]),
            sender_id: Some(sender),
            sender_type: Some("user".to_owned()),
            submitted_at: None,
        };
        assert_eq!(assembled.value("a", AttributeValue::Int(9)), AttributeValue::Int(9));
        assert_eq!(assembled.value("b", AttributeValue::Null), AttributeValue::Int(1));
        assert_eq!(assembled.sender(), Some(ModelRef::new("user", sender)));
    }
}
