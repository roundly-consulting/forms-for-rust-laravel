use serde_json::json;

use super::{CreateFormSubmission, CreateSubmission, now, transaction};
use crate::data::{SubmissionData, SubmissionResult, Submit};
use crate::enums::SubmissionStatus;
use crate::error::FormsError;
use crate::events::FormSubmitted;
use crate::layout::Layout;
use crate::models::Form;

/// Stores a final submission (the PHP `StoreSubmissionAction`): one row per live field, a hidden
/// field's as `{"value": null}`, each visible upload attached to its row; then
/// [`FormSubmitted`]. It doesn't validate: run [`ValidateSubmission`](super::ValidateSubmission)
/// first.
#[derive(Debug, Clone, Copy, Default)]
pub struct StoreSubmission {
    aggregate: CreateFormSubmission,
    row: CreateSubmission,
}

impl StoreSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            aggregate: CreateFormSubmission,
            row: CreateSubmission::new(),
        }
    }

    /// The new submission's uuid and row count.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionClosed`] for a form that doesn't take submissions (unless
    /// bypassed), [`FormsError::UnresolvableField`], a resolver's or the media library's refusal,
    /// [`FormsError::UnsupportedKey`] for a sender without an integer key, or a database error.
    pub async fn execute(&self, form: &Form, submit: Submit) -> Result<SubmissionResult, FormsError> {
        if !submit.bypass_closed {
            form.ensure_accepting_submissions()?;
        }
        let uuid = laravel::str::uuid7();
        let layout = Layout::load(form).await?;
        let all = submit.input.all_json();
        let sender = submit.sender.as_ref();
        let field_count = transaction(async || {
            let aggregate = self
                .aggregate
                .execute(form, uuid, sender, SubmissionStatus::Final)
                .await?;
            for field in &layout.fields {
                let visible = layout.is_visible(field, &all);
                let resolver = field.resolver().await?;
                let path = layout.path(field);
                let value = if visible {
                    resolver.to_storable(field, &path, &submit.input, sender).await?
                } else {
                    json!({ "value": null })
                };
                let row = self
                    .row
                    .execute(
                        SubmissionData::for_field(field, uuid.to_string(), value, submit.sender.clone())
                            .status(SubmissionStatus::Final)
                            .in_submission(aggregate.id),
                    )
                    .await?;
                if visible && resolver.attaches_uploads() {
                    resolver.attach(&row, &path, &submit.input, sender).await?;
                }
            }
            Ok(layout.fields.len())
        })
        .await?;
        FormSubmitted {
            form: form.clone(),
            uuid: uuid.to_string(),
            field_count,
        }
        .dispatch()
        .await?;
        Ok(SubmissionResult {
            uuid: uuid.to_string(),
            field_count,
            submitted_at: now(),
        })
    }
}
