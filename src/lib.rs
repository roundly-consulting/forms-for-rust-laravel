//! # Forms for Rust Laravel
//!
//! Database-driven forms: forms, groups and fields defined in code or config, Laravel's
//! validation rules and messages stored with each field, conditional fields, submissions (final,
//! or drafts resumed and finalized later), uploads through the media library, typed answers read
//! back, and reviews through the approvals engine. The Rust twin of `forms-for-laravel`: same
//! tables, same rules, same messages, same JSON.
//!
//! - [`forms()`]: the [`FormsApi`] as registered in the container (the facade);
//! - [`FormsManager`]: the contract's implementation, for dependency injection;
//! - [`FormsFake`]: a recording double for host tests;
//! - [`actions`]: the use cases themselves.
//!
//! A host model that sends submissions implements [`HasForms`]. Its key is [`HostKey`]: `i64`,
//! or `Uuid` / the toolkit's lower-case `LowerUlid` with the `uuid-keys` / `ulid-keys` feature
//! (`FORMS_KEY_TYPE`):
//!
//! ```no_run
//! # use laravel::model::model;
//! use forms_for_rust_laravel::{HasForms, HostKey};
//!
//! #[model]
//! pub struct User {
//!     pub id: HostKey,
//! }
//!
//! impl HasForms for User {}
//! ```

pub mod actions;
mod builders;
mod casts;
mod commands;
mod config;
mod contract;
pub mod data;
mod enums;
mod error;
pub mod events;
mod fake;
mod handles;
mod helper;
mod input;
mod keys;
mod layout;
mod listeners;
mod manager;
mod media;
pub mod models;
mod php;
mod provider;
mod query;
mod resolvers;
mod resources;
mod traits;
mod validation;

pub use builders::{FieldBuilder, FormBuilder, GroupBuilder, UpdateFormBuilder};
pub use config::{FormsConfig, MediaVisibility};
pub use contract::FormsApi;
pub use data::{
    AssembledSubmission, Draft, FieldAnswer, FieldDefinitionData, FormDefinitionData, GroupDefinitionData, OpenReview,
    SubmissionData, SubmissionResult, Submit,
};
pub use enums::SubmissionStatus;
pub use error::FormsError;
pub use fake::{FormsFake, RecordedReview, RecordedSubmission};
pub use handles::{PendingSubmissionReview, SubmissionHandle, SubmissionTarget};
pub use helper::forms;
pub use input::{SubmissionInput, Upload};
pub use keys::{HostKey, host_key_type};
pub use manager::FormsManager;
pub use models::{
    Field, FieldFactory, Form, FormFactory, FormSubmission, FormSubmissionFactory, Group, GroupFactory, Submission,
    SubmissionFactory,
};
pub use provider::FormsServiceProvider;
pub use query::SubmissionQuery;
pub use resolvers::{Autofill, DefaultResolver, FieldRegistry, FieldResolver, MediaFileResolver};
pub use resources::{
    AutofillResource, FieldResource, FormResource, GroupResource, OptionsResource, ValidationsResource,
};
pub use traits::HasForms;

// Hosts read the typed answers (`AttributeValue`), pass senders and reviewers (`ModelRef`),
// implement resolvers and autofills (`async_trait`) and read status labels (`Helpers`) without
// adding the attributes, toolkit or enums crates themselves.
pub use attributes_for_rust_laravel::{AttributeType, AttributeValue};
pub use enums_for_rust_laravel::Helpers;
pub use package_toolkit_for_rust_laravel::async_trait;
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

/// The translation namespace: `forms::messages.form_not_found`.
pub const NAMESPACE: &str = "forms";
