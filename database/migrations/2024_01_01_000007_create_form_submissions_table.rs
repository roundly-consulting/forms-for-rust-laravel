//! One row per whole submission (the aggregate a review targets): uuid, sender, form, status.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("form_submissions", |table| {
            table.id();
            table.uuid("uuid").unique();
            // `FORMS_KEY_TYPE`: the `uuid-keys` / `ulid-keys` feature picks the sender columns.
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.nullable_morphs("sender");
            #[cfg(feature = "uuid-keys")]
            table.nullable_uuid_morphs("sender");
            #[cfg(feature = "ulid-keys")]
            table.nullable_ulid_morphs("sender");
            table.foreign_id("form_id").references("forms").cascade_on_delete();
            table.string("status").index();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
