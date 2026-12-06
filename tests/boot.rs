//! Boot checks: the settings, the media library registration, the approvals provider, and
//! custom resolvers and field types.

mod common;

use std::sync::Arc;

// Hosts reach every type they need through the crate's re-exports.
use forms_for_rust_laravel::{
    AttributeType, AttributeValue, Field, FieldResolver, FormsConfig, FormsError, FormsServiceProvider, Helpers,
    MediaVisibility, ModelRef, SubmissionInput, SubmissionStatus, Submit, async_trait, forms,
};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

async fn boot_error(envs: &[(&str, &str)]) -> String {
    common::configure()
        .with_envs(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())))
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string())
}

#[laravel::test]
async fn the_test_application_boots() {
    common::configure()
        .create()
        .boot()
        .await
        .unwrap_or_else(|error| panic!("{error}"));
}

#[laravel::test]
async fn a_bad_setting_stops_the_boot_naming_it() {
    for (key, value, named) in [
        ("FORMS_KEY_TYPE", "int", "forms.key_type"),
        ("FORMS_FIELD_TYPES", "number", "forms.field_types"),
        ("FORMS_FIELD_TYPES", "number=money", "forms.field_types.number"),
        ("FORMS_MEDIA_VISIBILITY", "secret", "forms.media.visibility"),
        ("FORMS_MEDIA_MAX_FILE_SIZE", "big", "forms.media.max_file_size"),
        ("FORMS_MEDIA_MAX_FILE_SIZE", "0", "forms.media.max_file_size"),
        ("FORMS_MEDIA_RESPONSIVE_WIDTHS", "8,x", "forms.media.responsive_widths"),
        (
            "FORMS_MEDIA_TEMPORARY_URL_LIFETIME",
            "-1",
            "forms.media.temporary_url_lifetime",
        ),
        ("FORMS_DEFINITIONS", "not json", "forms.definitions"),
        ("FORMS_DEFINITIONS", "[1]", "forms.definitions"),
    ] {
        let error = boot_error(&[(key, value)]).await;
        assert!(error.contains(named), "{key}={value}: {error}");
    }
}

#[laravel::test]
async fn submissions_must_be_registered_with_the_media_library() {
    let error = testing_for_rust_laravel::app::configure(common::DIR, FormsServiceProvider::new())
        .with_envs(common::database())
        .with_env("FORMS_KEY_TYPE", forms_for_rust_laravel::host_key_type())
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    assert!(error.contains("MediaLibraryServiceProvider"), "{error}");
}

#[laravel::test]
async fn reviews_need_the_approvals_provider() {
    let error = testing_for_rust_laravel::app::configure(common::DIR, FormsServiceProvider::new())
        .with_providers(|providers| {
            providers.add(
                media_library_for_rust_laravel::MediaLibraryServiceProvider::default()
                    .model::<forms_for_rust_laravel::Submission>(),
            );
        })
        .with_envs(common::database())
        .with_env("FORMS_KEY_TYPE", forms_for_rust_laravel::host_key_type())
        .with_env("FORMS_APPROVALS_ENABLED", "true")
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    assert!(error.contains("FORMS_APPROVALS_ENABLED"), "{error}");
}

#[tokio::test]
async fn outside_an_application_the_api_is_an_error_not_a_panic() {
    let error = forms().await.err().map_or_else(String::new, |error| error.to_string());
    assert!(error.contains("needs a running Laravel Rust application"), "{error}");
    assert_ne!(SubmissionStatus::Draft.label(), "");
}

#[test]
fn the_settings_read_outside_an_application() {
    let mut config = FormsConfig::current();
    // PHP's default; a `uuid-keys` / `ulid-keys` build needs `FORMS_KEY_TYPE` to say so.
    assert_eq!(config.key_type, "bigint");
    config.key_type = forms_for_rust_laravel::host_key_type().to_owned();
    assert!(config.validate().is_ok());
    assert_eq!(config.bucket(), "attachment");
    assert_eq!(config.visibility().ok(), Some(MediaVisibility::Private));
    assert_eq!(config.disk(), None);
    assert_eq!(config.private_disk(), "local");
    assert_eq!(config.field_type("number"), AttributeType::Integer);
    assert_eq!(config.field_type("signature"), AttributeType::String);
    assert_eq!(config.max_file_size().ok(), Some(None));
    assert_eq!(config.responsive_widths().ok(), Some(None));
    assert!(config.definition_list().is_ok_and(|list| list.is_empty()));
}

/// Stores every answer upper-cased.
struct Shouting;

#[async_trait]
impl FieldResolver for Shouting {
    async fn to_storable(
        &self,
        _field: &Field,
        path: &str,
        input: &SubmissionInput,
        _sender: Option<&ModelRef>,
    ) -> Result<Value, FormsError> {
        let text = input.input(path).and_then(Value::as_str).unwrap_or_default();
        Ok(json!({ "value": text.to_uppercase() }))
    }
}

fn create_custom() -> Application {
    common::configure_with(common::provider().resolver("signature", Arc::new(Shouting)))
        .with_envs([
            (
                "FORMS_FIELD_TYPES",
                "signature=string, number=integer, rating=float,,blank=",
            ),
            ("FORMS_MEDIA_DISK", "s3"),
            ("FORMS_MEDIA_PRIVATE_DISK", " "),
        ])
        .create()
}

#[laravel::test(app = create_custom)]
async fn hosts_add_resolvers_and_field_types(_app: Application) -> laravel::Result<()> {
    let config = FormsConfig::current();
    assert_eq!(config.field_type("rating"), AttributeType::Float);
    assert_eq!(config.field_type("blank"), AttributeType::String);
    assert_eq!(config.disk().as_deref(), Some("s3"));
    assert_eq!(config.private_disk(), "local");
    let api = forms().await?;
    api.define("sign", "Sign")
        .public(true)
        .group("g", "G", |group| {
            group.field("by", "By").r#type("signature");
            group.field("stars", "Stars").r#type("rating");
        })
        .create()
        .await?;
    let form = api.find("sign").await?;
    let input = SubmissionInput::for_form("sign", [("g.by", json!("ann")), ("g.stars", json!("4.5"))]);
    let result = api.submit(&form, Submit::new(input)).await?;
    let answers = api.submission(&result.uuid).get().await?;
    assert_eq!(answers.values["by"], AttributeValue::String("ANN".to_owned()));
    assert_eq!(answers.values["stars"], AttributeValue::Float(4.5));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_helper_resolves_the_manager(_app: Application) -> laravel::Result<()> {
    assert!(forms().await.is_ok());
    assert!(format!("{:?}", FormsServiceProvider::new()).contains("default"));
    Ok(())
}
