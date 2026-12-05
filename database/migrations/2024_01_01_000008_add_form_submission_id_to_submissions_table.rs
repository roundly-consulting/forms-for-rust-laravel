//! Ties every per-field row to its aggregate; deleting the aggregate keeps the rows.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("submissions", |table| {
            table.after("uuid", |table| {
                table
                    .foreign_id("form_submission_id")
                    .nullable()
                    .references("form_submissions")
                    .null_on_delete();
            });
        })
        .await
}
