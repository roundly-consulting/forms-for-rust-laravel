//! A per-field row's lifecycle status (`draft`, `final`, …; null on rows older than drafts).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("submissions", |table| {
            table.after("value", |table| {
                table.string("status").nullable().index();
            });
        })
        .await
}
