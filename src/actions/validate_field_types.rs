use attributes_for_rust_laravel::AttributeType;
use laravel::validation::InvalidInput;
use package_toolkit_for_rust_laravel::translation;

use crate::error::FormsError;
use crate::input::SubmissionInput;
use crate::layout::Layout;
use crate::validation;

/// Checks each visible, non-null value against its field's attributes type (the PHP
/// `ValidateFieldTypesAction`): `forms::messages.invalid_field_value` for each that fails.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ValidateFieldTypes;

impl ValidateFieldTypes {
    pub(crate) async fn execute(&self, layout: &Layout, input: &SubmissionInput) -> Result<(), FormsError> {
        let all = input.all_json();
        let mut errors = InvalidInput::new();
        for field in &layout.fields {
            let kind = field.attribute_type();
            if kind == AttributeType::String || !layout.is_visible(field, &all) {
                continue;
            }
            let path = layout.path(field);
            let upload = input.file(&path);
            let value = input.input(&path).filter(|value| !value.is_null());
            if upload.is_none() && value.is_none() {
                continue;
            }
            if validation::passes(rule(kind), value, upload).await? {
                continue;
            }
            let type_name = translation::trans(&format!("forms::messages.types.{}", kind.as_str()));
            errors.add(
                path,
                translation::trans_with(
                    "forms::messages.invalid_field_value",
                    &[("attribute", field.name.as_str()), ("type", type_name.as_str())],
                ),
            );
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(FormsError::Invalid(errors))
        }
    }
}

/// The validation rule of an attributes type (the PHP `AttributeType::validationRule`).
const fn rule(kind: AttributeType) -> &'static str {
    match kind {
        AttributeType::String => "string",
        AttributeType::Integer => "integer",
        AttributeType::Float => "numeric",
        AttributeType::Boolean => "boolean",
        AttributeType::Array => "array",
        AttributeType::DateTime => "date",
    }
}
