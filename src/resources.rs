//! The JSON a client receives (the PHP `FormResource`, `GroupResource` and `FieldResource`): a
//! form's definition, with no class name anywhere.

use serde::Serialize;
use serde_json::Value;

use crate::models::{Field, Form, Group};

/// A form: its key, name, expiry (`Y-m-d H:i:s`, UTC), public switch, and its groups when they
/// were loaded ([`FormsApi::find`](crate::FormsApi::find) loads them).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FormResource {
    /// The key.
    pub key: String,
    /// The name.
    pub name: String,
    /// When it stops taking submissions.
    pub expires_at: Option<String>,
    /// Whether it takes submissions.
    pub is_public: bool,
    /// Its groups, in order (absent when not loaded).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<GroupResource>>,
}

impl FormResource {
    /// The resource of `form`, its autofills filled.
    pub async fn of(form: &Form) -> Self {
        let groups = match form.groups.try_loaded() {
            Some(groups) => {
                let mut resources = Vec::with_capacity(groups.len());
                for group in groups {
                    resources.push(GroupResource::of(group).await);
                }
                Some(resources)
            }
            None => None,
        };
        Self {
            key: form.key.clone(),
            name: form.name.clone(),
            expires_at: form
                .expires_at
                .map(|expires_at| expires_at.strftime("%Y-%m-%d %H:%M:%S").to_string()),
            is_public: form.is_public,
            groups,
        }
    }
}

/// A group: its key, name, position, and its fields when they were loaded.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GroupResource {
    /// The key.
    pub key: String,
    /// The name.
    pub name: String,
    /// Its position.
    pub order: i64,
    /// Its fields, in order (absent when not loaded).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<FieldResource>>,
}

impl GroupResource {
    /// The resource of `group`.
    pub async fn of(group: &Group) -> Self {
        let fields = match group.fields.try_loaded() {
            Some(fields) => {
                let mut resources = Vec::with_capacity(fields.len());
                for field in fields {
                    resources.push(FieldResource::of(field).await);
                }
                Some(resources)
            }
            None => None,
        };
        Self {
            key: group.key.clone(),
            name: group.name.clone(),
            order: group.order,
            fields,
        }
    }
}

/// A field: its key, name, help, type, autofill, options, rules and position.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldResource {
    /// The key.
    pub key: String,
    /// The name.
    pub name: String,
    /// The help text.
    pub help: Option<String>,
    /// The type.
    #[serde(rename = "type")]
    pub field_type: String,
    /// Whether it fills itself, and the value.
    pub autofill: AutofillResource,
    /// Whether it has options, and them.
    pub options: OptionsResource,
    /// Whether it has rules, and them.
    pub validations: ValidationsResource,
    /// Its position.
    pub order: i64,
}

/// A field's autofill.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AutofillResource {
    /// Whether it has one.
    pub enabled: bool,
    /// The value it fills.
    pub value: Value,
}

/// A field's options.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OptionsResource {
    /// Whether it has any.
    pub has_options: bool,
    /// Them, as stored.
    pub values: Option<Value>,
}

/// A field's rules.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ValidationsResource {
    /// Whether it has any.
    pub has_validations: bool,
    /// Them, as stored.
    pub validations: Option<Value>,
}

impl FieldResource {
    /// The resource of `field`, its autofill filled.
    pub async fn of(field: &Field) -> Self {
        Self {
            key: field.key.clone(),
            name: field.name.clone(),
            help: field.help.clone(),
            field_type: field.r#type.clone(),
            autofill: AutofillResource {
                enabled: field
                    .autofill
                    .as_deref()
                    .is_some_and(|autofill| !crate::php::trim(autofill).is_empty()),
                value: field.autofill_value().await,
            },
            options: OptionsResource {
                has_options: field.has_options(),
                values: field.options.clone(),
            },
            validations: ValidationsResource {
                has_validations: field.has_validations(),
                validations: field.validations.clone(),
            },
            order: field.order,
        }
    }
}
