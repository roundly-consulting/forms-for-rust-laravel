//! Defining forms: the builders, sync from code and config, updates, soft deletes and restores,
//! the structure events, the resources, and the field helpers.

mod common;

use std::sync::Arc;

use forms_for_rust_laravel::events::{
    FieldCreated, FieldDeleted, FieldUpdated, FormCreated, FormDeleted, FormUpdated, GroupCreated, GroupDeleted,
    GroupUpdated,
};
use forms_for_rust_laravel::{
    FieldDefinitionData, FieldRegistry, FieldResource, Form, FormDefinitionData, FormResource, FormsError, Group,
    GroupDefinitionData, GroupResource, forms,
};
use laravel::event;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Map, json};

fn group_of<'a>(form: &'a Form, key: &str) -> &'a Group {
    form.groups
        .try_loaded()
        .unwrap_or_default()
        .iter()
        .find(|group| group.key == key)
        .unwrap_or_else(|| panic!("no group {key}"))
}

#[laravel::test(app = common::create)]
async fn a_form_is_defined_with_groups_and_fields_in_order(_app: Application) -> laravel::Result<()> {
    let events = event::fake()
        .only::<FormCreated>()
        .only::<GroupCreated>()
        .only::<FieldCreated>();
    let expires: Timestamp = "2099-01-02T03:04:05Z".parse()?;
    let form = forms()
        .await?
        .define("signup", "Sign up")
        .public(true)
        .expires_at(expires)
        .group("you", "You", |group| {
            group.field("name", "Name").required().help("Your name").autofill("Ann");
            group.field("email", "Email").email();
            group.field("age", "Age").number().order(9);
            group.field("agree", "Agree").checkbox();
            group.field("born", "Born").date();
            group.field("cv", "CV").file();
            group.field("bio", "Bio").textarea();
            group.field("size", "Size").select(json!({"s": "Small"}));
            group.field("vat", "VAT").visible_when("kind", json!("business"), "=");
            group.field("id", "ID").required_when("kind", json!("company"), "=");
            group
                .field("note", "Note")
                .r#type("text")
                .options(json!(["a"]))
                .messages(Map::new());
        })
        .group("later", "Later", |group| {
            group.order(3);
        })
        .create()
        .await?;
    // Created rows come back without their relations, as in PHP: find loads them.
    assert!(form.groups.try_loaded().is_none());
    let form = forms().await?.find("signup").await?;
    assert!(form.is_public);
    assert_eq!(form.expires_at, Some(expires));
    let you = group_of(&form, "you");
    let fields = you.fields.try_loaded().unwrap_or_default();
    let keys: Vec<&str> = fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "name", "email", "agree", "born", "cv", "bio", "size", "vat", "age", "id", "note"
        ]
    );
    assert_eq!(group_of(&form, "later").order, 3);
    let name = &fields[0];
    assert!(name.is_required());
    assert!(!name.has_options());
    assert!(name.has_validations());
    assert_eq!(name.path().await?, "signup.you.name");
    assert_eq!(name.autofill_value().await, json!("Ann"));
    assert_eq!(fields[2].validations, Some(json!(["boolean"])));
    assert!(fields[6].has_options());
    assert_eq!(
        fields[7].conditions,
        Some(json!([{"field": "kind", "operator": "=", "value": "business"}]))
    );
    events.assert_dispatched_times::<FormCreated>(1);
    events.assert_dispatched_times::<GroupCreated>(2);
    events.assert_dispatched_times::<FieldCreated>(11);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_missing_or_duplicated_key_is_an_error(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    assert!(matches!(api.find("nope").await, Err(FormsError::FormNotFound { .. })));
    common::contact().await?;
    assert!(api.find("contact").await.is_ok());
    // A live key is unique.
    assert!(common::contact().await.is_err());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_update_builder_changes_only_what_it_names(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let events = event::fake()
        .only::<FormUpdated>()
        .only::<GroupUpdated>()
        .only::<FieldUpdated>()
        .only::<FieldCreated>()
        .only::<GroupCreated>();
    let api = forms().await?;
    let updated = api
        .update("contact")
        .await?
        .name("Contact us")
        .public(false)
        .expires_at("2030-01-01T00:00:00Z".parse()?)
        .group("about", "About", |group| {
            group.field("name", "Full name").required();
            group.field("phone", "Phone");
        })
        .group("extra", "Extra", |group| {
            group.field("x", "X");
        })
        .save()
        .await?;
    assert_eq!(updated.id, form.id);
    assert_eq!(updated.name, "Contact us");
    assert!(!updated.is_public);
    let about = group_of(&updated, "about");
    assert_eq!(about.name, "About");
    let keys: Vec<String> = about
        .fields
        .try_loaded()
        .unwrap_or_default()
        .iter()
        .map(|field| format!("{}={}", field.key, field.name))
        .collect();
    // By position, then id: `phone` is second in the update, so it sits next to `email`.
    assert_eq!(keys, ["name=Full name", "email=Email", "phone=Phone", "age=Age"]);
    events.assert_dispatched_times::<FormUpdated>(1);
    events.assert_dispatched_times::<GroupUpdated>(1);
    events.assert_dispatched_times::<GroupCreated>(1);
    events.assert_dispatched_times::<FieldCreated>(2);

    // Nothing changed: nothing fires.
    let quiet = event::fake().only::<FormUpdated>().only::<FieldUpdated>();
    let definition = api.update("contact").await?.to_data();
    api.update_from(definition).await?;
    quiet.assert_not_dispatched::<FormUpdated>();
    quiet.assert_not_dispatched::<FieldUpdated>();
    assert!(matches!(
        api.update_from(FormDefinitionData::new("ghost", "Ghost")).await,
        Err(FormsError::FormNotFound { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn sync_creates_then_updates_by_key(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    let definition = FormDefinitionData::new("survey", "Survey").public(true).group(
        GroupDefinitionData::new("g", "G")
            .order(2)
            .field(FieldDefinitionData::new("q", "Question")),
    );
    assert_eq!(api.sync(Some(vec![definition.clone()])).await?, ["survey"]);
    let mut changed = definition;
    changed.name = "Survey 2".to_owned();
    changed.groups[0].fields[0].name = "Q".to_owned();
    assert_eq!(api.sync(Some(vec![changed])).await?, ["survey"]);
    let form = api.find("survey").await?;
    assert_eq!(form.name, "Survey 2");
    assert_eq!(
        group_of(&form, "g").fields.try_loaded().unwrap_or_default()[0].name,
        "Q"
    );
    assert_eq!(Form::query().count().await?, 1);
    assert!(api.sync(None).await?.is_empty(), "no FORMS_DEFINITIONS");
    Ok(())
}

fn create_with_definitions() -> Application {
    common::create_with(&[(
        "FORMS_DEFINITIONS",
        r#"[{"key": "faq", "name": "FAQ", "isPublic": true, "groups": [{"key": "g", "name": "G", "fields": [{"key": "q", "name": "Q", "rules": ["required"]}]}]}]"#,
    )])
}

#[laravel::test(app = create_with_definitions)]
async fn the_sync_command_syncs_the_configured_definitions(app: Application) -> laravel::Result<()> {
    app.command("forms:sync")
        .await
        .assert_successful()
        .assert_output_contains("Synced form [faq].");
    let form = forms().await?.find("faq").await?;
    assert!(form.is_public);
    let field = &group_of(&form, "g").fields.try_loaded().unwrap_or_default()[0];
    assert_eq!(field.validations, Some(json!(["required"])));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_sync_command_says_when_nothing_is_configured(app: Application) -> laravel::Result<()> {
    app.command("forms:sync")
        .await
        .assert_successful()
        .assert_error_output_contains("No form definitions configured.");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_trashed_form_frees_its_key_and_comes_back(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    let form = common::contact().await?;
    let events = event::fake().only::<FormDeleted>().only::<FormUpdated>();
    api.delete_form(&form, false).await?;
    events.assert_dispatched_times::<FormDeleted>(1);
    assert!(matches!(
        api.find("contact").await,
        Err(FormsError::FormNotFound { .. })
    ));
    let trashed = Form::query()
        .filter(Form::id.eq(form.id))
        .first()
        .await?
        .unwrap_or_else(|| form.clone());
    assert!(trashed.trashed());
    assert_eq!(trashed.deleted_token, form.id);
    assert_eq!(Form::query().filter(Form::only_trashed()).count().await?, 1);

    // Restoring an untrashed form changes nothing.
    let other = api.define("other", "Other").create().await?;
    assert_eq!(api.restore_form(&other).await?.id, other.id);

    let restored = api.restore_form(&trashed).await?;
    assert!(!restored.trashed());
    assert_eq!(restored.deleted_token, 0);
    events.assert_dispatched_times::<FormUpdated>(1);
    assert_eq!(api.find("contact").await?.id, form.id);

    // Trashed again, the key is reused; for good, the row is gone.
    api.delete_form(&restored, false).await?;
    let again = common::contact().await?;
    assert_ne!(again.id, form.id);
    api.delete_form(&again, true).await?;
    events.assert_dispatched_times::<FormDeleted>(3);
    assert_eq!(Form::query().filter(Form::id.eq(again.id)).count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn groups_and_fields_are_trashed_and_restored(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    common::contact().await?;
    let form = api.find("contact").await?;
    let group = group_of(&form, "about").clone();
    let field = group.fields.try_loaded().unwrap_or_default()[0].clone();
    let events = event::fake()
        .only::<GroupDeleted>()
        .only::<FieldDeleted>()
        .only::<GroupUpdated>()
        .only::<FieldUpdated>();

    api.delete_field(&field, false).await?;
    let found = api.find("contact").await?;
    assert_eq!(
        group_of(&found, "about").fields.try_loaded().unwrap_or_default().len(),
        2
    );
    let trashed = forms_for_rust_laravel::Field::query()
        .filter(forms_for_rust_laravel::Field::id.eq(field.id))
        .first()
        .await?
        .unwrap_or_else(|| field.clone());
    assert!(trashed.trashed());
    let back = api.restore_field(&trashed).await?;
    assert!(!back.trashed());
    assert_eq!(api.restore_field(&back).await?.id, back.id);

    api.delete_group(&group, false).await?;
    assert!(
        api.find("contact")
            .await?
            .groups
            .try_loaded()
            .unwrap_or_default()
            .is_empty()
    );
    let trashed = Group::query()
        .filter(Group::id.eq(group.id))
        .first()
        .await?
        .unwrap_or_else(|| group.clone());
    let back = api.restore_group(&trashed).await?;
    assert!(!back.trashed());
    assert_eq!(api.restore_group(&back).await?.id, back.id);

    api.delete_field(&field, true).await?;
    api.delete_group(&group, true).await?;
    events.assert_dispatched_times::<FieldDeleted>(2);
    events.assert_dispatched_times::<GroupDeleted>(2);
    events.assert_dispatched_times::<FieldUpdated>(1);
    events.assert_dispatched_times::<GroupUpdated>(1);
    assert!(
        api.find("contact")
            .await?
            .groups
            .try_loaded()
            .unwrap_or_default()
            .is_empty()
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn scopes_read_public_active_and_expired_forms(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let api = forms().await?;
    let open = api.define("open", "Open").public(true).create().await?;
    let past: Timestamp = "2000-01-01T00:00:00Z".parse()?;
    let expired = api.define("old", "Old").public(true).expires_at(past).create().await?;
    let private = api.define("private", "Private").create().await?;
    assert!(open.is_accepting_submissions());
    assert!(!expired.is_accepting_submissions() && expired.is_expired());
    assert!(!private.is_accepting_submissions());
    assert!(matches!(
        private.ensure_accepting_submissions(),
        Err(FormsError::SubmissionClosed { .. })
    ));
    assert_eq!(Form::query().filter(Form::public()).count().await?, 2);
    // `active` is about the expiry only, as in PHP.
    assert_eq!(Form::query().filter(Form::active()).count().await?, 2);
    assert_eq!(Form::query().filter(Form::expired()).count().await?, 1);
    assert!(Form::factory().public().with_expiration().create().await?.is_public);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_resources_carry_no_class_names(_app: Application) -> laravel::Result<()> {
    common::contact().await?;
    let form = forms().await?.find("contact").await?;
    let resource = serde_json::to_value(FormResource::of(&form).await)?;
    testing_for_rust_laravel::json::assert_no_class_names(&resource);
    assert_eq!(resource["groups"][0]["fields"][0]["key"], "name");
    let group = group_of(&form, "about");
    let group_resource = serde_json::to_value(GroupResource::of(group).await)?;
    assert_eq!(group_resource["fields"].as_array().map(Vec::len), Some(3));
    let field = &group.fields.try_loaded().unwrap_or_default()[1];
    let field_resource = serde_json::to_value(FieldResource::of(field).await)?;
    assert_eq!(field_resource["validations"]["validations"], json!(["email"]));
    let bare = Group::query()
        .filter(Group::id.eq(group.id))
        .first()
        .await?
        .unwrap_or_else(|| group.clone());
    assert!(
        serde_json::to_value(GroupResource::of(&bare).await)?
            .get("fields")
            .is_none()
    );
    Ok(())
}

fn create_without_default() -> Application {
    common::configure_with(common::provider().without_resolver("default")).create()
}

#[laravel::test(app = create_without_default)]
async fn a_field_without_a_resolver_is_an_error(_app: Application) -> laravel::Result<()> {
    common::contact().await?;
    let form = forms().await?.find("contact").await?;
    let field = group_of(&form, "about").fields.try_loaded().unwrap_or_default()[0].clone();
    assert!(matches!(
        field.resolver().await,
        Err(FormsError::UnresolvableField { .. })
    ));
    let file = forms_for_rust_laravel::Field::factory()
        .of_type("file")
        .create()
        .await?;
    assert!(file.resolver().await.is_ok());
    assert!(FieldRegistry::default().resolver_count() >= 3);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn autofills_fill_by_name(_app: Application) -> laravel::Result<()> {
    let form = forms()
        .await?
        .define("auto", "Auto")
        .group("g", "G", |group| {
            group.field("a", "A").autofill(common::CUSTOM_AUTOFILL);
            group.field("b", "B").autofill(" ");
            group.field("c", "C");
        })
        .create()
        .await?;
    let form = forms().await?.find(&form.key).await?;
    let fields = group_of(&form, "g").fields.try_loaded().unwrap_or_default().to_vec();
    assert_eq!(fields[0].autofill_value().await, json!("A Autofill"));
    assert_eq!(fields[1].autofill_value().await, json!(" "));
    assert_eq!(fields[2].autofill_value().await, json!(null));
    let _ = Arc::new(common::CustomAutofill);
    Ok(())
}
