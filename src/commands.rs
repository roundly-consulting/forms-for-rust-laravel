//! The `forms:sync` console command (the PHP `SyncFormsCommand`).

use laravel::console::{Console, command};

use crate::helper::api;

/// Sync forms defined in config into the database.
#[command("forms:sync")]
pub async fn sync(console: &mut Console) -> laravel::Result<u8> {
    let synced = api().await?.sync(None).await?;
    if synced.is_empty() {
        console.info("No form definitions configured.");
        return Ok(0);
    }
    for key in &synced {
        console.line(format!("Synced form [{key}]."));
    }
    console.info(format!("Synced {} form(s).", synced.len()));
    Ok(0)
}
