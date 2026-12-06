use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("submitters", |table| {
            // The sender key type this build stores (`FORMS_KEY_TYPE`).
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.id();
            #[cfg(feature = "uuid-keys")]
            table.uuid("id").primary();
            #[cfg(feature = "ulid-keys")]
            table.ulid("id").primary();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("reviewers", |table| {
            table.id();
            table.timestamps();
        })
        .await
}
