use laravel::model::create;

use super::transaction;
use crate::data::{FieldDefinitionData, FormDefinitionData, GroupDefinitionData};
use crate::error::FormsError;
use crate::models::{Field, Form, Group};

/// Creates a form with its groups and fields, in one transaction (the PHP `CreateFormAction`).
/// A group or field without an order takes its position in the definition.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateForm;

impl CreateForm {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The created form.
    ///
    /// # Errors
    ///
    /// A database error: a live form with the key exists, say.
    pub async fn execute(&self, data: FormDefinitionData) -> Result<Form, FormsError> {
        transaction(async || {
            let form = create!(Form {
                key: data.key.clone(),
                name: data.name.clone(),
                expires_at: data.expires_at,
                is_public: data.is_public,
            })
            .await?;
            for (position, group) in data.groups.iter().enumerate() {
                create_group(&form, group, position).await?;
            }
            Ok(form)
        })
        .await
    }
}

/// Creates a group of `form` with its fields.
pub(crate) async fn create_group(
    form: &Form,
    data: &GroupDefinitionData,
    position: usize,
) -> Result<Group, FormsError> {
    let group = create!(Group {
        form_id: form.id,
        key: data.key.clone(),
        name: data.name.clone(),
        order: data.order.unwrap_or_else(|| order_of(position)),
    })
    .await?;
    for (position, field) in data.fields.iter().enumerate() {
        create_field(form, &group, field, position).await?;
    }
    Ok(group)
}

/// Creates a field of `group`.
pub(crate) async fn create_field(
    form: &Form,
    group: &Group,
    data: &FieldDefinitionData,
    position: usize,
) -> Result<Field, FormsError> {
    crate::validation::ensure_runnable(data.validations.as_ref())?;
    Ok(create!(Field {
        form_id: form.id,
        group_id: group.id,
        key: data.key.clone(),
        name: data.name.clone(),
        r#type: data.field_type.clone(),
        help: data.help.clone(),
        autofill: data.autofill.clone(),
        options: data.options.clone(),
        validations: data.validations.clone(),
        conditions: data.conditions.clone(),
        messages: data.messages.clone(),
        order: data.order.unwrap_or_else(|| order_of(position)),
    })
    .await?)
}

/// A definition position as an order.
pub(crate) fn order_of(position: usize) -> i64 {
    i64::try_from(position).unwrap_or(i64::MAX)
}
