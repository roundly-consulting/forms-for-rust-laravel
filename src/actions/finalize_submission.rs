use std::collections::HashMap;

use laravel::model::update;
use laravel::str::Uuid;
use media_library_for_rust_laravel::HasMedia;
use serde_json::json;

use super::create_submission::parse_uuid;
use super::{ValidateSubmission, now, transaction};
use crate::data::SubmissionResult;
use crate::enums::SubmissionStatus;
use crate::error::FormsError;
use crate::events::FormSubmitted;
use crate::input::SubmissionInput;
use crate::layout::Layout;
use crate::models::{Field, Form, FormSubmission, Group, Submission};

/// Finalizes a draft (the PHP `FinalizeSubmissionAction`): its stored values (and uploads) are
/// validated as a submission would be; then its rows and its whole submission turn final, a
/// field hidden by the final values loses its value and upload; then [`FormSubmitted`].
#[derive(Debug, Clone, Copy, Default)]
pub struct FinalizeSubmission {
    validate: ValidateSubmission,
}

impl FinalizeSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            validate: ValidateSubmission::new(),
        }
    }

    /// The submission's uuid and row count.
    ///
    /// # Errors
    ///
    /// [`FormsError::DraftNotFound`] for a uuid without draft rows (or finalized meanwhile),
    /// [`FormsError::SubmissionClosed`] for a form that doesn't take submissions (unless
    /// bypassed), [`FormsError::Invalid`] when the draft doesn't validate, or a database error.
    pub async fn execute(&self, uuid: &str, bypass_closed: bool) -> Result<SubmissionResult, FormsError> {
        let not_found = || FormsError::DraftNotFound { uuid: uuid.to_owned() };
        let id = parse_uuid(uuid).ok_or_else(not_found)?;
        let drafts = Submission::query()
            .filter(Submission::uuid.eq(id) & Submission::kept() & Submission::drafts())
            .order_by(Submission::id.asc())
            .get()
            .await?;
        let Some(first) = drafts.first() else {
            return Err(not_found());
        };
        let form = Form::query()
            .filter(Form::id.eq(first.form_id))
            .first()
            .await?
            .ok_or_else(not_found)?;
        if !bypass_closed {
            form.ensure_accepting_submissions()?;
        }
        let layout = Layout::load(&form).await?;
        let (fields, groups) = structure_of(&drafts).await?;
        let input = input_from_drafts(&form, &drafts, &fields, &groups).await?;
        self.validate.run(&layout, &input).await?;
        let all = input.all_json();
        transaction(async || {
            promote(id, &drafts, uuid).await?;
            for draft in &drafts {
                let Some(field) = fields.get(&draft.field_id) else {
                    continue;
                };
                if field.trashed() || layout.is_visible(field, &all) {
                    continue;
                }
                let mut row = draft.clone();
                update!(row {
                    value: json!({ "value": null })
                })
                .await?;
                row.clear_media_bucket(&Submission::attachment_bucket()).await?;
            }
            Ok(())
        })
        .await?;
        FormSubmitted {
            form: form.clone(),
            uuid: uuid.to_owned(),
            field_count: drafts.len(),
        }
        .dispatch()
        .await?;
        Ok(SubmissionResult {
            uuid: uuid.to_owned(),
            field_count: drafts.len(),
            submitted_at: now(),
        })
    }
}

/// The fields and groups the drafts answer, deleted ones too.
async fn structure_of(drafts: &[Submission]) -> Result<(HashMap<i64, Field>, HashMap<i64, Group>), FormsError> {
    let field_ids: Vec<i64> = drafts.iter().map(|draft| draft.field_id).collect();
    let group_ids: Vec<i64> = drafts.iter().map(|draft| draft.group_id).collect();
    let fields = Field::query().filter(Field::id.is_in(field_ids)).get().await?;
    let groups = Group::query().filter(Group::id.is_in(group_ids)).get().await?;
    Ok((
        fields.into_iter().map(|field| (field.id, field)).collect(),
        groups.into_iter().map(|group| (group.id, group)).collect(),
    ))
}

/// The input the drafts hold: each stored value at its path, each stored upload restored.
async fn input_from_drafts(
    form: &Form,
    drafts: &[Submission],
    fields: &HashMap<i64, Field>,
    groups: &HashMap<i64, Group>,
) -> Result<SubmissionInput, FormsError> {
    let mut input = SubmissionInput::new();
    for draft in drafts {
        let (Some(field), Some(group)) = (fields.get(&draft.field_id), groups.get(&draft.group_id)) else {
            continue;
        };
        let path = field.path_in(&form.key, &group.key);
        let resolver = field.resolver().await?;
        if !resolver.attaches_uploads() {
            let value = draft.raw_value();
            input.insert_value(&path, value);
            continue;
        }
        if let Some(upload) = resolver.restore_upload(draft).await? {
            input = input.with_upload(path, upload);
        }
    }
    Ok(input)
}

/// Turns the draft rows and their whole submission final: every row, or none when another
/// finalize got there first.
async fn promote(id: Uuid, drafts: &[Submission], uuid: &str) -> Result<(), FormsError> {
    let keys: Vec<i64> = drafts.iter().map(|draft| draft.id).collect();
    let promoted = update!(Submission::query().filter(
        Submission::uuid.eq(id) & Submission::kept() & Submission::drafts() & Submission::id.is_in(keys)
    ) {
        status: Some(SubmissionStatus::Final),
    })
    .await?;
    if usize::try_from(promoted).ok() != Some(drafts.len()) {
        return Err(FormsError::DraftNotFound { uuid: uuid.to_owned() });
    }
    update!(FormSubmission::query().filter(
        FormSubmission::uuid.eq(id) & FormSubmission::kept() & FormSubmission::status.eq(SubmissionStatus::Draft)
    ) {
        status: SubmissionStatus::Final,
    })
    .await?;
    Ok(())
}
