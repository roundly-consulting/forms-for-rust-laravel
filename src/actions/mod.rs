//! The use cases, one struct each. The manager runs them; hosts may too.

mod create_form;
mod create_form_submission;
mod create_submission;
mod delete_field;
mod delete_form;
mod delete_group;
mod delete_submission;
mod draft_submission;
mod finalize_submission;
mod find_form;
mod find_submission;
mod query_submissions;
mod restore_field;
mod restore_form;
mod restore_group;
mod restore_submission;
mod review_submission;
mod store_submission;
mod sync_forms;
mod update_form;
mod validate_field_types;
mod validate_submission;

use std::sync::{Arc, Mutex, PoisonError};

use laravel::context::Context;
use laravel::db::{self, Condition, Values, col};

use crate::models::Submission;
use laravel::time::Timestamp;

pub use create_form::CreateForm;
pub(crate) use create_form_submission::CreateFormSubmission;
pub use create_submission::CreateSubmission;
pub use delete_field::DeleteField;
pub use delete_form::DeleteForm;
pub use delete_group::DeleteGroup;
pub use delete_submission::DeleteSubmission;
pub use draft_submission::DraftSubmission;
pub use finalize_submission::FinalizeSubmission;
pub use find_form::FindForm;
pub use find_submission::FindSubmission;
pub use query_submissions::QuerySubmissions;
pub use restore_field::RestoreField;
pub use restore_form::RestoreForm;
pub use restore_group::RestoreGroup;
pub use restore_submission::RestoreSubmission;
pub use review_submission::ReviewSubmission;
pub use store_submission::StoreSubmission;
pub use sync_forms::SyncForms;
pub use update_form::UpdateForm;
pub(crate) use validate_field_types::ValidateFieldTypes;
pub use validate_submission::ValidateSubmission;

use crate::error::{FormsError, framework};

/// Runs `work` in a transaction (a savepoint inside the caller's) and returns its value.
///
/// Work held until the commit (a host listener on a package model, a queued media variant) that
/// fails after the commit doesn't undo the write: its error is reported and the committed value
/// returned, so the caller carries on (dispatches `FormSubmitted`, say) and a retry never stores
/// a second copy. PHP runs that work inside the transaction, so it never fails a stored write.
pub(crate) async fn transaction<T>(work: impl AsyncFnOnce() -> Result<T, FormsError>) -> Result<T, FormsError>
where
    T: Clone + Send + 'static,
{
    let slot: Arc<Mutex<Option<T>>> = Arc::default();
    let kept = Arc::clone(&slot);
    // Boxed once here: 0.3's transaction future is past clippy's `large_futures` limit.
    let result = Box::pin(db::transaction(async move |_tx| {
        let value = work().await.map_err(framework)?;
        *kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(value.clone());
        Ok(value)
    }))
    .await;
    match result {
        Ok(value) => Ok(value),
        Err(error) if error.is::<db::AfterCommitError>() => {
            let committed = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
            match committed {
                Some(value) => {
                    laravel::report(error);
                    Ok(value)
                }
                None => Err(FormsError::lift(error)),
            }
        }
        Err(error) => Err(FormsError::lift(error)),
    }
}

/// Deletes for good the submission rows `filter` selects (trashed ones too), one model at a
/// time, so each row's uploads go with it: the database cascade a form, group or field delete
/// would otherwise leave to fires no model event, and files and media rows would stay behind.
pub(crate) async fn purge_rows(filter: Condition) -> Result<(), FormsError> {
    loop {
        let rows = Submission::query()
            .filter(filter.clone())
            .order_by(Submission::id.asc())
            .limit(500)
            .get()
            .await?;
        if rows.is_empty() {
            return Ok(());
        }
        for row in rows {
            // Its `deleting` hook purges the row's uploads.
            row.delete().await?;
        }
    }
}

/// Now: the application's clock (a test's frozen one), the system's outside an application.
pub(crate) fn instant() -> Timestamp {
    if Context::current().is_some() {
        laravel::now().timestamp()
    } else {
        Timestamp::now()
    }
}

/// [`instant`], truncated to the whole second (the PHP twin's `timestamp` columns).
pub(crate) fn now() -> Timestamp {
    let now = instant();
    Timestamp::from_second(now.as_second()).unwrap_or(now)
}

/// Soft-deletes the row `id` of `table`, giving its key up (`deleted_token` = its id), as the
/// PHP `SoftDeletes` + `ReleasesKeyWhenTrashed` pair does. No model event: the caller
/// dispatches the package's.
pub(crate) async fn trash(table: &'static str, id: i64) -> Result<(), FormsError> {
    let now = now();
    db::table(table)
        .filter(col("id").eq(id))
        .update(
            Values::new()
                .set("deleted_at", now)
                .set("updated_at", now)
                .set("deleted_token", id),
        )
        .await?;
    Ok(())
}

/// Restores the row `id` of `table`, taking its key back (`deleted_token` = 0).
pub(crate) async fn untrash(table: &'static str, id: i64) -> Result<(), FormsError> {
    db::table(table)
        .filter(col("id").eq(id))
        .update(
            Values::new()
                .set("deleted_at", None::<Timestamp>)
                .set("updated_at", now())
                .set("deleted_token", 0_i64),
        )
        .await?;
    Ok(())
}
