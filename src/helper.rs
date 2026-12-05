//! The facade stand-in: the API as registered in the container.

use laravel::container::Inject;

use crate::contract::FormsApi;
use crate::error::FormsError;

/// The package's API, as registered in the container: the manager, or a fake in tests.
///
/// # Errors
///
/// When the provider isn't registered.
pub async fn forms() -> Result<Inject<dyn FormsApi>, FormsError> {
    Ok(laravel::resolve::<dyn FormsApi>().await?)
}

/// [`forms()`].
pub(crate) async fn api() -> Result<Inject<dyn FormsApi>, FormsError> {
    forms().await
}
