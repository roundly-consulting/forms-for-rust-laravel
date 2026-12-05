//! A group's fields: key, name, type, help, autofill, options, rules and order.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("fields", |table| {
            table.id();
            table.foreign_id("form_id").references("forms").cascade_on_delete();
            table.foreign_id("group_id").references("groups").cascade_on_delete();
            table.string("name");
            table.string("key");
            table.string("help").nullable();
            table.string("type").default("text");
            table.string("autofill").nullable();
            // Deliberately `json`, not `jsonb`: a value => label map whose key order is the
            // select's display order. PostgreSQL's `jsonb` sorts object keys.
            table.json("options").nullable();
            table.jsonb("validations").nullable();
            table.integer("order").default("0");
            table.timestamps();
            table.soft_deletes();
            // 0 while live, the row's own id once soft-deleted (see the forms table).
            table.big_integer("deleted_token").unsigned().default("0");
            table.unique(["group_id", "key", "deleted_token"]);
        })
        .await
}
