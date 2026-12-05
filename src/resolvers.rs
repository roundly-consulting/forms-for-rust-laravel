//! Field resolvers (the PHP `Resolver` / `AttachesToSubmission` classes and the `forms.fields`
//! map) and autofills (the PHP `Autofill` classes), registered by name on the provider.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use laravel::container::Inject;
use media_library_for_rust_laravel::HasMedia;
use media_library_for_rust_laravel::data::AddMedia;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::error::FormsError;
use crate::input::{SubmissionInput, Upload};
use crate::models::{Field, Submission};

/// Turns a field's input into its stored value and back (the PHP `Resolver`). A resolver that
/// stores uploads also answers [`attaches_uploads`](Self::attaches_uploads) (the PHP
/// `AttachesToSubmission`).
#[async_trait]
pub trait FieldResolver: Send + Sync {
    /// The value to store for `field`, whose input sits at `path`: `{"value": …}`.
    ///
    /// # Errors
    ///
    /// The resolver's own failure.
    async fn to_storable(
        &self,
        field: &Field,
        path: &str,
        input: &SubmissionInput,
        sender: Option<&ModelRef>,
    ) -> Result<Value, FormsError>;

    /// The field's stored value (`sender`'s when given); `null` without one.
    ///
    /// # Errors
    ///
    /// A database error.
    // PHP's `fromStorage`: the field resolver contract's own verb.
    #[allow(clippy::wrong_self_convention)]
    async fn from_storage(&self, field: &Field, sender: Option<&ModelRef>) -> Result<Value, FormsError> {
        let row = rows_of(field, sender).order_by(Submission::id.asc()).first().await?;
        Ok(row.map_or(Value::Null, |row| row.raw_value()))
    }

    /// Whether it stores uploads on the submission row.
    fn attaches_uploads(&self) -> bool {
        false
    }

    /// Stores the upload at `path` on the row (and records it in the row's value).
    ///
    /// # Errors
    ///
    /// The media library refused the upload.
    async fn attach(
        &self,
        submission: &Submission,
        path: &str,
        input: &SubmissionInput,
        sender: Option<&ModelRef>,
    ) -> Result<(), FormsError> {
        let _ = (submission, path, input, sender);
        Ok(())
    }

    /// The stored upload of a draft row, to validate again when it is finalized.
    ///
    /// # Errors
    ///
    /// The stored file can't be read.
    async fn restore_upload(&self, submission: &Submission) -> Result<Option<Upload>, FormsError> {
        let _ = submission;
        Ok(None)
    }
}

/// Fills a field's value for display (the PHP `Autofill`): registered by name on the provider,
/// the name stored in the field's `autofill` column.
#[async_trait]
pub trait Autofill: Send + Sync {
    /// The value.
    async fn fill(&self, field: &Field) -> Value;
}

fn rows_of(field: &Field, sender: Option<&ModelRef>) -> laravel::db::Builder<Submission> {
    let mut query = Submission::query().filter(Submission::field_id.eq(field.id) & Submission::kept());
    if let Some(sender) = sender {
        query = query.filter(Submission::sent_by(sender));
    }
    query
}

/// Stores the input at the field's path as it is (the PHP `DefaultResolver`).
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultResolver;

#[async_trait]
impl FieldResolver for DefaultResolver {
    async fn to_storable(
        &self,
        _field: &Field,
        path: &str,
        input: &SubmissionInput,
        _sender: Option<&ModelRef>,
    ) -> Result<Value, FormsError> {
        Ok(json!({ "value": input.input(path).cloned().unwrap_or(Value::Null) }))
    }
}

/// Stores the upload at the field's path in the row's attachment bucket, keeping the media's
/// uuid as the value (the PHP `MediaFileResolver`).
#[derive(Debug, Clone, Copy, Default)]
pub struct MediaFileResolver;

impl MediaFileResolver {
    /// The field's latest row (`sender`'s when given).
    async fn latest(field: &Field, sender: Option<&ModelRef>) -> Result<Option<Submission>, FormsError> {
        Ok(rows_of(field, sender).order_by(Submission::id.desc()).first().await?)
    }

    /// The URL of the field's latest upload: signed for a private one; `None` without one.
    ///
    /// # Errors
    ///
    /// A database or media error.
    pub async fn url(field: &Field, sender: Option<&ModelRef>, variant: &str) -> Result<Option<String>, FormsError> {
        match Self::latest(field, sender).await? {
            Some(row) => row.attachment_url(variant).await,
            None => Ok(None),
        }
    }

    /// A temporary URL of the field's latest upload; `None` without one.
    ///
    /// # Errors
    ///
    /// A database or media error.
    pub async fn temporary_url(
        field: &Field,
        sender: Option<&ModelRef>,
        variant: &str,
    ) -> Result<Option<String>, FormsError> {
        match Self::latest(field, sender).await? {
            Some(row) => row.attachment_temporary_url(variant).await,
            None => Ok(None),
        }
    }
}

#[async_trait]
impl FieldResolver for MediaFileResolver {
    async fn to_storable(
        &self,
        _field: &Field,
        _path: &str,
        _input: &SubmissionInput,
        _sender: Option<&ModelRef>,
    ) -> Result<Value, FormsError> {
        Ok(json!({ "value": null }))
    }

    async fn from_storage(&self, field: &Field, sender: Option<&ModelRef>) -> Result<Value, FormsError> {
        Ok(Self::latest(field, sender)
            .await?
            .map_or(Value::Null, |row| row.raw_value()))
    }

    fn attaches_uploads(&self) -> bool {
        true
    }

    async fn attach(
        &self,
        submission: &Submission,
        path: &str,
        input: &SubmissionInput,
        _sender: Option<&ModelRef>,
    ) -> Result<(), FormsError> {
        let Some(upload) = input.file(path) else {
            return Ok(());
        };
        let media = submission
            .add_media(
                AddMedia::from_bytes(upload.bytes().to_vec(), upload.name()).to_bucket(Submission::attachment_bucket()),
            )
            .await?;
        laravel::db::table("submissions")
            .filter(laravel::db::col("id").eq(submission.id))
            .update(laravel::db::Values::new().set("value", json!({ "value": media.uuid.to_string() })))
            .await?;
        Ok(())
    }

    async fn restore_upload(&self, submission: &Submission) -> Result<Option<Upload>, FormsError> {
        let Some(media) = submission.first_media(&Submission::attachment_bucket()).await? else {
            return Ok(None);
        };
        let bytes = laravel::storage::disk(&media.disk)?.get(&media.original_path()).await?;
        Ok(Some(Upload::from_bytes(bytes, media.file_name.clone())))
    }
}

/// The registered resolvers (by field type, `default` for the rest) and autofills (by name).
#[derive(Clone)]
pub struct FieldRegistry {
    resolvers: HashMap<String, Arc<dyn FieldResolver>>,
    autofills: HashMap<String, Arc<dyn Autofill>>,
}

impl fmt::Debug for FieldRegistry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut resolvers: Vec<&String> = self.resolvers.keys().collect();
        resolvers.sort();
        let mut autofills: Vec<&String> = self.autofills.keys().collect();
        autofills.sort();
        formatter
            .debug_struct("FieldRegistry")
            .field("resolvers", &resolvers)
            .field("autofills", &autofills)
            .finish()
    }
}

impl Default for FieldRegistry {
    /// The PHP twin's `forms.fields`: `default` stores the input, `file` and `image` store
    /// uploads.
    fn default() -> Self {
        let mut resolvers: HashMap<String, Arc<dyn FieldResolver>> = HashMap::new();
        resolvers.insert("default".to_owned(), Arc::new(DefaultResolver));
        resolvers.insert("file".to_owned(), Arc::new(MediaFileResolver));
        resolvers.insert("image".to_owned(), Arc::new(MediaFileResolver));
        Self {
            resolvers,
            autofills: HashMap::new(),
        }
    }
}

impl FieldRegistry {
    /// Registers `resolver` for `field_type` (`default` for every unmapped type).
    pub fn set_resolver(&mut self, field_type: impl Into<String>, resolver: Arc<dyn FieldResolver>) {
        self.resolvers.insert(field_type.into(), resolver);
    }

    /// Removes the resolver of `field_type`.
    pub fn forget_resolver(&mut self, field_type: &str) {
        self.resolvers.remove(field_type);
    }

    /// Registers `autofill` under `name`.
    pub fn set_autofill(&mut self, name: impl Into<String>, autofill: Arc<dyn Autofill>) {
        self.autofills.insert(name.into(), autofill);
    }

    /// The resolver of `field_type`, or the `default` one.
    ///
    /// # Errors
    ///
    /// [`FormsError::UnresolvableField`] when neither is registered.
    pub fn resolver(&self, field_type: &str) -> Result<Arc<dyn FieldResolver>, FormsError> {
        self.resolvers
            .get(field_type)
            .or_else(|| self.resolvers.get("default"))
            .cloned()
            .ok_or_else(|| FormsError::UnresolvableField {
                field_type: field_type.to_owned(),
            })
    }

    /// The autofill registered as `name`.
    #[must_use]
    pub fn autofill(&self, name: &str) -> Option<Arc<dyn Autofill>> {
        self.autofills.get(name).cloned()
    }

    /// How many resolvers are registered.
    #[must_use]
    pub fn resolver_count(&self) -> usize {
        self.resolvers.len()
    }
}

/// The registry in the container; the defaults before the provider registered it, or outside a
/// running application.
pub(crate) async fn registry() -> Inject<FieldRegistry> {
    match package_toolkit_for_rust_laravel::app::resolve::<FieldRegistry>().await {
        Ok(registry) => registry,
        Err(_) => Inject::from(Arc::new(FieldRegistry::default())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn outside_an_application_the_registry_is_the_default() {
        let registry = registry().await;
        assert_eq!(registry.resolver_count(), FieldRegistry::default().resolver_count());
    }
}
