//! A field's visibility conditions and its per-rule validation messages.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("fields", |table| {
            table.after("validations", |table| {
                table.jsonb("conditions").nullable();
                table.jsonb("messages").nullable();
            });
        })
        .await
}
