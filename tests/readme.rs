//! The README's usage example, run as written.

mod common;

use attributes_for_rust_laravel::AttributeValue;
use common::submitter;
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
    let input = api.validate(&form, &input).await?;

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
