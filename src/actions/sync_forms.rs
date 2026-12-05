use super::{CreateForm, UpdateForm};
use crate::config::FormsConfig;
use crate::data::FormDefinitionData;
use crate::error::FormsError;
use crate::models::Form;

/// Creates or updates forms from definitions: `FORMS_DEFINITIONS` when none are given (the PHP
/// `SyncFormsAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct SyncForms {
    create: CreateForm,
    update: UpdateForm,
}

impl SyncForms {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            create: CreateForm::new(),
            update: UpdateForm::new(),
        }
    }

    /// The keys it synced, in order.
    ///
    /// # Errors
    ///
    /// [`FormsError::InvalidConfiguration`] for definitions in the config that don't read, or a
    /// database error.
    pub async fn execute(&self, definitions: Option<Vec<FormDefinitionData>>) -> Result<Vec<String>, FormsError> {
        let definitions = match definitions {
            Some(definitions) => definitions,
            None => FormsConfig::current().definition_list()?,
        };
        let mut synced = Vec::with_capacity(definitions.len());
        for definition in definitions {
            let key = definition.key.clone();
            let exists = Form::query()
                .filter(Form::for_key(&key) & Form::kept())
                .exists()
                .await?;
            if exists {
                self.update.execute(definition).await?;
            } else {
                self.create.execute(definition).await?;
            }
            synced.push(key);
        }
        Ok(synced)
    }
}
