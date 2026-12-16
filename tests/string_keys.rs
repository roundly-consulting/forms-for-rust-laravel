//! Senders keyed by UUID or ULID (`FORMS_KEY_TYPE=uuid|ulid`), built with the `uuid-keys` /
//! `ulid-keys` feature: `cargo test --features sqlite,uuid-keys --test string_keys`. The PHP
//! twin's string-keyed `forms.key_type`. The rest of the suite runs on these builds too, with the
//! fixture sender keyed the same way.

#![cfg(any(feature = "uuid-keys", feature = "ulid-keys"))]

mod common;

use common::{input, r, submitter};
use forms_for_rust_laravel::{
    Draft, FormSubmission, FormsError, HasForms, ModelRef, RefKey, Submission, Submit, forms, host_key_type,
};
use laravel::db::{self, col};
use laravel::testing::prelude::*;
use serde_json::json;

fn ann() -> forms_for_rust_laravel::SubmissionInput {
    input(json!({"contact": {"about": {"name": "Ann", "email": "ann@example.com", "age": "41"}}}))
}

#[laravel::test(app = common::create)]
async fn string_keyed_senders_submit_draft_and_query(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let who = r(&sender);
    assert!(matches!(who.id, RefKey::String(_)));

    let api = forms().await?;
    let result = api.submit(&form, Submit::new(ann()).by(who.clone())).await?;
    let aggregate = api.find_submission(&result.uuid).await?;
    assert_eq!(aggregate.sender_id, Some(sender.id));
    assert_eq!(aggregate.sender(), Some(who.clone()));
    assert_eq!(api.submission(&result.uuid).get().await?.sender_id, Some(sender.id));
    // The stored text is the key's canonical spelling (lower case, UUID and ULID alike).
    let stored: Vec<String> = db::table("submissions")
        .select(["sender_id"])
        .distinct()
        .pluck("sender_id")
        .await?;
    assert_eq!(stored, vec![sender.id.to_string()]);

    // A draft resumes only for the same sender, by its stored key.
    let draft = api.draft(&form, Draft::new(ann()).by(who.clone())).await?;
    let resumed = api
        .draft(&form, Draft::new(ann()).by(who.clone()).resuming(draft.uuid.clone()))
        .await?;
    assert_eq!(resumed.uuid, draft.uuid);
    let stranger = submitter().await?;
    let refused = api
        .draft(&form, Draft::new(ann()).by(r(&stranger)).resuming(draft.uuid.clone()))
        .await;
    assert!(refused.is_err(), "{refused:?}");

    assert_eq!(sender.form_submissions().count().await?, 6);
    assert_eq!(
        api.submissions(&form)
            .for_sender(who.clone())
            .with_drafts(true)
            .count()
            .await?,
        2
    );
    assert_eq!(
        FormSubmission::query()
            .filter(col("sender_id").eq(sender.id))
            .count()
            .await?,
        2
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn keys_this_build_does_not_store_are_refused(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let sender = submitter().await?;
    let id = sender.id.to_string();
    // Another case of a UUID; a ULID reads in either case, so only a mixed one is refused.
    let recased = if host_key_type() == "uuid" {
        id.to_uppercase()
    } else {
        format!("{}{}", id[..13].to_uppercase(), id[13..].to_lowercase())
    };
    let expected = if host_key_type() == "uuid" { "UUID" } else { "ULID" };
    let api = forms().await?;
    for other in [
        ModelRef::new("submitter", 5_i64),
        ModelRef::new("submitter", "5"),
        ModelRef::new("submitter", recased),
        ModelRef::new("submitter", format!(" {id}")),
    ] {
        let error = api
            .submit(&form, Submit::new(ann()).by(other.clone()))
            .await
            .unwrap_err();
        assert!(matches!(error, FormsError::UnsupportedKey(_)), "{error:?}");
        assert!(
            error.to_string().starts_with(&format!("Only {expected} model keys")),
            "{error}"
        );
        assert_eq!(
            Submission::query().filter(Submission::sent_by(&other)).count().await?,
            0
        );
    }
    assert_eq!(Submission::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn a_key_type_other_than_the_build_stores_stops_the_boot() {
    for other in ["bigint", "", if host_key_type() == "uuid" { "ulid" } else { "uuid" }] {
        let error = common::configure()
            .with_env("FORMS_KEY_TYPE", other)
            .create()
            .boot()
            .await
            .err()
            .map_or_default(|error| error.to_string());
        assert!(error.contains("forms.key_type"), "{other}: {error}");
        assert!(error.contains(host_key_type()), "{other}: {error}");
    }
    // Any case, as PHP reads it.
    let upper = common::configure()
        .with_env("FORMS_KEY_TYPE", host_key_type().to_uppercase())
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    assert_eq!(upper, "");
}

/// Q28: a ULID sender key is stored lower case, as PHP's `HasUlids` writes it, so rows PHP wrote
/// match; the key reads in either case (never mixed) and names the same sender.
#[cfg(feature = "ulid-keys")]
#[laravel::test(app = common::create)]
async fn ulid_sender_keys_are_stored_and_matched_lower_case(_app: Application) -> laravel::Result<()> {
    let form = common::contact().await?;
    let id = submitter().await?.id.to_string();
    let upper = ModelRef::new("submitter", id.to_uppercase());
    let lower = ModelRef::new("submitter", id.to_lowercase());
    let api = forms().await?;
    let result = api.submit(&form, Submit::new(ann()).by(upper.clone())).await?;
    let stored: Vec<String> = db::table("submissions")
        .select(["sender_id"])
        .distinct()
        .pluck("sender_id")
        .await?;
    assert_eq!(stored, vec![id.to_lowercase()]);
    assert_eq!(api.find_submission(&result.uuid).await?.sender(), Some(lower.clone()));
    let rows = Submission::query().count().await?;
    assert!(rows > 0);
    for spelling in [&upper, &lower] {
        assert_eq!(
            Submission::query()
                .filter(Submission::sent_by(spelling))
                .count()
                .await?,
            rows,
            "{}",
            spelling.id
        );
    }
    Ok(())
}
