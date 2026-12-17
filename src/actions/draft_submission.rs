use laravel::str::Uuid;
use media_library_for_rust_laravel::HasMedia;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use super::create_submission::parse_uuid;
use super::{CreateFormSubmission, CreateSubmission, now, transaction};
use crate::data::{Draft, SubmissionData, SubmissionResult};
use crate::enums::SubmissionStatus;
use crate::error::FormsError;
use crate::keys::HostKey;
use crate::layout::Layout;
use crate::models::{Form, FormSubmission, Submission, sender_key};

/// Stores a draft, or replaces one (the PHP `DraftSubmissionAction`): one row per live field,
/// visible or not, each upload attached to its row. A resumed draft must be the same form's
/// and the same sender's, and still a draft; its rows (and their uploads) are replaced. No event:
/// a draft isn't submitted until it is finalized.
#[derive(Debug, Clone, Copy, Default)]
pub struct DraftSubmission {
    aggregate: CreateFormSubmission,
    row: CreateSubmission,
}

impl DraftSubmission {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            aggregate: CreateFormSubmission,
            row: CreateSubmission::new(),
        }
    }

    /// The draft's uuid and row count.
    ///
    /// # Errors
    ///
    /// [`FormsError::SubmissionClosed`] for a form that doesn't take submissions (unless
    /// bypassed), [`FormsError::DraftNotFound`] for a uuid that isn't this sender's draft of
    /// this form, [`FormsError::UnresolvableField`], a resolver's or the media library's refusal,
    /// [`FormsError::UnsupportedKey`], or a database error.
    pub async fn execute(&self, form: &Form, draft: Draft) -> Result<SubmissionResult, FormsError> {
        if !draft.bypass_closed {
            form.ensure_accepting_submissions()?;
        }
        let resuming = draft.uuid.clone();
        let uuid = match &resuming {
            Some(uuid) => parse_uuid(uuid).ok_or_else(|| FormsError::DraftNotFound { uuid: uuid.clone() })?,
            None => laravel::str::uuid7(),
        };
        let shown = resuming.clone().unwrap_or_else(|| uuid.to_string());
        let layout = Layout::load(form).await?;
        let sender = draft.sender.as_ref();
        let field_count = transaction(async || {
            if let Some(given) = &resuming {
                guard_resumable(form, uuid, given, sender).await?;
                clear_existing_draft(uuid).await?;
            }
            let aggregate = self
                .aggregate
                .execute(form, uuid, sender, SubmissionStatus::Draft)
                .await?;
            for field in &layout.fields {
                let resolver = field.resolver().await?;
                let path = layout.path(field);
                let value = resolver.to_storable(field, &path, &draft.input, sender).await?;
                let row = self
                    .row
                    .execute(
                        SubmissionData::for_field(field, shown.clone(), value, draft.sender.clone())
                            .status(SubmissionStatus::Draft)
                            .in_submission(aggregate.id),
                    )
                    .await?;
                if resolver.attaches_uploads() {
                    resolver.attach(&row, &path, &draft.input, sender).await?;
                }
            }
            Ok(layout.fields.len())
        })
        .await?;
        Ok(SubmissionResult {
            uuid: shown,
            field_count,
            submitted_at: now(),
        })
    }
}

/// Refuses a uuid whose whole submission or rows belong to another form or sender, or are no
/// longer drafts.
async fn guard_resumable(form: &Form, uuid: Uuid, given: &str, sender: Option<&ModelRef>) -> Result<(), FormsError> {
    let not_found = || FormsError::DraftNotFound { uuid: given.to_owned() };
    // Locked, so a second resume of the same draft waits for this one to commit instead of
    // clearing and inserting alongside it (two rows per field).
    // Trashed ones too: a trashed submission still holds its uuid (the column is unique), so
    // resuming it is refused rather than left to fail on the insert.
    let aggregate = FormSubmission::query()
        .filter(FormSubmission::uuid.eq(uuid))
        .lock_for_update()
        .first()
        .await?;
    if let Some(aggregate) = aggregate
        && (aggregate.deleted_at.is_some()
            || !aggregate.is_draft()
            || aggregate.form_id != form.id
            || !sent_by(aggregate.sender_type.as_deref(), aggregate.sender_id, sender))
    {
        return Err(not_found());
    }
    let rows = Submission::query()
        .filter(Submission::uuid.eq(uuid) & Submission::kept())
        .get()
        .await?;
    let foreign = rows.iter().any(|row| {
        row.form_id != form.id
            || row.status != Some(SubmissionStatus::Draft)
            || !sent_by(row.sender_type.as_deref(), row.sender_id, sender)
    });
    if foreign {
        return Err(not_found());
    }
    Ok(())
}

/// Whether the stored sender columns name `sender` (both empty for an anonymous draft).
fn sent_by(kind: Option<&str>, id: Option<HostKey>, sender: Option<&ModelRef>) -> bool {
    let key = sender.and_then(sender_key);
    kind == sender.map(|sender| sender.kind.as_str())
        && match id {
            None => key.is_none(),
            Some(id) => key == Some(id),
        }
}

/// Deletes the draft's rows for good, with their uploads.
async fn clear_existing_draft(uuid: Uuid) -> Result<(), FormsError> {
    let rows = Submission::query()
        .filter(Submission::uuid.eq(uuid) & Submission::kept() & Submission::drafts())
        .get()
        .await?;
    for row in rows {
        row.clear_media_bucket(&Submission::attachment_bucket()).await?;
        row.delete().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
    #[test]
    fn matches_senders() {
        let ada = ModelRef::new("user", 5);
        assert!(sent_by(Some("user"), Some(5), Some(&ada)));
        assert!(sent_by(Some("user"), Some(5), Some(&ModelRef::new("user", "5"))));
        assert!(!sent_by(Some("user"), Some(5), Some(&ModelRef::new("user", "05"))));
        assert!(!sent_by(Some("user"), Some(6), Some(&ada)));
        assert!(!sent_by(None, None, Some(&ada)));
        assert!(sent_by(None, None, None));
        assert!(!sent_by(Some("user"), Some(5), None));
    }

    #[cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]
    #[test]
    fn matches_string_keyed_senders() {
        #[cfg(feature = "uuid-keys")]
        let (id, other) = (laravel::str::uuid7(), laravel::str::uuid7());
        #[cfg(feature = "ulid-keys")]
        let (id, other) = (laravel::str::ulid(), laravel::str::ulid());
        let ada = ModelRef::new("user", id);
        assert!(sent_by(Some("user"), Some(id), Some(&ada)));
        // Another case of a UUID, a mixed-case ULID, or an integer, is another sender; a ULID in
        // upper case is the same one.
        let recased = if cfg!(feature = "uuid-keys") {
            id.to_string().to_uppercase()
        } else {
            assert!(sent_by(
                Some("user"),
                Some(id),
                Some(&ModelRef::new("user", id.to_string().to_uppercase()))
            ));
            let text = id.to_string();
            format!("{}{}", text[..13].to_uppercase(), &text[13..])
        };
        assert!(!sent_by(Some("user"), Some(id), Some(&ModelRef::new("user", recased))));
        assert!(!sent_by(Some("user"), Some(id), Some(&ModelRef::new("user", 5))));
        assert!(!sent_by(Some("user"), Some(other), Some(&ada)));
        assert!(!sent_by(Some("user"), Some(id), None));
    }
}
