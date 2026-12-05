//! One row per whole submission (the aggregate a review targets): uuid, sender, form, status.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("form_submissions", |table| {
            table.id();
            table.uuid("uuid").unique();
            table.nullable_morphs("sender");
            table.foreign_id("form_id").references("forms").cascade_on_delete();
            table.string("status").index();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
