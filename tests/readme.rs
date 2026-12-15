//! The README's usage example, run as written.

mod common;

use common::submitter;
use forms_for_rust_laravel::AttributeValue;
use forms_for_rust_laravel::{FormsError, HasForms, SubmissionInput, Submit, forms};
use laravel::testing::prelude::*;
use serde_json::Map;

#[laravel::test(app = common::create)]
async fn the_readme_example_works(_app: Application) -> laravel::Result<()> {
    let user = submitter().await?;

    let api = forms().await?;
    let form = api
        .define("contact", "Contact us")
        .public(true)
        .group("details", "Your details", |group| {
            group.field("name", "Name").rules(["required", "string"], Map::new());
            group.field("email", "Email").email().required();
        })
        .group("message", "Message", |group| {
            group.field("body", "Message").textarea().required();
        })
        .create()
        .await?;

    let input = SubmissionInput::for_form(
        "contact",
        [
            ("details.name", "Jane"),
            ("details.email", "jane@example.com"),
            ("message.body", "Hello!"),
        ],
    );
    api.validate(&form, &input).await?;

    let result = api.submit(&form, Submit::new(input).by(user.as_sender())).await?;
    assert_eq!(result.field_count, 3);

    let answers = api.submissions(&form).latest().get().await?;
    assert_eq!(answers[0].uuid, result.uuid);
    assert_eq!(
        answers[0].values["email"],
        AttributeValue::String("jane@example.com".to_owned())
    );
    assert_eq!(answers[0].values["body"], AttributeValue::String("Hello!".to_owned()));
    Ok(())
}

/// The README submits the input as sent, never `validate`'s output: that holds only the fields
/// with rules, so a field without any would be stored empty.
#[test]
fn the_readme_submits_the_input_as_sent() {
    let readme = include_str!("../README.md");
    assert!(readme.contains("\napi.validate(&form, &input).await?;"));
    assert!(!readme.contains("let input = api.validate("));
    assert!(readme.contains("Submit::new(input)"));
}

#[laravel::test(app = common::create)]
async fn the_readme_validation_fails_with_the_messages(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    let form = api
        .define("contact", "Contact us")
        .public(true)
        .group("details", "Your details", |group| {
            group.field("email", "Email").email().required();
        })
        .create()
        .await?;
    let input = SubmissionInput::for_form("contact", [("details.email", "nope")]);
    match api.validate(&form, &input).await {
        Err(FormsError::Invalid(invalid)) => {
            assert_eq!(
                invalid.errors()["contact.details.email"],
                ["The Email field must be a valid email address."]
            );
        }
        other => panic!("expected the messages, got {other:?}"),
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_documented_flow_keeps_fields_without_rules(_app: Application) -> laravel::Result<()> {
    let api = forms().await?;
    let form = api
        .define("address", "Address")
        .public(true)
        .group("where", "Where", |group| {
            group.field("country", "Country");
            group.field("state", "State").required_when("country", json!("US"), "=");
        })
        .create()
        .await?;
    let input = SubmissionInput::for_form("address", [("where.country", "US"), ("where.state", "TX")]);
    // The README's flow: validate, then submit the input as sent.
    api.validate(&form, &input).await?;
    let result = api.submit(&form, Submit::new(input)).await?;

    let answers = api.submission(&result.uuid).get().await?;
    assert_eq!(answers.values["country"], AttributeValue::String("US".to_owned()));
    assert_eq!(answers.values["state"], AttributeValue::String("TX".to_owned()));
    Ok(())
}
