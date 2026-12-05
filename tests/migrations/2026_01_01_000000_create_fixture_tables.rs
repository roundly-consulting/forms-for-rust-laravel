use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("submitters", |table| {
            table.id();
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
