use std::collections::HashMap;

use indexmap::IndexMap;
use serde_json::Value;

use super::ValidateFieldTypes;
use crate::error::FormsError;
use crate::input::SubmissionInput;
use crate::layout::Layout;
use crate::models::Form;
use crate::php;
use crate::validation::Validator;

/// Validates a submission against its form (the PHP `ValidateSubmissionAction`): each visible
/// field's rules, with its own messages and its name as the attribute, as Laravel's validator
/// runs them; then each value against its field's type.
#[derive(Debug, Clone, Copy, Default)]
pub struct ValidateSubmission {
    types: ValidateFieldTypes,
}

impl ValidateSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            types: ValidateFieldTypes,
        }
    }

    /// The validated input: the values (and uploads) of the fields with rules.
    ///
    /// # Errors
    ///
    /// [`FormsError::Invalid`] with the messages by input path,
    /// [`FormsError::UnsupportedRule`] or [`FormsError::InvalidRule`] for a stored rule it can't
    /// run, or a database error.
    pub async fn execute(&self, form: &Form, input: &SubmissionInput) -> Result<SubmissionInput, FormsError> {
        let layout = Layout::load(form).await?;
        self.run(&layout, input).await
    }

    pub(crate) async fn run(&self, layout: &Layout, input: &SubmissionInput) -> Result<SubmissionInput, FormsError> {
        let all = input.all_json();
        let mut rules = IndexMap::new();
        let mut messages = Vec::new();
        let mut attributes = HashMap::new();
        for field in &layout.fields {
            if field.validations.as_ref().is_none_or(Value::is_null) || !layout.is_visible(field, &all) {
                continue;
            }
            let path = layout.path(field);
            if let Some(own) = field.messages.as_ref().filter(|own| !php::blank(own)) {
                match own {
                    Value::Object(map) => {
                        for (rule, message) in map {
                            messages.push((format!("{path}.{rule}"), php::string(message)));
                        }
                    }
                    Value::Array(items) => {
                        for (index, message) in items.iter().enumerate() {
                            messages.push((format!("{path}.{index}"), php::string(message)));
                        }
                    }
                    _ => {}
                }
            }
            attributes.insert(path.clone(), field.name.clone());
            rules.insert(path, field.rules());
        }
        // A field whose resolver stores the value, not an upload, is validated on that value:
        // an upload sent at its path would otherwise be measured (`max`, `size`, `required`)
        // in its place while the plain value is stored (PHP's `all()` lets files win too).
        let mut checked = input.clone();
        for field in &layout.fields {
            let path = layout.path(field);
            if input.file(&path).is_some() && !field.resolver().await?.attaches_uploads() {
                checked.remove_upload(&path);
            }
        }
        let validated = Validator::new(&checked, rules, messages, attributes).validate().await?;
        self.types.execute(layout, input).await?;
        Ok(validated)
    }
}
