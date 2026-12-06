//! The package's one error type, with the PHP twin's (translated) exception messages.

use media_library_for_rust_laravel::MediaError;
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use package_toolkit_for_rust_laravel::translation;

use laravel::validation::InvalidInput;

/// Everything the forms API can fail with. User-facing messages are the PHP twin's, in the
/// current locale.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
#[non_exhaustive]
pub enum FormsError {
    /// `FormNotFoundException`: no live form has the key.
    #[error("{}", message("form_not_found", "key", key))]
    #[status(404)]
    FormNotFound {
        /// The key looked up.
        key: String,
    },

    /// `MultipleFormsFoundException`: more than one live form has the key.
    #[error("{}", message("multiple_forms_found", "key", key))]
    #[status(409)]
    MultipleFormsFound {
        /// The key looked up.
        key: String,
    },

    /// `UnresolvableFieldException`: no resolver is registered for the field's type, and none
    /// as `default`.
    #[error("{}", message("unresolvable_field", "type", field_type))]
    #[status(500)]
    UnresolvableField {
        /// The field's type.
        field_type: String,
    },

    /// `FormSubmissionClosedException`: the form is not public, or it expired.
    #[error("{}", message("submission_closed", "key", key))]
    #[status(403)]
    SubmissionClosed {
        /// The form's key.
        key: String,
    },

    /// `DraftNotFoundException`: no draft has the uuid (or it isn't a uuid, or belongs to another
    /// form or sender).
    #[error("{}", message("draft_not_found", "uuid", uuid))]
    #[status(404)]
    DraftNotFound {
        /// The uuid looked up.
        uuid: String,
    },

    /// `SubmissionNotFoundException`: no submission has the uuid.
    #[error("{}", message("submission_not_found", "uuid", uuid))]
    #[status(404)]
    SubmissionNotFound {
        /// The uuid looked up.
        uuid: String,
    },

    /// `ReviewsDisabledException`: `FORMS_APPROVALS_ENABLED` is off.
    #[error("{}", translation::trans_with("forms::messages.reviews_disabled", &[("setting", "FORMS_APPROVALS_ENABLED")]))]
    #[status(409)]
    ReviewsDisabled,

    /// `SubmissionNotReviewableException::for()`: the submission is a draft.
    #[error("{}", message("submission_not_reviewable", "uuid", uuid))]
    #[status(409)]
    SubmissionNotReviewable {
        /// The submission's uuid.
        uuid: String,
    },

    /// `SubmissionNotReviewableException::withoutReviewers()`: no reviewers were named.
    #[error("{}", message("submission_review_without_reviewers", "uuid", uuid))]
    #[status(422)]
    SubmissionReviewWithoutReviewers {
        /// The submission's uuid.
        uuid: String,
    },

    /// The submission failed validation (the PHP `ValidationException`): the messages by field
    /// path, in the order PHP reports them.
    #[error("{0}")]
    #[status(422)]
    Invalid(InvalidInput),

    /// A stored rule names a rule the twin doesn't run (PHP: `BadMethodCallException` for an
    /// unknown rule). The rule is a form definition's, so it is an operator's problem.
    #[error("The validation rule [{rule}] is not supported.")]
    #[status(500)]
    UnsupportedRule {
        /// The rule as stored.
        rule: String,
    },

    /// A stored rule can't run as written (PHP: `InvalidArgumentException`), such as `size`
    /// without its parameter.
    #[error("The validation rule [{rule}] is invalid: {problem}")]
    #[status(500)]
    InvalidRule {
        /// The rule as stored.
        rule: String,
        /// What's wrong with it.
        problem: String,
    },

    /// A form definition the package can't read (PHP: a `TypeError` or
    /// `InvalidArgumentException` from `FormDefinitionData::fromArray`).
    #[error("Invalid form definition: {0}")]
    #[status(422)]
    InvalidDefinition(String),

    /// A host model reference whose key isn't one the sender columns hold: an integer
    /// (`FORMS_KEY_TYPE=bigint`), a UUID or a ULID with the `uuid-keys` / `ulid-keys` feature, each
    /// in its canonical spelling (`"05"` is refused, `"5"` names row 5).
    #[error("Only {} model keys are supported, [{}#{}] given.", crate::keys::described(), .0.kind, .0.id)]
    #[status(422)]
    UnsupportedKey(ModelRef),

    /// The media library refused an upload (its type, size, …). The media library's own
    /// [`MediaError`] is inside: [`FormsError::media`] reads it.
    #[error("{0}")]
    #[status(422)]
    Media(laravel::Error),

    /// The approvals engine refused the review.
    #[error("{0}")]
    #[status(422)]
    Approvals(laravel::Error),

    /// A setting the package can't run with (the PHP `InvalidConfigurationException`).
    #[error("{0}")]
    #[status(500)]
    InvalidConfiguration(ConfigError),

    /// A framework error: the database or the container failed.
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

fn message(key: &str, placeholder: &str, value: &str) -> String {
    translation::trans_with(&format!("forms::messages.{key}"), &[(placeholder, value)])
}

impl From<laravel::Error> for FormsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl From<ConfigError> for FormsError {
    fn from(error: ConfigError) -> Self {
        Self::InvalidConfiguration(error)
    }
}

impl From<MediaError> for FormsError {
    fn from(error: MediaError) -> Self {
        match error {
            MediaError::Framework(inner) => Self::lift(inner),
            other => Self::Media(laravel::Error::from(other)),
        }
    }
}

impl From<approvals_for_rust_laravel::ApprovalsError> for FormsError {
    fn from(error: approvals_for_rust_laravel::ApprovalsError) -> Self {
        Self::lift(laravel::Error::from(error))
    }
}

impl FormsError {
    /// The package error inside a framework error (one that crossed a transaction or a
    /// listener), else the framework error itself.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        if let Some(forms) = error.downcast_ref::<Self>() {
            return forms.clone();
        }
        if error.downcast_ref::<MediaError>().is_some() {
            return Self::Media(error);
        }
        if error
            .downcast_ref::<approvals_for_rust_laravel::ApprovalsError>()
            .is_some()
        {
            return Self::Approvals(error);
        }
        Self::Framework(error)
    }

    /// The media library's error, when it refused an upload.
    #[must_use]
    pub fn media(&self) -> Option<&MediaError> {
        match self {
            Self::Media(error) => error.downcast_ref::<MediaError>(),
            _ => None,
        }
    }

    /// The validation messages, when the submission failed validation.
    #[must_use]
    pub const fn errors(&self) -> Option<&InvalidInput> {
        match self {
            Self::Invalid(errors) => Some(errors),
            _ => None,
        }
    }
}

/// The package error as a framework error, unwrapping a framework error it wrapped.
pub(crate) fn framework(error: FormsError) -> laravel::Error {
    match error {
        FormsError::Framework(inner) => inner,
        other => laravel::Error::from(other),
    }
}
