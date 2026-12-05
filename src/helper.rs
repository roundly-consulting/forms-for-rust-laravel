//! The facade stand-in: the API as registered in the container.

use laravel::container::Inject;

use crate::contract::FormsApi;
use crate::error::FormsError;

/// The package's API, as registered in the container: the manager, or a fake in tests.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside a running
/// application (never a panic), or the container's error when the provider isn't registered.
pub async fn forms() -> Result<Inject<dyn FormsApi>, FormsError> {
    Ok(package_toolkit_for_rust_laravel::app::resolve::<dyn FormsApi>().await?)
}

/// [`forms()`].
pub(crate) async fn api() -> Result<Inject<dyn FormsApi>, FormsError> {
    forms().await
}
