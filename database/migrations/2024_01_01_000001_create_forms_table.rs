//! One row per form: its key and name, the expiry, the public switch and the soft-delete stamp.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("forms", |table| {
            table.id();
            table.string("key");
            table.string("name");
            table.timestamp("expires_at").nullable();
            // Quoted, as the PHP twin's SQLite schema reads the default back.
            table.boolean("is_public").default("0");
            table.timestamps();
            table.soft_deletes();
            // 0 while live, the row's own id once soft-deleted: a live key stays unique while a
            // trashed form gives its key up for reuse (no portable partial unique index).
            table.big_integer("deleted_token").unsigned().default("0");
            table.unique(["key", "deleted_token"]);
        })
        .await
}
