//! The package settings (`FORMS_*`), the PHP twin's `config/forms.php` and its strict
//! `FormsConfig` readers.

use attributes_for_rust_laravel::AttributeType;
use laravel::config::Section;
use laravel::context::Context;
use package_toolkit_for_rust_laravel::config::{ConfigError, ensure_one_of};
use serde_json::Value;

use crate::data::FormDefinitionData;
use crate::keys;

/// The PHP twin's `field_types` default: field type → the attributes type its values are checked
/// against and read back as.
const FIELD_TYPES: [&str; 12] = [
    "number=integer",
    "range=integer",
    "float=float",
    "decimal=float",
    "checkbox=boolean",
    "boolean=boolean",
    "toggle=boolean",
    "date=datetime",
    "datetime=datetime",
    "multiselect=array",
    "checkboxes=array",
    "tags=array",
];

/// The package's settings, read from the environment (the PHP twin's `config/forms.php`).
///
/// Settings the PHP twin keeps in the config file without an env variable read `FORMS_<KEY>`
/// here; hosts may also change them in code with `config.section_mut::<FormsConfig>()`. A blank
/// value is not set, so the default applies. Every value is checked when the application boots,
/// so a typo stops it (the PHP twin throws when it reads the value).
#[derive(Clone, Debug, Section)]
pub struct FormsConfig {
    /// Run the package migrations (`FORMS_RUN_MIGRATIONS`); off when the host copies them.
    #[env("FORMS_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// The key type of the sender columns (`FORMS_KEY_TYPE`): `bigint`, `uuid` or `ulid`. It
    /// must be the type this build stores ([`host_key_type`](crate::host_key_type)): `uuid` and
    /// `ulid` need the `uuid-keys` / `ulid-keys` feature.
    #[env("FORMS_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// Field type → attributes type (`FORMS_FIELD_TYPES`, a comma list of `type=kind`; kinds are
    /// `string`, `integer`, `float`, `boolean`, `array` and `datetime`). An unmapped type reads
    /// back as stored.
    #[env("FORMS_FIELD_TYPES", separator = ",", default = FIELD_TYPES.map(str::to_owned).to_vec())]
    pub field_types: Vec<String>,

    /// The media bucket uploads go to (`FORMS_MEDIA_BUCKET`).
    #[env("FORMS_MEDIA_BUCKET", default = "attachment")]
    pub media_bucket: String,

    /// `private` (signed URLs) or `public` (`FORMS_MEDIA_VISIBILITY`).
    #[env("FORMS_MEDIA_VISIBILITY", default = "private")]
    pub media_visibility: String,

    /// The disk every upload goes to (`FORMS_MEDIA_DISK`); not set: by visibility.
    #[env("FORMS_MEDIA_DISK", default = "")]
    pub media_disk: String,

    /// The disk private uploads (and their variants) go to when no disk is set
    /// (`FORMS_MEDIA_PRIVATE_DISK`). It must not be web-served.
    #[env("FORMS_MEDIA_PRIVATE_DISK", default = "local")]
    pub media_private_disk: String,

    /// The accepted mime types (`FORMS_MEDIA_ACCEPTED_MIME_TYPES`, a comma list; not set: the
    /// media library's default).
    #[env("FORMS_MEDIA_ACCEPTED_MIME_TYPES", separator = ",", default = Vec::new())]
    pub media_accepted_mime_types: Vec<String>,

    /// The largest upload in bytes (`FORMS_MEDIA_MAX_FILE_SIZE`, at least 1; not set: the media
    /// library's default).
    #[env("FORMS_MEDIA_MAX_FILE_SIZE", default = "")]
    pub media_max_file_size: String,

    /// The responsive image widths (`FORMS_MEDIA_RESPONSIVE_WIDTHS`, a comma list of positive
    /// integers; not set: the media library's ladder).
    #[env("FORMS_MEDIA_RESPONSIVE_WIDTHS", separator = ",", default = Vec::new())]
    pub media_responsive_widths: Vec<String>,

    /// The lifetime of a signed attachment URL in minutes (`FORMS_MEDIA_TEMPORARY_URL_LIFETIME`,
    /// at least 1; not set: the media library's default).
    #[env("FORMS_MEDIA_TEMPORARY_URL_LIFETIME", default = "")]
    pub media_temporary_url_lifetime: String,

    /// Route whole submissions through the approvals engine (`FORMS_APPROVALS_ENABLED`).
    #[env("FORMS_APPROVALS_ENABLED", default = false)]
    pub approvals_enabled: bool,

    /// Declared forms `forms:sync` writes (`FORMS_DEFINITIONS`, a JSON array of the PHP twin's
    /// definition arrays). Typed definitions go to `forms().sync(Some(definitions))` instead.
    #[env("FORMS_DEFINITIONS", default = "")]
    pub definitions: String,
}

/// Where uploads are stored and how they are served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaVisibility {
    /// Signed, temporary URLs; the private disk unless a disk is set.
    Private,
    /// Plain URLs.
    Public,
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

/// A whole number from `min`, or `None` when it isn't one.
fn whole(value: &str, min: i64) -> Option<i64> {
    let value = value.trim();
    if value.is_empty()
        || !value
            .bytes()
            .enumerate()
            .all(|(at, byte)| byte.is_ascii_digit() || (at == 0 && byte == b'-'))
    {
        return None;
    }
    value.parse::<i64>().ok().filter(|number| *number >= min)
}

fn optional_integer(key: &str, value: &str, min: i64) -> Result<Option<i64>, ConfigError> {
    if blank(value) {
        return Ok(None);
    }
    whole(value, min)
        .map(Some)
        .ok_or_else(|| ConfigError::invalid(key, value, format!("expected a whole number of at least {min}")))
}

impl FormsConfig {
    /// The settings of the running application; the defaults outside one (a unit test, a raw
    /// Tokio task), never a panic.
    #[must_use]
    pub fn current() -> Self {
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// Checks every setting, as the PHP twin's strict readers do one by one.
    ///
    /// # Errors
    ///
    /// The first problem: a key type other than the one this build stores, a field type mapped to an unknown kind,
    /// an unknown visibility, a junk size, width or lifetime, a blank mime type, or definitions
    /// that aren't a JSON array of objects.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let key_type = if blank(&self.key_type) {
            "bigint".to_owned()
        } else {
            self.key_type.trim().to_ascii_lowercase()
        };
        ensure_one_of("forms.key_type", &key_type, &["bigint", "uuid", "ulid"])?;
        if key_type != keys::host_key_type() {
            return Err(ConfigError::invalid(
                "forms.key_type",
                &self.key_type,
                format!(
                    "expected {}, the type this build stores (enable the `uuid-keys` or `ulid-keys` feature for another)",
                    keys::host_key_type()
                ),
            ));
        }
        self.field_type_map()?;
        self.visibility()?;
        self.accepted_mime_types()?;
        self.max_file_size()?;
        self.responsive_widths()?;
        self.configured_temporary_url_lifetime()?;
        self.definition_list()?;
        Ok(())
    }

    /// The field type → attributes type map, in order.
    ///
    /// # Errors
    ///
    /// An entry that isn't `type=kind`, or names an unknown kind.
    pub fn field_type_map(&self) -> Result<Vec<(String, AttributeType)>, ConfigError> {
        let mut map: Vec<(String, AttributeType)> = Vec::new();
        for entry in &self.field_types {
            if blank(entry) {
                continue;
            }
            let Some((field_type, kind)) = entry.split_once('=') else {
                return Err(ConfigError::invalid(
                    "forms.field_types",
                    entry,
                    "expected `type=kind` entries",
                ));
            };
            let (field_type, kind) = (field_type.trim(), kind.trim());
            let key = format!("forms.field_types.{field_type}");
            if kind.is_empty() {
                continue;
            }
            let Some(kind) = AttributeType::from_name(kind) else {
                return Err(ConfigError::not_one_of(
                    key,
                    kind,
                    &["string", "integer", "float", "boolean", "array", "datetime"],
                ));
            };
            map.retain(|(existing, _)| existing != field_type);
            map.push((field_type.to_owned(), kind));
        }
        Ok(map)
    }

    /// The attributes type of `field_type`; an unmapped (or unreadable) type is a string.
    #[must_use]
    pub fn field_type(&self, field_type: &str) -> AttributeType {
        self.field_type_map()
            .unwrap_or_default()
            .into_iter()
            .find(|(name, _)| name == field_type)
            .map_or(AttributeType::String, |(_, kind)| kind)
    }

    /// The uploads' bucket; blank reads `attachment`.
    #[must_use]
    pub fn bucket(&self) -> String {
        if blank(&self.media_bucket) {
            "attachment".to_owned()
        } else {
            self.media_bucket.clone()
        }
    }

    /// The uploads' visibility.
    ///
    /// # Errors
    ///
    /// A value other than `private` or `public`.
    pub fn visibility(&self) -> Result<MediaVisibility, ConfigError> {
        let value = if blank(&self.media_visibility) {
            "private"
        } else {
            self.media_visibility.as_str()
        };
        ensure_one_of("forms.media.visibility", value, &["private", "public"])?;
        Ok(if value == "public" {
            MediaVisibility::Public
        } else {
            MediaVisibility::Private
        })
    }

    /// The explicit uploads disk, or `None` to choose one by visibility.
    #[must_use]
    pub fn disk(&self) -> Option<String> {
        (!blank(&self.media_disk)).then(|| self.media_disk.clone())
    }

    /// The private uploads' disk; blank reads `local`.
    #[must_use]
    pub fn private_disk(&self) -> String {
        if blank(&self.media_private_disk) {
            "local".to_owned()
        } else {
            self.media_private_disk.clone()
        }
    }

    /// The accepted mime types; empty: the media library's default.
    ///
    /// # Errors
    ///
    /// Never for a comma list: blank entries are dropped.
    pub fn accepted_mime_types(&self) -> Result<Vec<String>, ConfigError> {
        Ok(self
            .media_accepted_mime_types
            .iter()
            .map(|mime| mime.trim().to_owned())
            .filter(|mime| !mime.is_empty())
            .collect())
    }

    /// The largest upload in bytes, or `None` for the media library's default.
    ///
    /// # Errors
    ///
    /// A value that isn't a whole number of at least 1.
    pub fn max_file_size(&self) -> Result<Option<u64>, ConfigError> {
        Ok(
            optional_integer("forms.media.max_file_size", &self.media_max_file_size, 1)?
                .and_then(|size| u64::try_from(size).ok()),
        )
    }

    /// The responsive widths (each once, in order), or `None` for the media library's ladder.
    ///
    /// # Errors
    ///
    /// A width that isn't a positive integer.
    pub fn responsive_widths(&self) -> Result<Option<Vec<u32>>, ConfigError> {
        let entries: Vec<&String> = self
            .media_responsive_widths
            .iter()
            .filter(|width| !blank(width))
            .collect();
        if entries.is_empty() {
            return Ok(None);
        }
        let mut widths: Vec<u32> = Vec::new();
        for entry in entries {
            let width = whole(entry, 1)
                .and_then(|width| u32::try_from(width).ok())
                .ok_or_else(|| {
                    ConfigError::invalid("forms.media.responsive_widths", entry, "expected positive integers")
                })?;
            if !widths.contains(&width) {
                widths.push(width);
            }
        }
        Ok(Some(widths))
    }

    /// The configured signed-URL lifetime in minutes, or `None` for the media library's default.
    ///
    /// # Errors
    ///
    /// A value that isn't a whole number of at least 1.
    pub fn configured_temporary_url_lifetime(&self) -> Result<Option<i64>, ConfigError> {
        optional_integer(
            "forms.media.temporary_url_lifetime",
            &self.media_temporary_url_lifetime,
            1,
        )
    }

    /// The declared definitions from `FORMS_DEFINITIONS`.
    ///
    /// # Errors
    ///
    /// Text that isn't a JSON array of definition objects (with a `key` and a `name`).
    pub fn definition_list(&self) -> Result<Vec<FormDefinitionData>, ConfigError> {
        if blank(&self.definitions) {
            return Ok(Vec::new());
        }
        let invalid = || {
            ConfigError::invalid(
                "forms.definitions",
                "(json)",
                "expected a JSON list of form definition objects",
            )
        };
        let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&self.definitions) else {
            return Err(invalid());
        };
        items
            .iter()
            .map(|item| FormDefinitionData::from_value(item).map_err(|_| invalid()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The defaults, with the key type this build stores.
    fn built() -> FormsConfig {
        FormsConfig {
            key_type: keys::host_key_type().to_owned(),
            ..FormsConfig::default()
        }
    }

    #[test]
    fn defaults_are_valid() {
        assert!(built().validate().is_ok());
        assert_eq!(FormsConfig::default().field_type("number"), AttributeType::Integer);
        assert_eq!(FormsConfig::default().field_type("time"), AttributeType::String);
    }

    #[test]
    fn a_key_type_other_than_the_build_stores_is_refused() {
        let other = if keys::host_key_type() == "bigint" {
            "uuid"
        } else {
            "bigint"
        };
        let config = FormsConfig {
            key_type: other.to_owned(),
            ..FormsConfig::default()
        };
        let error = config.validate().unwrap_err().to_string();
        assert!(
            error.contains("forms.key_type") && error.contains(keys::host_key_type()),
            "{error}"
        );
        // Blank is bigint, as in PHP.
        let blank = FormsConfig {
            key_type: " ".to_owned(),
            ..FormsConfig::default()
        };
        assert_eq!(blank.validate().is_ok(), keys::host_key_type() == "bigint");
    }

    #[test]
    fn junk_fails_naming_the_key() {
        let mut config = FormsConfig {
            key_type: "int".to_owned(),
            ..FormsConfig::default()
        };
        assert!(config.validate().unwrap_err().to_string().contains("forms.key_type"));
        config.key_type = keys::host_key_type().to_uppercase();
        config.field_types = vec!["number=money".to_owned()];
        assert!(
            config
                .validate()
                .unwrap_err()
                .to_string()
                .contains("forms.field_types.number")
        );
        config.field_types = vec!["number".to_owned()];
        assert!(config.validate().is_err());
        config.field_types = vec![" ".to_owned(), "x=".to_owned()];
        assert!(config.validate().is_ok());
        config.media_visibility = "secret".to_owned();
        assert!(config.validate().is_err());
        config.media_visibility = "public".to_owned();
        assert_eq!(config.visibility().ok(), Some(MediaVisibility::Public));
        config.media_max_file_size = "0".to_owned();
        assert!(config.validate().is_err());
        config.media_max_file_size = "10".to_owned();
        assert_eq!(config.max_file_size().ok().flatten(), Some(10));
        config.media_responsive_widths = vec!["320".to_owned(), "320".to_owned(), "640".to_owned()];
        assert_eq!(config.responsive_widths().ok().flatten(), Some(vec![320, 640]));
        config.media_responsive_widths = vec!["-1".to_owned()];
        assert!(config.validate().is_err());
        config.media_responsive_widths = Vec::new();
        config.media_temporary_url_lifetime = "x".to_owned();
        assert!(config.validate().is_err());
        config.media_temporary_url_lifetime = String::new();
        config.definitions = "{}".to_owned();
        assert!(config.validate().is_err());
        config.definitions = r#"[{"key": "a", "name": "A"}]"#.to_owned();
        assert_eq!(config.definition_list().map(|list| list.len()).ok(), Some(1));
        config.media_bucket = " ".to_owned();
        config.media_private_disk = String::new();
        assert_eq!(config.bucket(), "attachment");
        assert_eq!(config.private_disk(), "local");
        assert_eq!(config.disk(), None);
    }
}
