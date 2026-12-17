# Changelog

All notable changes to `forms-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`) and the 0.2 roundly crates.
- **Breaking:** with `ulid-keys`, `HostKey` is `laravel::str::Ulid` (lower case, as PHP's `HasUlids` stores
  it) instead of the toolkit's removed `LowerUlid`. Sender keys still read in one case only; a mixed-case
  spelling names no sender.

## 0.1.0 - 2026-12-16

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
- `AttributeType`, `AttributeValue`, `ModelRef`, `RefKey`, `async_trait` and the enums' `Helpers`
  are re-exported at the crate root, so hosts don't add the attributes, toolkit or enums crates.
- CI runs the doctests.
- UUID and ULID sender keys, PHP's `forms.key_type`, as the `uuid-keys` / `ulid-keys` build
  features (`HostKey`); `FORMS_KEY_TYPE` must name the type the build stores, or the boot stops.
  CI runs both builds on SQLite and PostgreSQL.

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`. approvals'
  `GivesApprovals` now requires the toolkit's `SoftDeletable`: a reviewer model adds
  `impl SoftDeletable for Reviewer {}`.
- With `ulid-keys`, `HostKey` is the toolkit's `LowerUlid`: `sender_id` is bound and stored lower case, as
  PHP's `HasUlids` writes it, so rows the PHP twin wrote match on PostgreSQL and SQLite. A sender key reads in
  either case (upper was the only one accepted; lower case was refused) and names the same sender; mixed case
  is still refused (breaking for code that relied on the upper-case spelling being stored).
- Dates are read by attributes-for-rust-laravel's Carbon-compatible reader (exponent numbers
  included); the local copy is gone.

### Fixed

- The `timezone` rule's `ALL` group and the continent groups (`EUROPE`, `AMERICA`, …) check PHP's own
  `DateTimeZone::listIdentifiers(ALL)` list (the toolkit's `timezone::is_valid`), as Laravel's validator does:
  backward-compatible links (`US/Eastern`, `Europe/Kiev`, `Etc/UTC`, `GMT`) are refused. `ALL_WITH_BC` still
  takes them.
- `forms()` returns an error instead of panicking outside a running application.
- Sender keys count only in their canonical form: `"05"`, `"+5"`, `" 5"` and `"-5"` are refused
  (`UnsupportedKey`) and match no row in `for_sender`.
- Date comparisons (`after`, `before`, …) read a JSON number as a Unix timestamp, as Laravel's
  `Date::parse` does (`1800000000` used to read as unparsable text).
- `mimes`/`mimetypes` sniff an SVG only by its first 512 bytes, even when byte 512 falls inside a
  multi-byte character (that cut used to scan the whole file, so a late `<svg` made it an SVG).
- The README submits the input as sent after `validate`, as the PHP README does: `validate`'s output
  holds only the fields with rules, so submitting it stored the others (and fields shown by them)
  empty.
- Deleting a form, group or field through its model (`form.delete()`) purges its submission rows
  with their uploads first, as `delete_form(…, true)` does: the database cascade fires no model
  event, so media rows and files stayed behind. A submission row's uploads now go in its
  `deleting` hook, so a delete under `model::without_events` purges them too.
- Resuming a draft (`resuming(uuid)`) or joining a submission (`joining(uuid)`) whose whole
  submission is soft-deleted answers `DraftNotFound` / `SubmissionNotFound` instead of a unique
  constraint error.
- Defining or updating a field refuses rules the validator can't run, instead of failing every
  later validation: unknown rule names (`UnsupportedRule`), `email:dns`/`email:spoof`, an unknown
  `timezone` group, and rules missing their parameters (`InvalidRule`).
