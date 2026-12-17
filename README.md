<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/forms-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=forms-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/forms-for-rust-laravel/main/art/hero.png" alt="Forms for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/forms-for-rust-laravel"><img src="https://img.shields.io/crates/v/forms-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/forms-for-rust-laravel"><img src="https://img.shields.io/docsrs/forms-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/forms-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/forms-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/forms-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/forms-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=forms-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Forms for Rust Laravel

Define multi-step forms (groups and fields) in your database, validate input against each
field's stored Laravel rules, and store submissions you read back as typed answers. Drafts,
uploads through the media library and approval reviews included. The Rust twin of
`forms-for-laravel`: same tables, same rules, same messages, same JSON.

## Installation

Requires Rust 1.99 and Laravel Rust 0.4.

```bash
cargo add forms-for-rust-laravel
cargo add media-library-for-rust-laravel
cargo add approvals-for-rust-laravel    # submission reviews (FORMS_APPROVALS_ENABLED)
```

Your app adds the media library provider (and the approvals one when reviews are on) before the
forms one. `AttributeValue`, `AttributeType`, `ModelRef`, `RefKey`, `async_trait` and the enums'
`Helpers` are re-exported at the crate root. The crate's `sqlite`, `postgres` and `mysql` features
are for its standalone builds, tests and docs.rs only: your app's own `laravel-rust` driver feature
(`database-postgres`, `database-mysql` or `database-sqlite`) completes the build. Senders keyed by
UUID or ULID (`FORMS_KEY_TYPE`) enable a feature in `Cargo.toml`:

```toml
forms-for-rust-laravel = { version = "0.1", features = ["uuid-keys"] } # or "ulid-keys"
```

Register it next to the media library, which stores the uploads (and the approvals provider when
reviews are on):

```rust
builder.with_providers(|providers| {
    providers.add(MediaLibraryServiceProvider::default().model::<Submission>());
    // Only with FORMS_APPROVALS_ENABLED=true (submission reviews)
    providers.add(ApprovalsServiceProvider::new().approver::<User>().approvable::<FormSubmission>());
    providers.add(FormsServiceProvider::new());
})
```

## Usage

Define a form once, with its groups (steps) and fields:

```rust
use forms_for_rust_laravel::{HasForms, SubmissionInput, Submit, forms};
use serde_json::Map;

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
```

Validate and store a submission. Input arrives keyed by `form.group.field`
(`contact.details.name`):

```rust
let input = SubmissionInput::for_form("contact", [
    ("details.name", "Jane"),
    ("details.email", "jane@example.com"),
    ("message.body", "Hello!"),
]);
api.validate(&form, &input).await?;               // FormsError::Invalid with the messages

let result = api.submit(&form, Submit::new(input).by(user.as_sender())).await?;
result.uuid;                                        // the submission's reference id
```

Read the answers back, one keyed set per submission:

```rust
let answers = api.submissions(&form).latest().get().await?;

answers[0].values["email"];   // AttributeValue::String("jane@example.com")
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/forms-for-rust-laravel](https://roundly-consulting.com/open-source/docs/forms-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=forms-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=forms-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=forms-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
