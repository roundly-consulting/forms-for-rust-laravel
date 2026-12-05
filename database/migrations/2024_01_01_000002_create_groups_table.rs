//! A form's groups (sections): key, name and order.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("groups", |table| {
            table.id();
            table.foreign_id("form_id").references("forms").cascade_on_delete();
            table.string("name");
            table.string("key");
            table.integer("order").default("0");
            table.timestamps();
            table.soft_deletes();
            // 0 while live, the row's own id once soft-deleted (see the forms table).
            table.big_integer("deleted_token").unsigned().default("0");
            table.unique(["form_id", "key", "deleted_token"]);
        })
        .await
}
