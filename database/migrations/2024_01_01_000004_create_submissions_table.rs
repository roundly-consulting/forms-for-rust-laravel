//! One row per answered field: the submission's uuid, the sender, the field and its value.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("submissions", |table| {
            table.id();
            table.uuid("uuid").index();
            // `FORMS_KEY_TYPE=bigint`, the only key type the twin supports.
            // `FORMS_KEY_TYPE`: the `uuid-keys` / `ulid-keys` feature picks the sender columns.
            #[cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]
            table.nullable_morphs("sender");
            #[cfg(feature = "uuid-keys")]
            table.nullable_uuid_morphs("sender");
            #[cfg(feature = "ulid-keys")]
            table.nullable_ulid_morphs("sender");
            table.foreign_id("form_id").references("forms").cascade_on_delete();
            table.foreign_id("group_id").references("groups").cascade_on_delete();
            table.foreign_id("field_id").references("fields").cascade_on_delete();
            table.jsonb("value");
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
