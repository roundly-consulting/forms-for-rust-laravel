//! The service provider: config, translations, the API, the field resolvers and autofills, the
//! migrations, the `forms:sync` command and the listeners.

use std::fmt;
use std::sync::Arc;

use approvals_for_rust_laravel::ApprovalsApi;
use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::embed::Embedded;
use laravel::foundation::ServiceProvider;
use laravel::model::Model;
use media_library_for_rust_laravel::ModelRegistry;
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::{reference, translation};

use crate::NAMESPACE;
use crate::config::FormsConfig;
use crate::contract::FormsApi;
use crate::error::FormsError;
use crate::listeners;
use crate::manager::FormsManager;
use crate::models::Submission;
use crate::resolvers::{Autofill, FieldRegistry, FieldResolver};

laravel::db::migrations!(fn migrations = "database/migrations");

static LANG: Embedded = laravel::embed!("resources/lang");

/// Registers the package: config, translations, the [`FormsApi`], the field resolvers (`default`,
/// `file`, `image`, and any added with [`resolver`](Self::resolver)) and autofills, the
/// migrations, the `forms:sync` command and the listeners.
///
/// ```no_run
/// # use media_library_for_rust_laravel::MediaLibraryServiceProvider;
/// # use forms_for_rust_laravel::{FormsServiceProvider, Submission};
/// # fn app(builder: laravel::foundation::ApplicationBuilder) -> laravel::foundation::ApplicationBuilder {
/// builder.with_providers(|providers| {
///     providers.add(MediaLibraryServiceProvider::default().model::<Submission>());
///     providers.add(FormsServiceProvider::new());
/// })
/// # }
/// ```
///
/// Submission rows store uploads in the media library, so they must be registered with its
/// provider: the application refuses to boot otherwise. With `FORMS_APPROVALS_ENABLED` on, the
/// approvals provider must be registered too.
#[derive(Clone, Default)]
pub struct FormsServiceProvider {
    registry: FieldRegistry,
}

impl fmt::Debug for FormsServiceProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FormsServiceProvider")
            .field("registry", &self.registry)
            .finish()
    }
}

impl FormsServiceProvider {
    /// The provider, with the bundled resolvers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores fields of `field_type` with `resolver` (`default` for every unmapped type).
    #[must_use]
    pub fn resolver(mut self, field_type: impl Into<String>, resolver: Arc<dyn FieldResolver>) -> Self {
        self.registry.set_resolver(field_type, resolver);
        self
    }

    /// Drops the resolver of `field_type`.
    #[must_use]
    pub fn without_resolver(mut self, field_type: &str) -> Self {
        self.registry.forget_resolver(field_type);
        self
    }

    /// Fills fields whose `autofill` column names `name` with `autofill`.
    #[must_use]
    pub fn autofill(mut self, name: impl Into<String>, autofill: Arc<dyn Autofill>) -> Self {
        self.registry.set_autofill(name, autofill);
        self
    }
}

impl ServiceProvider for FormsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        translation::register(NAMESPACE, &LANG);
        reference::register_default(app);
        app.instance_as(Arc::new(FormsManager) as Arc<dyn FormsApi>);
        app.instance(self.registry.clone());
        let events = app.events();
        events.listen_at_dispatch(listeners::form_created);
        events.listen_at_dispatch(listeners::form_updated);
        events.listen_at_dispatch(listeners::form_deleted);
        events.listen_at_dispatch(listeners::group_created);
        events.listen_at_dispatch(listeners::group_updated);
        events.listen_at_dispatch(listeners::group_deleted);
        events.listen_at_dispatch(listeners::field_created);
        events.listen_at_dispatch(listeners::field_updated);
        events.listen_at_dispatch(listeners::field_deleted);
        events.listen_at_dispatch(listeners::clear_attachments);
        events.listen_at_dispatch(listeners::sync_submission_status);
        if app.config().section::<FormsConfig>().run_migrations {
            app.migrations().add(migrations());
        }
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let config = app.config().section::<FormsConfig>().clone();
        config.validate().map_err(FormsError::InvalidConfiguration)?;
        let registered = match app.resolve::<ModelRegistry>().await {
            Ok(registry) => registry.get(<Submission as Model>::META.morph).is_some(),
            Err(_) => false,
        };
        if !registered {
            return Err(FormsError::InvalidConfiguration(ConfigError::invalid(
                "MediaLibraryServiceProvider",
                "",
                "submissions registered with the media library \
                 (MediaLibraryServiceProvider::default().model::<Submission>())",
            ))
            .into());
        }
        if config.approvals_enabled && app.resolve::<dyn ApprovalsApi>().await.is_err() {
            return Err(FormsError::InvalidConfiguration(ConfigError::invalid(
                "FORMS_APPROVALS_ENABLED",
                "true",
                "the approvals provider registered (ApprovalsServiceProvider), or reviews off",
            ))
            .into());
        }
        Ok(())
    }
}
