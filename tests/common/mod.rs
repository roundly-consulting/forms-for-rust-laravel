//! Host fixtures: a `Submitter` that sends submissions, a `Reviewer` that decides them, and the
//! test application (media library + approvals + forms, in-memory SQLite unless CI says
//! otherwise, the `sync` queue).

#![allow(dead_code)]

use std::sync::Arc;

use approvals_for_rust_laravel::{ApprovalsServiceProvider, GivesApprovals};
use forms_for_rust_laravel::{
    Autofill, Field, Form, FormsServiceProvider, HasForms, HostKey, Submission, SubmissionInput, forms,
};
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use media_library_for_rust_laravel::MediaLibraryServiceProvider;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

laravel::db::migrations!(fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

/// A host model that sends submissions, keyed by the sender key type this build stores.
#[model(morph = "submitter")]
pub struct Submitter {
    pub id: HostKey,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl HasForms for Submitter {}

/// A host model that reviews submissions.
#[model(morph = "reviewer")]
pub struct Reviewer {
    pub id: i64,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl GivesApprovals for Reviewer {}

impl approvals_for_rust_laravel::SoftDeletable for Reviewer {}

/// The PHP suite's `CustomAutofill`: fills `<name> Autofill`.
pub struct CustomAutofill;

#[async_trait]
impl Autofill for CustomAutofill {
    async fn fill(&self, field: &Field) -> Value {
        json!(format!("{} Autofill", field.name))
    }
}

/// The name the PHP twin stores for [`CustomAutofill`].
pub const CUSTOM_AUTOFILL: &str = "RoundlyConsulting\\Forms\\Tests\\testable\\CustomAutofill";

/// In-memory SQLite, unless the CI leg sets `DB_CONNECTION` and `DATABASE_URL`.
pub fn database() -> [(&'static str, String); 2] {
    [
        (
            "DB_CONNECTION",
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL",
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
    ]
}

/// Whether the tests run on SQLite.
pub fn on_sqlite() -> bool {
    std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite")
}

/// The forms provider the suite registers.
pub fn provider() -> FormsServiceProvider {
    FormsServiceProvider::new().autofill(CUSTOM_AUTOFILL, Arc::new(CustomAutofill))
}

/// The application builder with `forms` as the forms provider.
pub fn configure_with(forms: FormsServiceProvider) -> ApplicationBuilder {
    testing_for_rust_laravel::app::configure(DIR, forms)
        .with_providers(|providers| {
            providers.add(MediaLibraryServiceProvider::default().model::<Submission>());
            providers.add(
                ApprovalsServiceProvider::new()
                    .approver::<Reviewer>()
                    .approvable::<forms_for_rust_laravel::FormSubmission>(),
            );
        })
        .with_envs(database())
        // The sender key type this build stores (`uuid-keys` / `ulid-keys`).
        .with_env("FORMS_KEY_TYPE", forms_for_rust_laravel::host_key_type())
        .with_env("QUEUE_CONNECTION", "sync")
        .with_migrations(fixture_migrations())
        .refresh_database()
}

/// The application builder every test starts from.
pub fn configure() -> ApplicationBuilder {
    configure_with(provider())
}

/// The default test application.
pub fn create() -> Application {
    configure().create()
}

/// The application with reviews on.
pub fn create_reviewing() -> Application {
    configure().with_env("FORMS_APPROVALS_ENABLED", "true").create()
}

/// The application with extra `FORMS_*` settings.
pub fn create_with(envs: &[(&str, &str)]) -> Application {
    configure()
        .with_envs(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())))
        .create()
}

/// A host model as a reference.
pub fn r<M: laravel::model::Model<Key: Into<package_toolkit_for_rust_laravel::reference::RefKey>>>(
    model: &M,
) -> ModelRef {
    ModelRef::of(model)
}

pub async fn submitter() -> laravel::Result<Submitter> {
    create!(Submitter {}).await
}

pub async fn reviewer() -> laravel::Result<Reviewer> {
    create!(Reviewer {}).await
}

/// A submission's values.
pub fn input(value: Value) -> SubmissionInput {
    SubmissionInput::from_json(value)
}

/// A public form `contact` with `about.name` (required, max 50), `about.email` (email) and
/// `about.age` (number).
pub async fn contact() -> laravel::Result<Form> {
    Ok(forms()
        .await?
        .define("contact", "Contact")
        .public(true)
        .group("about", "About you", |group| {
            group
                .field("name", "Name")
                .rules(["required", "max:50"], serde_json::Map::new());
            group.field("email", "Email").email();
            group.field("age", "Age").number();
        })
        .create()
        .await?)
}
