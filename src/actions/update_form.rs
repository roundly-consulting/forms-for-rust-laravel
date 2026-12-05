use serde_json::Value;

use super::create_form::{create_field, create_group, order_of};
use super::find_form::load;
use super::transaction;
use crate::data::{FieldDefinitionData, FormDefinitionData, GroupDefinitionData};
use crate::error::FormsError;
use crate::models::{Field, Form, Group};
use crate::php;

/// Updates a live form from a definition (the PHP `UpdateFormAction`): its name, public switch
/// and expiry; each group by key (created when new, renamed or moved when changed); each field by
/// key within its group. Only what changed is written, so only that fires an updated event.
/// Groups and fields the definition doesn't name are kept.
#[derive(Debug, Clone, Copy, Default)]
pub struct UpdateForm;

impl UpdateForm {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The form, reloaded with its live groups and fields.
    ///
    /// # Errors
    ///
    /// [`FormsError::FormNotFound`] when no live form has the key,
    /// [`FormsError::MultipleFormsFound`] when several do, or a database error.
    pub async fn execute(&self, data: FormDefinitionData) -> Result<Form, FormsError> {
        let mut forms = load(Form::for_key(&data.key) & Form::kept()).await?;
        if forms.len() > 1 {
            return Err(FormsError::MultipleFormsFound { key: data.key });
        }
        let form = forms
            .pop()
            .ok_or_else(|| FormsError::FormNotFound { key: data.key.clone() })?;
        transaction(async || {
            sync_form(&form, &data).await?;
            let groups = form.groups.try_loaded().unwrap_or_default();
            for (position, group) in data.groups.iter().enumerate() {
                sync_group(&form, groups, group, position).await?;
            }
            Ok(())
        })
        .await?;
        load(Form::id.eq(form.id))
            .await?
            .pop()
            .ok_or(FormsError::FormNotFound { key: data.key })
    }
}

/// `$a != $b`, PHP's loose way.
fn differs(current: &Value, next: &Value) -> bool {
    !php::loose_eq(current, next)
}

fn text(value: Option<&String>) -> Value {
    value.map_or(Value::Null, |text| Value::String(text.clone()))
}

fn json(value: Option<&Value>) -> Value {
    value.cloned().unwrap_or(Value::Null)
}

async fn sync_form(form: &Form, data: &FormDefinitionData) -> Result<(), FormsError> {
    // The update builder borrows the model mutably; the loaded form stays as read.
    let mut target = form.clone();
    let mut update = target.update();
    if differs(&Value::String(form.name.clone()), &Value::String(data.name.clone())) {
        update = update.name(data.name.clone());
    }
    if form.is_public != data.is_public {
        update = update.is_public(data.is_public);
    }
    if form.expires_at != data.expires_at {
        update = update.expires_at(data.expires_at);
    }
    update.await?;
    Ok(())
}

async fn sync_group(
    form: &Form,
    groups: &[Group],
    data: &GroupDefinitionData,
    position: usize,
) -> Result<(), FormsError> {
    let order = data.order.unwrap_or_else(|| order_of(position));
    let Some(group) = groups.iter().find(|group| group.key == data.key) else {
        let mut data = data.clone();
        data.order = Some(order);
        create_group(form, &data, position).await?;
        return Ok(());
    };
    let mut target = group.clone();
    let mut update = target.update();
    if differs(&Value::String(group.name.clone()), &Value::String(data.name.clone())) {
        update = update.name(data.name.clone());
    }
    if group.order != order {
        update = update.order(order);
    }
    update.await?;
    let fields = group.fields.try_loaded().unwrap_or_default();
    for (position, field) in data.fields.iter().enumerate() {
        sync_field(form, group, fields, field, position).await?;
    }
    Ok(())
}

async fn sync_field(
    form: &Form,
    group: &Group,
    fields: &[Field],
    data: &FieldDefinitionData,
    position: usize,
) -> Result<(), FormsError> {
    crate::validation::ensure_runnable(data.validations.as_ref())?;
    let order = data.order.unwrap_or_else(|| order_of(position));
    let Some(field) = fields.iter().find(|field| field.key == data.key) else {
        let mut data = data.clone();
        data.order = Some(order);
        create_field(form, group, &data, position).await?;
        return Ok(());
    };
    let mut target = field.clone();
    let mut update = target.update();
    if differs(&Value::String(field.name.clone()), &Value::String(data.name.clone())) {
        update = update.name(data.name.clone());
    }
    if differs(
        &Value::String(field.r#type.clone()),
        &Value::String(data.field_type.clone()),
    ) {
        update = update.r#type(data.field_type.clone());
    }
    if differs(&text(field.help.as_ref()), &text(data.help.as_ref())) {
        update = update.help(data.help.clone());
    }
    if differs(&text(field.autofill.as_ref()), &text(data.autofill.as_ref())) {
        update = update.autofill(data.autofill.clone());
    }
    if differs(&json(field.options.as_ref()), &json(data.options.as_ref())) {
        update = update.options(data.options.clone());
    }
    if differs(&json(field.validations.as_ref()), &json(data.validations.as_ref())) {
        update = update.validations(data.validations.clone());
    }
    if differs(&json(field.conditions.as_ref()), &json(data.conditions.as_ref())) {
        update = update.conditions(data.conditions.clone());
    }
    if differs(&json(field.messages.as_ref()), &json(data.messages.as_ref())) {
        update = update.messages(data.messages.clone());
    }
    if field.order != order {
        update = update.order(order);
    }
    update.await?;
    Ok(())
}
