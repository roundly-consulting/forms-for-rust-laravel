//! Date comparisons (`after`, `before`, `*_or_equal`) with and without `date_format`, against the
//! outcomes Laravel's validator gives (`tests/goldens/date_comparisons.json`, recorded from PHP).

mod common;

use forms_for_rust_laravel::{Form, FormDefinitionData, FormsError, SubmissionInput, forms};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn definition(fields: &Value) -> Value {
    let fields: Vec<Value> = fields
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, rules)| json!({ "key": key, "name": key.to_uppercase(), "type": "text", "validations": rules }))
        .collect();
    json!({ "key": "f", "name": "F", "is_public": true, "groups": [{ "key": "g1", "name": "G1", "fields": fields }] })
}

async fn fresh_form(fields: &Value) -> laravel::Result<Form> {
    let api = forms().await?;
    for form in Form::query().filter(Form::key.eq("f")).get().await? {
        api.delete_form(&form, true).await?;
    }
    api.sync(Some(vec![FormDefinitionData::from_value(&definition(fields))?]))
        .await?;
    Ok(api.find("f").await?)
}

#[laravel::test(app = common::create)]
async fn date_comparisons_follow_laravel(_app: Application) -> laravel::Result<()> {
    let golden: Value = serde_json::from_str(include_str!("goldens/date_comparisons.json"))?;
    let cases = golden["cases"].as_array().cloned().unwrap_or_default();
    assert_eq!(cases.len(), 18);
    let mut differ = Vec::new();
    for case in &cases {
        let form = fresh_form(&case["fields"]).await?;
        let input = SubmissionInput::from_json(json!({ "f": { "g1": case["payload"] } }));
        let outcome = match forms().await?.validate(&form, &input).await {
            Ok(_) => "pass",
            Err(FormsError::Invalid(_)) => "fail",
            Err(other) => return Err(laravel::Error::new(500, other)),
        };
        if outcome != case["php"] {
            differ.push(format!("{}: {outcome} (PHP {})", case["name"], case["php"]));
        }
    }
    assert!(differ.is_empty(), "{differ:?}");
    Ok(())
}
