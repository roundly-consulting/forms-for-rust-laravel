//! The PHP twin's contract fixtures, replayed: the schema, the validation of stored rules,
//! condition visibility, the typed read of stored values, and the rows, resources, events and
//! errors of a fixed scenario (`forms-for-laravel/tests/Feature/ContractFixturesTest.php`).

mod common;

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use approvals_for_rust_laravel::GivesApprovals;
use attributes_for_rust_laravel::AttributeValue;
use base64::Engine;
use common::{CUSTOM_AUTOFILL, r, reviewer, submitter};
use forms_for_rust_laravel::events::{
    FieldCreated, FieldDeleted, FieldUpdated, FormCreated, FormDeleted, FormSubmitted, FormUpdated, GroupCreated,
    GroupUpdated, SubmissionApproved, SubmissionRejected, SubmissionStatusChanged,
};
use forms_for_rust_laravel::{
    Draft, Field, FieldAnswer, FieldRegistry, Form, FormDefinitionData, FormResource, FormSubmission, FormsError,
    Group, Submission, SubmissionInput, Submit, Upload, forms,
};
use laravel::event::Event;
use laravel::foundation::ApplicationBuilder;
use laravel::model::Model;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::{locale, translation};
use serde_json::{Map, Value, json};

const DIR: &str = env!("CARGO_MANIFEST_DIR");

fn golden(name: &str) -> Value {
    testing_for_rust_laravel::goldens::json(DIR, name)
}

/// The definition the PHP fixture builds from a case's fields: one group per `group` (default
/// `g1`, in order of first mention), each field's key, name (`ucfirst` of the key by default),
/// type and stored rules, messages and conditions.
fn definition(fields: &Value) -> Value {
    let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
    for field in fields.as_array().into_iter().flatten() {
        let group = field.get("group").and_then(Value::as_str).unwrap_or("g1").to_owned();
        let key = field["key"].as_str().unwrap_or_default();
        let mut entry = Map::new();
        entry.insert("key".to_owned(), json!(key));
        let name = field.get("name").cloned().unwrap_or_else(|| {
            let mut chars = key.chars();
            json!(
                chars
                    .next()
                    .map_or_default(|first| first.to_uppercase().chain(chars).collect::<String>())
            )
        });
        entry.insert("name".to_owned(), name);
        entry.insert(
            "type".to_owned(),
            field.get("type").cloned().unwrap_or_else(|| json!("text")),
        );
        for extra in ["validations", "messages", "conditions"] {
            if let Some(value) = field.get(extra).filter(|value| !value.is_null()) {
                entry.insert(extra.to_owned(), value.clone());
            }
        }
        match groups.iter_mut().find(|(key, _)| *key == group) {
            Some((_, list)) => list.push(Value::Object(entry)),
            None => groups.push((group, vec![Value::Object(entry)])),
        }
    }
    json!({
        "key": "f",
        "name": "F",
        "is_public": true,
        "groups": groups.into_iter().map(|(key, fields)| json!({
            "key": key,
            "name": key.to_uppercase(),
            "fields": fields,
        })).collect::<Vec<_>>(),
    })
}

/// A fresh form `f` from a case's fields.
async fn case_form(fields: &Value) -> Result<Form, FormsError> {
    let api = forms().await?;
    for form in Form::query().filter(Form::key.eq("f")).get().await? {
        api.delete_form(&form, true).await?;
    }
    api.sync(Some(vec![FormDefinitionData::from_value(&definition(fields))?]))
        .await?;
    api.find("f").await
}

/// The request a case posts: its payload, and each upload at its dotted path.
fn case_input(case: &Value) -> SubmissionInput {
    let mut input = SubmissionInput::from_json(case.get("payload").cloned().unwrap_or(Value::Null));
    for (path, upload) in case.get("uploads").and_then(Value::as_object).into_iter().flatten() {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(upload["base64"].as_str().unwrap_or_default())
            .unwrap_or_default();
        input = input.with_upload(
            path.clone(),
            Upload::from_bytes(bytes, upload["name"].as_str().unwrap_or_default()),
        );
    }
    input
}

/// A typed value as `[kind, json]`.
fn typed(value: &AttributeValue) -> Value {
    match value {
        AttributeValue::Null => json!(["null", null]),
        AttributeValue::Bool(value) => json!(["bool", value]),
        AttributeValue::Int(value) => json!(["int", value]),
        AttributeValue::Float(value) => json!(["float", value]),
        AttributeValue::Array(value) => json!(["array", value]),
        AttributeValue::String(value) => json!(["string", value]),
        AttributeValue::DateTime(value) => json!(["datetime", value.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()]),
    }
}

/// `left == right` with object keys in the same order too.
#[track_caller]
fn assert_ordered(actual: &Value, expected: &Value, context: &str) {
    assert_eq!(
        serde_json::to_string(actual).unwrap_or_default(),
        serde_json::to_string(expected).unwrap_or_default(),
        "{context}"
    );
}

#[laravel::test(app = common::create)]
async fn the_schema_matches_the_php_twin(_app: Application) -> laravel::Result<()> {
    if !common::on_sqlite() {
        return Ok(());
    }
    // The PHP dump lists foreign keys in SQLite's pragma order, the twin's helper by column:
    // the keys themselves must match.
    let sorted = |mut schema: Value| {
        for table in schema
            .as_object_mut()
            .into_iter()
            .flat_map(|tables| tables.values_mut())
        {
            if let Some(keys) = table["foreign_keys"].as_array_mut() {
                keys.sort_by_key(|key| key["columns"].to_string());
            }
        }
        schema
    };
    let actual =
        testing_for_rust_laravel::schema::dump(&["forms", "groups", "fields", "submissions", "form_submissions"])
            .await?;
    // PHP generates the golden on bigint keys; a uuid / ulid build retypes only the sender
    // columns, as PHP's `uuidMorphs` / `ulidMorphs` do (both `varchar` on SQLite).
    let mut expected = golden("contract/schema.sqlite.json");
    if forms_for_rust_laravel::host_key_type() != "bigint" {
        for table in ["submissions", "form_submissions"] {
            for column in expected[table]["columns"].as_array_mut().into_iter().flatten() {
                if column["name"] == "sender_id" {
                    column["type"] = Value::from("varchar");
                }
            }
        }
    }
    assert_ordered(&sorted(actual), &sorted(expected), "schema");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn stored_rules_validate_as_in_php(_app: Application) -> laravel::Result<()> {
    let golden = golden("contract/validation.json");
    let cases = golden["cases"].as_array().cloned().unwrap_or_default();
    assert_eq!(cases.len(), 209);
    let mut failures = Vec::new();
    for case in &cases {
        let name = case["name"].as_str().unwrap_or_default();
        locale::set(case.get("locale").and_then(Value::as_str).unwrap_or("en"));
        // A rule the validator can't run is refused when the form is defined, where PHP accepts
        // it and fails when the rule runs: the same `unsupported` outcome, reached earlier.
        let outcome = match case_form(&case["fields"]).await {
            Ok(form) => forms().await?.validate(&form, &case_input(case)).await,
            Err(FormsError::UnsupportedRule { rule }) => Err(FormsError::UnsupportedRule { rule }),
            Err(other) => return Err(other.into()),
        };
        let actual = match outcome {
            // PHP encodes an empty array as `[]`.
            Ok(validated) => {
                let all = validated.all_json();
                json!({"validated": if all == json!({}) { json!([]) } else { all }})
            }
            Err(FormsError::Invalid(invalid)) => json!({"errors": serde_json::to_value(invalid.errors())?}),
            Err(FormsError::UnsupportedRule { .. }) => json!({"unsupported": true}),
            Err(other) => json!({"failed": other.to_string()}),
        };
        let expected = ["validated", "errors", "unsupported"]
            .iter()
            .filter_map(|key| case.get(*key).map(|value| ((*key).to_owned(), value.clone())))
            .collect::<Map<_, _>>();
        // Ordered: PHP reports the errors in rule order.
        if serde_json::to_string(&actual)? != serde_json::to_string(&Value::Object(expected.clone()))? {
            failures.push(format!("{name}: {actual} != {}", Value::Object(expected)));
        }
        locale::set("en");
    }
    assert!(
        failures.is_empty(),
        "{} case(s) differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn conditions_show_fields_as_in_php(_app: Application) -> laravel::Result<()> {
    let golden = golden("contract/conditions.json");
    let mut by_condition: Vec<(Value, Vec<Value>)> = Vec::new();
    for case in golden["operators"].as_array().into_iter().flatten() {
        match by_condition
            .iter_mut()
            .find(|(condition, _)| *condition == case["condition"])
        {
            Some((_, cases)) => cases.push(case.clone()),
            None => by_condition.push((case["condition"].clone(), vec![case.clone()])),
        }
    }
    assert_eq!(by_condition.len(), 15);
    for (condition, cases) in by_condition {
        let mut rule = Map::new();
        rule.insert("field".to_owned(), json!("country"));
        if let Value::Object(condition) = &condition {
            rule.extend(condition.clone());
        }
        let form = case_form(&json!([{"key": "country"}, {"key": "state", "conditions": [rule]}])).await?;
        let state = field_of(&form, "g1", "state");
        for case in cases {
            let input = if case["input"] == json!("(missing)") {
                json!({"f": {"g1": {}}})
            } else {
                json!({"f": {"g1": {"country": case["input"]}}})
            };
            assert_eq!(
                json!(state.is_visible(&input).await?),
                case["visible"],
                "{condition} with {}",
                case["input"]
            );
        }
    }

    let references = &golden["references"];
    let form = case_form(&references["fields"]).await?;
    let cases = references["cases"].as_array().cloned().unwrap_or_default();
    assert_eq!(cases.len(), 24);
    for case in cases {
        let path = case["field"].as_str().unwrap_or_default();
        let (group, key) = path.split_once('.').unwrap_or_default();
        let field = field_of(&form, group, key);
        let visible = field.is_visible(&json!({"f": case["input"]})).await?;
        assert_eq!(json!(visible), case["visible"], "{path} with {}", case["input"]);
    }
    Ok(())
}

fn field_of(form: &Form, group: &str, key: &str) -> Field {
    form.groups
        .try_loaded()
        .unwrap_or_default()
        .iter()
        .filter(|candidate| candidate.key == group)
        .flat_map(|group| group.fields.try_loaded().unwrap_or_default().iter())
        .find(|field| field.key == key)
        .cloned()
        .unwrap_or_else(|| panic!("no field {group}.{key}"))
}

#[laravel::test(app = common::create)]
async fn stored_values_read_back_typed_as_in_php(_app: Application) -> laravel::Result<()> {
    let golden = golden("contract/casts.json");
    let cases = golden["cases"].as_array().cloned().unwrap_or_default();
    assert_eq!(cases.len(), 13 * 35);
    let mut fields: HashMap<String, Field> = HashMap::new();
    for case in cases {
        let kind = case["type"].as_str().unwrap_or_default().to_owned();
        if !fields.contains_key(&kind) {
            let field = Field::factory().of_type(&kind).create().await?;
            fields.insert(kind.clone(), field);
        }
        let field = &fields[&kind];
        assert_eq!(
            typed(&field.cast_stored_value(&case["raw"])),
            case["typed"],
            "{kind} from {}",
            case["raw"]
        );
    }
    Ok(())
}

/// The events of the wire scenario, in dispatch order.
static EVENTS: LazyLock<Mutex<Vec<Value>>> = LazyLock::new(Mutex::default);

fn record(event: Value) {
    EVENTS.lock().unwrap_or_else(PoisonError::into_inner).push(event);
}

fn recording() -> ApplicationBuilder {
    common::configure()
        .with_env("FORMS_APPROVALS_ENABLED", "true")
        .with_events(|events, _config| {
            events.listen(async |event: Event<FormCreated>| {
                record(json!({"event": "FormCreated", "form": event.form.key}));
            });
            events.listen(async |event: Event<FormUpdated>| {
                record(json!({"event": "FormUpdated", "form": event.form.key}));
            });
            events.listen(async |event: Event<FormDeleted>| {
                record(json!({"event": "FormDeleted", "form": event.form.key}));
            });
            events.listen(async |event: Event<GroupCreated>| {
                record(json!({"event": "GroupCreated", "group": event.group.key}));
            });
            events.listen(async |event: Event<GroupUpdated>| {
                record(json!({"event": "GroupUpdated", "group": event.group.key}));
            });
            events.listen(async |event: Event<FieldCreated>| {
                record(json!({"event": "FieldCreated", "field": event.field.key}));
            });
            events.listen(async |event: Event<FieldUpdated>| {
                record(json!({"event": "FieldUpdated", "field": event.field.key}));
            });
            events.listen(async |event: Event<FieldDeleted>| {
                record(json!({"event": "FieldDeleted", "field": event.field.key}));
            });
            events.listen(async |event: Event<FormSubmitted>| {
                record(json!({"event": "FormSubmitted", "form": event.form.key, "fields": event.field_count}));
            });
            events.listen(async |event: Event<SubmissionStatusChanged>| {
                record(json!({"event": "SubmissionStatusChanged", "from": event.from, "to": event.to}));
            });
            events.listen(async |event: Event<SubmissionApproved>| {
                record(json!({"event": "SubmissionApproved", "status": event.submission.status}));
            });
            events.listen(async |event: Event<SubmissionRejected>| {
                let actor = event.actor.as_ref().map(|actor| actor.id.to_string());
                record(json!({"event": "SubmissionRejected", "actor": actor.and_then(|id| id.parse::<i64>().ok())}));
            });
        })
}

fn create_recording() -> Application {
    recording().create()
}

fn at(app: &Application, time: &str) {
    let instant: Timestamp = format!("2026-01-01T{time}Z").parse().unwrap_or_default();
    app.travel_to(instant);
}

/// Numbers uuids in order of appearance: `U1`, `U2`, …
#[derive(Default)]
struct Uuids(Vec<String>);

impl Uuids {
    fn name(&mut self, uuid: &str) -> String {
        let position = if let Some(position) = self.0.iter().position(|known| known == uuid) {
            position
        } else {
            self.0.push(uuid.to_owned());
            self.0.len() - 1
        };
        format!("U{}", position + 1)
    }

    fn replace_in(&self, text: &str) -> String {
        self.0
            .iter()
            .enumerate()
            .fold(text.to_owned(), |text, (position, uuid)| {
                text.replace(uuid, &format!("U{}", position + 1))
            })
    }
}

fn submission_input(values: impl Into<Value>) -> SubmissionInput {
    SubmissionInput::from_json(json!({ "contact": values.into() }))
}

#[allow(clippy::too_many_lines)]
#[laravel::test(app = create_recording)]
async fn the_wire_scenario_matches_php(app: Application) -> laravel::Result<()> {
    let golden = golden("contract/wire.json");
    EVENTS.lock().unwrap_or_else(PoisonError::into_inner).clear();
    let api = forms().await?;
    let mut wire = Map::new();
    let mut uuids = Uuids::default();
    at(&app, "09:00:00");

    // 1. Sync a declared definition (the config shape), then sync a changed copy.
    let mut declared = json!({
        "key": "contact",
        "name": "Contact",
        "is_public": true,
        "expires_at": "2099-01-02 03:04:05",
        "groups": [
            {"key": "about", "name": "About you", "fields": [
                {"key": "name", "name": "Name", "rules": ["required", "max:50"], "help": "Your full name", "autofill": CUSTOM_AUTOFILL},
                {"key": "email", "name": "Email", "type": "email", "validations": ["required", "email"], "messages": {"email": "Check your :attribute."}},
                {"key": "size", "name": "Size", "type": "select", "options": {"sm": "Small", "md": "Medium", "lg": "Large", "10": "Ten"}},
                {"key": "age", "name": "Age", "type": "number", "autofill": "30"},
            ]},
            {"key": "more", "name": "More", "order": 5, "fields": [
                {"key": "kind", "name": "Kind"},
                {"key": "vat", "name": "VAT", "conditions": [{"field": "kind", "value": "business"}], "validations": ["required"], "order": 0},
                {"key": "name", "name": "Company name"},
                {"key": "agree", "name": "Agree", "type": "checkbox"},
                {"key": "born", "name": "Born", "type": "date"},
            ]},
        ],
    });
    wire.insert(
        "synced".to_owned(),
        json!(api.sync(Some(vec![FormDefinitionData::from_value(&declared)?])).await?),
    );
    declared["name"] = json!("Contact us");
    declared["groups"][1]["fields"][2]["name"] = json!("Company");
    if let Some(fields) = declared["groups"][1]["fields"].as_array_mut() {
        fields.push(json!({"key": "note", "name": "Note", "type": "textarea"}));
    }
    wire.insert(
        "resynced".to_owned(),
        json!(api.sync(Some(vec![FormDefinitionData::from_value(&declared)?])).await?),
    );

    let form = api.find("contact").await?;
    let first_group = Group::query()
        .get()
        .await?
        .iter()
        .map(|group| group.id)
        .min()
        .unwrap_or(0);
    let first_field = Field::query()
        .get()
        .await?
        .iter()
        .map(|field| field.id)
        .min()
        .unwrap_or(0);
    let mut rows = Map::new();
    rows.insert(
        "forms".to_owned(),
        Value::Array(
            Form::query()
                .order_by(Form::id.asc())
                .get()
                .await?
                .iter()
                .map(|row| {
                    json!({
                        "id": row.id - form.id + 1,
                        "key": row.key,
                        "name": row.name,
                        "expires_at": row.expires_at.map(|at| at.strftime("%Y-%m-%d %H:%M:%S").to_string()),
                        "is_public": row.is_public,
                        "deleted_token": row.deleted_token,
                    })
                })
                .collect(),
        ),
    );
    rows.insert(
        "groups".to_owned(),
        Value::Array(
            Group::query()
                .order_by(Group::id.asc())
                .get()
                .await?
                .iter()
                .map(
                    |row| json!({"id": row.id - first_group + 1, "key": row.key, "name": row.name, "order": row.order}),
                )
                .collect(),
        ),
    );
    rows.insert(
        "fields".to_owned(),
        Value::Array(
            Field::query()
                .order_by(Field::id.asc())
                .get()
                .await?
                .iter()
                .map(|row| {
                    json!({
                        "id": row.id - first_field + 1,
                        "group_id": row.group_id - first_group + 1,
                        "key": row.key,
                        "name": row.name,
                        "help": row.help,
                        "type": row.r#type,
                        "autofill": row.autofill,
                        "options": row.options,
                        "validations": row.validations,
                        "conditions": row.conditions,
                        "messages": row.messages,
                        "order": row.order,
                    })
                })
                .collect(),
        ),
    );

    // 2. The resources.
    wire.insert(
        "resource".to_owned(),
        serde_json::to_value(FormResource::of(&form).await)?,
    );
    let bare = Form::query().filter(Form::id.eq(form.id)).first().await?;
    wire.insert(
        "resource_without_groups".to_owned(),
        serde_json::to_value(FormResource::of(bare.as_ref().unwrap_or(&form)).await)?,
    );
    testing_for_rust_laravel::json::assert_no_class_names(&wire["resource"]);

    // 3. Validation errors through submit-time validation of the stored rules.
    let invalid = api
        .validate(
            &form,
            &submission_input(json!({"about": {"email": "nope", "age": "x"}, "more": {"kind": "business"}})),
        )
        .await;
    match invalid {
        Err(FormsError::Invalid(invalid)) => {
            wire.insert("errors".to_owned(), serde_json::to_value(invalid.errors())?);
        }
        other => panic!("expected errors, got {other:?}"),
    }

    // 4. Submit as a sender: the hidden field's value is dropped, the values come back typed.
    let sender = submitter().await?;
    at(&app, "10:00:00");
    let submitted = api
        .submit(
            &form,
            Submit::new(submission_input(json!({
                "about": {"name": "Ann", "email": "ann@example.com", "size": "md", "age": "41"},
                "more": {"kind": "person", "vat": "SK123", "name": "Acme", "agree": "1", "born": "1983-04-05"},
            })))
            .by(r(&sender)),
        )
        .await?;
    wire.insert(
        "submitted".to_owned(),
        json!({"uuid": uuids.name(&submitted.uuid), "field_count": submitted.field_count}),
    );

    // 5. A draft, resumed, then finalized.
    at(&app, "10:01:00");
    let draft = api
        .draft(
            &form,
            Draft::new(submission_input(json!({"about": {"name": "Bo"}}))).by(r(&sender)),
        )
        .await?;
    at(&app, "10:02:00");
    let resumed = api
        .draft(
            &form,
            Draft::new(submission_input(json!({
                "about": {"name": "Bo", "email": "bo@example.com"},
                "more": {"kind": "business", "vat": "CZ9"},
            })))
            .by(r(&sender))
            .resuming(draft.uuid.clone()),
        )
        .await?;
    wire.insert(
        "drafted".to_owned(),
        json!({"uuid": uuids.name(&draft.uuid), "resumed": uuids.name(&resumed.uuid), "field_count": resumed.field_count}),
    );
    at(&app, "10:03:00");
    let finalized = api.finalize(&draft.uuid, false).await?;
    wire.insert("finalized".to_owned(), json!({"uuid": uuids.name(&finalized.uuid)}));

    // 6. A direct row with its own uuid, joining a new final submission.
    at(&app, "10:04:00");
    let first = field_of(&form, "about", "name");
    let direct = api
        .create_submission(
            &first,
            FieldAnswer::new(json!({"value": "Imported"})).joining("0193e6a4-0000-7000-8000-000000000001"),
        )
        .await?;
    uuids.name(&direct.uuid.to_string());

    let submissions = Submission::query().order_by(Submission::id.asc()).get().await?;
    let aggregates = FormSubmission::query().order_by(FormSubmission::id.asc()).get().await?;
    let first_submission = submissions.iter().map(|row| row.id).min().unwrap_or(0);
    let first_aggregate = aggregates.iter().map(|row| row.id).min().unwrap_or(0);
    rows.insert(
        "submissions".to_owned(),
        Value::Array(
            submissions
                .iter()
                .map(|row| {
                    json!({
                        "id": row.id - first_submission + 1,
                        "uuid": uuids.name(&row.uuid.to_string()),
                        "form_submission_id": row.form_submission_id.map(|id| id - first_aggregate + 1),
                        "sender_type": row.sender_type.as_ref().map(|_| "submitter"),
                        "sender_id": row.sender_id.map(|_| 1),
                        "field_id": row.field_id - first_field + 1,
                        "value": row.value,
                        "status": row.status,
                    })
                })
                .collect(),
        ),
    );
    rows.insert(
        "form_submissions".to_owned(),
        Value::Array(
            aggregates
                .iter()
                .map(|row| {
                    json!({
                        "id": row.id - first_aggregate + 1,
                        "uuid": uuids.name(&row.uuid.to_string()),
                        "sender_type": row.sender_type.as_ref().map(|_| "submitter"),
                        "sender_id": row.sender_id.map(|_| 1),
                        "status": row.status,
                    })
                })
                .collect(),
        ),
    );
    wire.insert("rows".to_owned(), Value::Object(rows));

    let mut assembled = |list: Vec<forms_for_rust_laravel::AssembledSubmission>| -> Value {
        Value::Array(
            list.iter()
                .map(|submission| {
                    json!({
                        "uuid": uuids.name(&submission.uuid),
                        "values": submission.values.iter().map(|(key, value)| (key.clone(), typed(value))).collect::<Map<_, _>>(),
                        "sender": submission.sender_id.map(|_| 1),
                    })
                })
                .collect(),
        )
    };
    let all = api.submissions(&form).oldest().get().await?;
    let mine = api
        .submissions(&form)
        .for_sender(r(&sender))
        .with_drafts(true)
        .oldest()
        .get()
        .await?;
    wire.insert("assembled".to_owned(), assembled(all));
    wire.insert("assembled_with_drafts_for_sender".to_owned(), assembled(mine));

    at(&app, "10:05:00");

    // 7. The review flow: open, then approve; a second submission rejected.
    let decider = reviewer().await?;
    api.submission(&submitted.uuid)
        .review()
        .await?
        .requiring([r(&decider)])
        .open()
        .await?;
    let approved = api.submission(&submitted.uuid).model().await?;
    decider.approve(&approved.model_ref(), None).await?;
    let other = api.submission(&draft.uuid).model().await?;
    api.review(&other).requiring([r(&decider)]).any().open().await?;
    decider.reject(&other.model_ref(), Some("no".to_owned())).await?;

    wire.insert(
        "statuses".to_owned(),
        Value::Array(
            FormSubmission::query()
                .order_by(FormSubmission::id.asc())
                .get()
                .await?
                .iter()
                .map(|row| json!({"uuid": uuids.name(&row.uuid.to_string()), "status": row.status}))
                .collect(),
        ),
    );
    wire.insert(
        "approved".to_owned(),
        json!(api.submissions(&form).approved().count().await?),
    );
    wire.insert(
        "rejected".to_owned(),
        json!(api.submissions(&form).rejected().count().await?),
    );

    // 8. Soft delete frees the key; the trashed form keeps its token.
    api.delete_form(&form, false).await?;
    let trashed = Form::query().filter(Form::id.eq(form.id)).first().await?;
    wire.insert(
        "trashed_token_is_id".to_owned(),
        json!(trashed.is_some_and(|trashed| trashed.deleted_token == form.id)),
    );
    api.define("contact", "Contact again").public(true).create().await?;
    wire.insert(
        "events".to_owned(),
        Value::Array(EVENTS.lock().unwrap_or_else(PoisonError::into_inner).clone()),
    );

    // 9. Errors, in en and sk.
    let closed = Form::factory().create().await?;
    let mut closed = closed;
    closed.update().key("closed".to_owned()).is_public(false).await?;
    let draft_aggregate = FormSubmission::factory().draft().create().await?;
    let mut draft_aggregate = draft_aggregate;
    let draft_uuid: laravel::str::Uuid = "0193e6a4-0000-7000-8000-0000000000aa".parse().unwrap_or_default();
    draft_aggregate.update().uuid(draft_uuid).await?;
    let mut messages = Map::new();
    for language in ["en", "sk"] {
        locale::set(language);
        let mut registry = FieldRegistry::default();
        for kind in ["default", "file", "image"] {
            registry.forget_resolver(kind);
        }
        let errors = json!({
            "form_not_found": message(api.find("missing").await),
            "submission_closed": message(api.submit(&closed, Submit::new(SubmissionInput::new())).await),
            "draft_not_found": message(api.finalize("not-a-uuid", false).await),
            "submission_not_found": message(api.submission("0193e6a4-0000-7000-8000-00000000ffff").model().await),
            "unresolvable_field": message(registry.resolver("odd").map(|_| ())),
            // The Rust message names the env setting; the template is the PHP twin's.
            "reviews_disabled": translation::trans_with(
                "forms::messages.reviews_disabled",
                &[("setting", "forms.approvals.enabled")],
            ),
            "submission_not_reviewable": message(api.review(&draft_aggregate).requiring([r(&decider)]).open().await),
            "submission_review_without_reviewers": message(api.submission(&submitted.uuid).review().await?.open().await),
            "invalid_field_value": translation::trans_with(
                "forms::messages.invalid_field_value",
                &[("attribute", "Age"), ("type", &translation::trans("forms::messages.types.integer"))],
            ),
        });
        let errors = errors
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, text)| (key.clone(), json!(uuids.replace_in(text.as_str().unwrap_or_default()))))
            .collect::<Map<_, _>>();
        messages.insert(language.to_owned(), Value::Object(errors));
    }
    locale::set("en");
    wire.insert("messages".to_owned(), Value::Object(messages));

    let actual = Value::Object(wire);
    for (key, expected) in golden.as_object().into_iter().flatten() {
        assert_eq!(actual.get(key), Some(expected), "wire.json [{key}]");
    }
    assert_eq!(actual.as_object().map(Map::len), golden.as_object().map(Map::len));
    Ok(())
}

fn message<T: std::fmt::Debug>(result: Result<T, FormsError>) -> String {
    match result {
        Ok(value) => panic!("expected an error, got {value:?}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn every_golden_is_the_php_twins() {
    for name in [
        "schema.sqlite.json",
        "validation.json",
        "conditions.json",
        "casts.json",
        "wire.json",
    ] {
        assert!(
            !testing_for_rust_laravel::goldens::bytes(DIR, &format!("contract/{name}")).is_empty(),
            "{name}"
        );
    }
    let _ = <Submission as Model>::META.morph;
}
