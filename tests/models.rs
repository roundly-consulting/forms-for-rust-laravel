//! The models' factories, scopes and small accessors.

mod common;

use forms_for_rust_laravel::{Field, Form, FormSubmission, Group, ModelRef, Submission, SubmissionStatus};
use laravel::testing::prelude::*;

#[laravel::test(app = common::create)]
async fn the_factories_build_a_whole_tree(_app: Application) -> laravel::Result<()> {
    let form = Form::factory().create().await?;
    let group = Group::factory().for_form(&form).create().await?;
    assert_eq!(group.form_id, form.id);
    assert!(!group.trashed());
    let field = Field::factory().for_group(&group).of_type("email").create().await?;
    assert_eq!(
        (field.form_id, field.group_id, field.r#type.as_str()),
        (form.id, group.id, "email")
    );

    let row = Submission::factory().for_field(&field).create().await?;
    assert_eq!((row.form_id, row.group_id, row.field_id), (form.id, group.id, field.id));
    assert!(!row.trashed() && !row.is_draft());
    assert_eq!(row.model_ref(), ModelRef::new("submission", row.id));
    assert_eq!(row.sender(), None);

    // A row without parents gets its own form, group and field.
    let orphan = Submission::factory().create().await?;
    assert!(orphan.form_id > 0 && orphan.group_id > 0 && orphan.field_id > 0);
    let alone = Group::factory().create().await?;
    assert!(alone.form_id > 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn whole_submissions_scope_by_status(_app: Application) -> laravel::Result<()> {
    let form = Form::factory().create().await?;
    let pending = FormSubmission::factory().for_form(&form).pending().create().await?;
    let done = FormSubmission::factory().for_form(&form).create().await?;
    assert_eq!(done.status, SubmissionStatus::Final);
    assert!(pending.is_pending_approval() && !done.is_pending_approval());

    let waiting = FormSubmission::query()
        .filter(FormSubmission::pending_approval() & FormSubmission::kept())
        .get()
        .await?;
    assert_eq!(waiting.iter().map(|row| row.id).collect::<Vec<_>>(), [pending.id]);
    Ok(())
}
