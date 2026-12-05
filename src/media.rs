//! Submission rows own their uploads (the PHP `HasSubmissionMedia`): one attachment bucket,
//! configured by `FORMS_MEDIA_*`, served by signed URLs while private.

use std::time::Duration;

use laravel::config::Config;
use laravel::time::Moment;
use media_library_for_rust_laravel::data::Visibility;
use media_library_for_rust_laravel::{HasMedia, Media, MediaBucket, MediaBuckets, TemporaryUrlOptions, media_library};

use crate::config::{FormsConfig, MediaVisibility};
use crate::error::FormsError;
use crate::models::Submission;

impl HasMedia for Submission {
    fn register_media_buckets_with(buckets: &mut MediaBuckets, config: &Config) {
        let settings = config.get::<FormsConfig>().cloned().unwrap_or_default();
        // The settings were checked when the application booted; a bad value reads its default.
        let visibility = settings.visibility().unwrap_or(MediaVisibility::Private);
        let mut bucket = MediaBucket::new(settings.bucket()).with_visibility(match visibility {
            MediaVisibility::Public => Visibility::Public,
            MediaVisibility::Private => Visibility::Private,
        });
        let accepted = settings.accepted_mime_types().unwrap_or_default();
        if !accepted.is_empty() {
            bucket = bucket.accepts_mime_types(accepted);
        }
        if let Some(max_file_size) = settings.max_file_size().ok().flatten() {
            bucket = bucket.max_file_size(max_file_size);
        }
        if let Some(disk) = settings.disk() {
            bucket = bucket.use_disk(disk);
        } else if visibility == MediaVisibility::Private {
            // A private upload must not land on the media library's default disk, the web-served
            // `public` one, where it is reachable without a signed URL. Its variants follow it.
            let disk = settings.private_disk();
            bucket = bucket.use_disk(disk.clone()).storing_variants_on_disk(disk);
        }
        bucket = bucket.responsive_widths(settings.responsive_widths().ok().flatten());
        buckets.add(bucket);
    }
}

/// The expiry of a signed attachment URL: the configured lifetime, else the media library's.
fn temporary_url_expiry() -> Option<Moment> {
    FormsConfig::current()
        .configured_temporary_url_lifetime()
        .ok()
        .flatten()
        .and_then(|minutes| u64::try_from(minutes).ok())
        .map(|minutes| Moment::from(Duration::from_secs(minutes.saturating_mul(60))))
}

impl Submission {
    /// The attachment bucket's name (`FORMS_MEDIA_BUCKET`).
    #[must_use]
    pub fn attachment_bucket() -> String {
        FormsConfig::current().bucket()
    }

    /// Its uploads, in order.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn attachments(&self) -> Result<Vec<Media>, FormsError> {
        Ok(self.get_media(&Self::attachment_bucket()).await?)
    }

    /// Whether it has an upload.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn has_attachments(&self) -> Result<bool, FormsError> {
        Ok(!self.attachments().await?.is_empty())
    }

    /// The URL of its first upload (signed while private); `None` without one.
    ///
    /// # Errors
    ///
    /// A database or media error.
    pub async fn attachment_url(&self, variant: &str) -> Result<Option<String>, FormsError> {
        match self.first_media(&Self::attachment_bucket()).await? {
            Some(media) => Ok(Some(self.resolve_attachment_url(&media, variant).await?)),
            None => Ok(None),
        }
    }

    /// The URLs of its uploads (signed while private).
    ///
    /// # Errors
    ///
    /// A database or media error.
    pub async fn attachment_urls(&self, variant: &str) -> Result<Vec<String>, FormsError> {
        let mut urls = Vec::new();
        for media in self.attachments().await? {
            urls.push(self.resolve_attachment_url(&media, variant).await?);
        }
        Ok(urls)
    }

    /// An upload's URL: a temporary signed one while private, never its plain URL.
    ///
    /// # Errors
    ///
    /// A media error.
    pub async fn resolve_attachment_url(&self, media: &Media, variant: &str) -> Result<String, FormsError> {
        let library = media_library().await?;
        if media.is_private() {
            return Ok(library
                .temporary_url(media, variant, temporary_url_expiry(), TemporaryUrlOptions::default())
                .await?);
        }
        Ok(library.url(media, variant).await?)
    }

    /// A temporary URL of its first upload; `None` without one.
    ///
    /// # Errors
    ///
    /// A database or media error.
    pub async fn attachment_temporary_url(&self, variant: &str) -> Result<Option<String>, FormsError> {
        let Some(media) = self.first_media(&Self::attachment_bucket()).await? else {
            return Ok(None);
        };
        Ok(Some(
            media_library()
                .await?
                .temporary_url(&media, variant, temporary_url_expiry(), TemporaryUrlOptions::default())
                .await?,
        ))
    }
}
