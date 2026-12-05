# Changelog

All notable changes to `forms-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

### Added

- Forms, groups and fields defined with builders or synced from `FORMS_DEFINITIONS`
  (`laravel forms:sync`), updated by key, soft-deleted with their keys freed, and restored.
- Validation of each field's stored Laravel rules and custom messages, conditional fields, and
  the field-type check, with the PHP twin's messages in English and Slovak.
- Final submissions, drafts resumed and finalized, direct field answers, the submissions query and
  typed answers read back through the attributes type system; whole submissions soft-deleted,
  restored or deleted for good with their uploads.
- Uploads stored with the media library, private by default and served by signed URLs.
- Reviews through the approvals engine, with the submission status following the round.
- The `forms()` helper, `FormsManager`, the recording `FormsFake`, the `HasForms` host trait,
  resolvers and autofills registered on the provider, events and JSON resources.
