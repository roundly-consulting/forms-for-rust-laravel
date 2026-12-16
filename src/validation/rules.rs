//! The rules themselves (Laravel's `ValidatesAttributes`), each answering as its PHP method does.

use std::cmp::Ordering;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;
use std::sync::LazyLock;

use laravel::db::{self, Condition, col};
use regex::Regex;
use serde_json::Value;

use super::dates;
use super::files;
use super::numbers::Decimal;
use super::url;
use super::{Item, Rule, Validator};
use crate::error::FormsError;
use crate::input::Upload;
use crate::php;

static ALPHA: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\A[\pL\pM]+\z").ok());
static ALPHA_ASCII: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\A[a-zA-Z]+\z").ok());
static ALPHA_DASH: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\A[\pL\pM\pN_-]+\z").ok());
static ALPHA_DASH_ASCII: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\A[a-zA-Z0-9_-]+\z").ok());
static ALPHA_NUM: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\A[\pL\pM\pN]+\z").ok());
static ALPHA_NUM_ASCII: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\A[a-zA-Z0-9]+\z").ok());
static HEX_COLOR: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)^#(?:(?:[0-9a-f]{3}){1,2}|(?:[0-9a-f]{4}){1,2})$").ok());
static DECIMAL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[+-]?[0-9]*\.?([0-9]*)$").ok());

fn matches(regex: &LazyLock<Option<Regex>>, text: &str) -> bool {
    regex.as_ref().is_some_and(|regex| regex.is_match(text))
}

/// The most bytes of a pattern a stored `regex` rule may compile to.
const REGEX_SIZE_LIMIT: usize = 1 << 20;

/// A PCRE pattern (`/body/flags`) as a `regex` pattern; `None` when it can't be read, which
/// fails the rule as PHP's `preg_match` returning `false` does.
pub(super) fn pcre(pattern: &str) -> Option<Regex> {
    let trimmed = pattern.trim_start();
    let delimiter = trimmed.chars().next()?;
    if delimiter.is_alphanumeric() || delimiter == '\\' {
        return None;
    }
    let closing = match delimiter {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        other => other,
    };
    let rest = trimmed.get(delimiter.len_utf8()..)?;
    let end = rest.rfind(closing)?;
    let body = rest.get(..end)?;
    let modifiers = rest.get(end + closing.len_utf8()..)?;
    let mut flags = String::new();
    let mut dollar_end_only = false;
    for modifier in modifiers.chars() {
        match modifier {
            'i' | 'm' | 's' | 'x' | 'U' => flags.push(modifier),
            'u' | '\n' | ' ' | '\r' => {}
            'D' => dollar_end_only = true,
            _ => return None,
        }
    }
    let mut source = if flags.is_empty() {
        String::new()
    } else {
        format!("(?{flags})")
    };
    // Without `D` (or `m`), PCRE's `$` also matches before a final newline.
    if dollar_end_only || flags.contains('m') {
        source.push_str(body);
    } else {
        source.push_str(&pcre_dollar(body));
    }
    regex::RegexBuilder::new(&source)
        .size_limit(REGEX_SIZE_LIMIT)
        .build()
        .ok()
}

/// An unescaped `$` outside a class as PCRE's (`(?:\n?\z)`).
fn pcre_dollar(body: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    let mut in_class = false;
    for character in body.chars() {
        if escaped {
            out.push(character);
            escaped = false;
            continue;
        }
        match character {
            '\\' => {
                escaped = true;
                out.push(character);
            }
            '[' => {
                in_class = true;
                out.push(character);
            }
            ']' => {
                in_class = false;
                out.push(character);
            }
            '$' if !in_class => out.push_str(r"(?:\n?\z)"),
            other => out.push(other),
        }
    }
    out
}

/// A value as PHP's `(string)` reads it, for the string rules (a file reads its path; none here).
fn text(item: Item<'_>) -> Option<String> {
    item.value().map(php::string)
}

fn is_string(item: Item<'_>) -> bool {
    matches!(item, Item::Value(Value::String(_)))
}

fn is_string_or_numeric(item: Item<'_>) -> bool {
    matches!(item, Item::Value(Value::String(_) | Value::Number(_)))
}

fn laravel_numeric(item: Item<'_>) -> bool {
    item.value().is_some_and(php::laravel_numeric)
}

/// `validateRequired`.
pub(super) fn required(item: Item<'_>) -> bool {
    match item {
        Item::Missing | Item::Value(Value::Null) => false,
        Item::Value(Value::String(text)) => !php::trim(text).is_empty(),
        Item::Value(value @ (Value::Array(_) | Value::Object(_))) => php::count(value) > 0,
        _ => true,
    }
}

/// `in_array($value, $list, true)` over the accepted/declined lists.
fn in_strict_list(item: Item<'_>, texts: &[&str], int: i64, flag: bool) -> bool {
    match item {
        Item::Value(Value::String(text)) => texts.contains(&text.as_str()),
        Item::Value(Value::Number(number)) => number.as_i64() == Some(int) && !number.is_f64(),
        Item::Value(Value::Bool(value)) => *value == flag,
        _ => false,
    }
}

fn accepted(item: Item<'_>) -> bool {
    required(item) && in_strict_list(item, &["yes", "on", "1", "true"], 1, true)
}

fn declined(item: Item<'_>) -> bool {
    required(item) && in_strict_list(item, &["no", "off", "0", "false"], 0, false)
}

/// PHP's `===` between two input values.
fn identical(left: Item<'_>, right: Item<'_>) -> bool {
    match (left, right) {
        (Item::Value(left), Item::Value(right)) => left == right,
        (Item::File(left), Item::File(right)) => std::ptr::eq(left, right),
        (left, right) => left.is_null() && right.is_null(),
    }
}

/// An item as the JSON a PHP comparison sees (`null` when missing; a file never equals one).
fn as_value(item: Item<'_>) -> Value {
    match item {
        Item::Value(value) => value.clone(),
        Item::Missing => Value::Null,
        Item::File(upload) => serde_json::json!({ "upload": upload.name() }),
    }
}

/// `in_array($needle, $values, $strict)`.
fn in_values(needle: &Value, values: &[Value], strict: bool) -> bool {
    values.iter().any(|value| {
        if strict {
            same_type(needle, value) && php::loose_eq(needle, value)
        } else {
            php::loose_eq(needle, value)
        }
    })
}

fn same_type(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.is_f64() == right.is_f64(),
        _ => std::mem::discriminant(left) == std::mem::discriminant(right),
    }
}

/// A JSON array that PHP reads as a list (`array_is_list`).
fn is_list(value: &Value) -> bool {
    match value {
        Value::Array(_) => true,
        Value::Object(map) => map.keys().enumerate().all(|(index, key)| *key == index.to_string()),
        _ => false,
    }
}

fn keys_of(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => (0..items.len()).map(|index| index.to_string()).collect(),
        Value::Object(map) => map.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

/// `$int <=> $text` as PHP 8 compares an int with a string.
fn compare_int_text(int: i64, text: &str) -> Ordering {
    if php::is_numeric_str(text) {
        #[allow(clippy::cast_precision_loss)]
        let left = int as f64;
        php::number(&Value::String(text.to_owned()))
            .and_then(|right| left.partial_cmp(&right))
            .unwrap_or(Ordering::Equal)
    } else {
        int.to_string().as_str().cmp(text)
    }
}

/// `parseNamedParameters`: `key=value` pairs.
pub(super) fn named_parameters(parameters: &[String]) -> Vec<(String, Option<String>)> {
    let mut named: Vec<(String, Option<String>)> = Vec::new();
    for parameter in parameters {
        let (key, value) = match parameter.split_once('=') {
            Some((key, value)) => (key.to_owned(), Some(value.to_owned())),
            None => (parameter.clone(), None),
        };
        if let Some(slot) = named.iter_mut().find(|(existing, _)| *existing == key) {
            slot.1 = value;
        } else {
            named.push((key, value));
        }
    }
    named
}

/// Every rule [`Validator::run`] implements, by Laravel's studly name, with the parameters it
/// requires (`requireParameterCount`). A unit test pins the names against `run`'s arms.
const RULES: &[(&str, usize)] = &[
    ("Accepted", 0),
    ("AcceptedIf", 2),
    ("ActiveUrl", 0),
    ("After", 1),
    ("AfterOrEqual", 1),
    ("Alpha", 0),
    ("AlphaDash", 0),
    ("AlphaNum", 0),
    ("Array", 0),
    ("ArrayKeys", 1),
    ("Ascii", 0),
    ("Bail", 0),
    ("Base64", 0),
    ("Before", 1),
    ("BeforeOrEqual", 1),
    ("Between", 2),
    ("Boolean", 0),
    ("Confirmed", 0),
    ("Contains", 0),
    ("CurrentPassword", 0),
    ("Date", 0),
    ("DateEquals", 1),
    ("DateFormat", 1),
    ("Decimal", 1),
    ("Declined", 0),
    ("DeclinedIf", 2),
    ("Different", 1),
    ("Digits", 1),
    ("DigitsBetween", 2),
    ("Dimensions", 1),
    ("Distinct", 0),
    ("DoesntContain", 0),
    ("DoesntEndWith", 0),
    ("DoesntStartWith", 0),
    ("Email", 0),
    ("Encoding", 1),
    ("EndsWith", 0),
    ("Exclude", 0),
    ("ExcludeIf", 2),
    ("ExcludeUnless", 2),
    ("ExcludeWith", 1),
    ("ExcludeWithout", 1),
    ("Exists", 1),
    ("Extensions", 0),
    ("File", 0),
    ("Filled", 0),
    ("Gt", 1),
    ("Gte", 1),
    ("HexColor", 0),
    ("Image", 0),
    ("In", 0),
    ("InArray", 1),
    ("InArrayKeys", 0),
    ("Integer", 0),
    ("Ip", 0),
    ("Ipv4", 0),
    ("Ipv6", 0),
    ("Json", 0),
    ("List", 0),
    ("Lowercase", 0),
    ("Lt", 1),
    ("Lte", 1),
    ("MacAddress", 0),
    ("Max", 1),
    ("MaxDigits", 1),
    ("Mimes", 0),
    ("Mimetypes", 0),
    ("Min", 1),
    ("MinDigits", 1),
    ("Missing", 0),
    ("MissingIf", 2),
    ("MissingUnless", 2),
    ("MissingWith", 1),
    ("MissingWithAll", 1),
    ("MultipleOf", 1),
    ("NotIn", 0),
    ("NotRegex", 1),
    ("Nullable", 0),
    ("Numeric", 0),
    ("Present", 0),
    ("PresentIf", 2),
    ("PresentUnless", 2),
    ("PresentWith", 1),
    ("PresentWithAll", 1),
    ("Prohibited", 0),
    ("ProhibitedIf", 2),
    ("ProhibitedIfAccepted", 1),
    ("ProhibitedIfDeclined", 1),
    ("ProhibitedUnless", 2),
    ("Prohibits", 0),
    ("Regex", 1),
    ("Required", 0),
    ("RequiredArrayKeys", 0),
    ("RequiredIf", 2),
    ("RequiredIfAccepted", 1),
    ("RequiredIfDeclined", 1),
    ("RequiredUnless", 2),
    ("RequiredWith", 0),
    ("RequiredWithAll", 0),
    ("RequiredWithout", 0),
    ("RequiredWithoutAll", 0),
    ("Same", 1),
    ("Size", 1),
    ("Sometimes", 0),
    ("StartsWith", 0),
    ("String", 0),
    ("Timezone", 0),
    ("Ulid", 0),
    ("Unique", 1),
    ("Uppercase", 0),
    ("Url", 0),
    ("Uuid", 0),
];

/// Whether [`Validator::run`] can run `rule` whatever the value: a rule it implements, with the
/// parameters it requires, an `email` without `dns`/`spoof`, a `timezone` group it knows and a
/// `regex`/`not_regex` pattern the `regex` crate compiles.
///
/// # Errors
///
/// `Ok(false)` for a rule it can't run; [`FormsError::InvalidRule`] for missing parameters, as
/// running it would give.
pub(super) fn runnable(rule: &Rule) -> Result<bool, FormsError> {
    let Some((_, count)) = RULES.iter().find(|(name, _)| *name == rule.name) else {
        return Ok(false);
    };
    require(&rule.parameters, *count, &php::snake(&rule.name))?;
    let parameters = &rule.parameters;
    Ok(match rule.name.as_str() {
        "Email" => !parameters
            .iter()
            .any(|parameter| parameter == "dns" || parameter == "spoof"),
        "Timezone" => {
            let group = parameters
                .first()
                .map_or_else(|| "ALL".to_owned(), |group| group.to_uppercase());
            timezone_matches("UTC", &group, parameters.get(1).map(String::as_str)).is_some()
        }
        "Regex" | "NotRegex" => pcre(parameter(parameters, 0)).is_some(),
        _ => true,
    })
}

/// `requireParameterCount`.
fn require(parameters: &[String], count: usize, rule: &str) -> Result<(), FormsError> {
    if parameters.len() < count {
        return Err(FormsError::InvalidRule {
            rule: rule.to_owned(),
            problem: format!("Validation rule {rule} requires at least {count} parameters."),
        });
    }
    Ok(())
}

fn parameter(parameters: &[String], index: usize) -> &str {
    parameters.get(index).map_or("", String::as_str)
}

/// A comparison operator of the date and size rules.
#[derive(Clone, Copy)]
enum Compare {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
}

impl Compare {
    const fn holds(self, ordering: Ordering) -> bool {
        match self {
            Self::Less => matches!(ordering, Ordering::Less),
            Self::LessOrEqual => !matches!(ordering, Ordering::Greater),
            Self::Greater => matches!(ordering, Ordering::Greater),
            Self::GreaterOrEqual => !matches!(ordering, Ordering::Less),
            Self::Equal => matches!(ordering, Ordering::Equal),
        }
    }
}

/// The 10-character Crockford base32 timestamp and 16 more characters of a ULID.
fn is_ulid(text: &str) -> bool {
    text.len() == 26
        && text.bytes().next().is_some_and(|first| first <= b'7')
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (byte.is_ascii_alphabetic() && !b"ILOUilou".contains(&byte)))
}

/// `Str::isUuid($value, $version)`.
fn is_uuid(text: &str, version: Option<&str>) -> bool {
    let Some(version) = version else {
        return php::is_uuid(text);
    };
    let Ok(uuid) = laravel::str::Uuid::parse_str(text) else {
        return false;
    };
    match version {
        "max" => uuid.is_max(),
        "nil" => uuid.is_nil(),
        number => {
            let version = php::int_cast(number);
            if version == 0 {
                return uuid.is_nil();
            }
            // Ramsey reads the version nibble only for an RFC 4122 variant.
            let bytes = uuid.as_bytes();
            let rfc4122 = bytes.get(8).is_some_and(|byte| byte & 0xC0 == 0x80);
            rfc4122
                && !uuid.is_nil()
                && !uuid.is_max()
                && bytes.get(6).is_some_and(|byte| i64::from(byte >> 4) == version)
        }
    }
}

/// `FILTER_VALIDATE_MAC`.
fn is_mac(text: &str) -> bool {
    let groups: Vec<&str> = if text.len() == 14 && text.matches('.').count() == 2 {
        let groups: Vec<&str> = text.split('.').collect();
        return groups
            .iter()
            .all(|group| group.len() == 4 && group.bytes().all(|byte| byte.is_ascii_hexdigit()));
    } else if text.contains('-') {
        text.split('-').collect()
    } else {
        text.split(':').collect()
    };
    groups.len() == 6
        && groups
            .iter()
            .all(|group| (1..=2).contains(&group.len()) && group.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// Base64 that decodes strictly and encodes back to itself.
fn is_canonical_base64(text: &str) -> bool {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return false;
    }
    let padding = bytes.iter().rev().take_while(|byte| **byte == b'=').count();
    if padding > 2 {
        return false;
    }
    let body = bytes.get(..bytes.len() - padding).unwrap_or_default();
    if !body.iter().all(|byte| ALPHABET.contains(byte)) {
        return false;
    }
    let Some(last) = body
        .last()
        .and_then(|byte| ALPHABET.iter().position(|known| known == byte))
    else {
        return padding == 0;
    };
    // The bits past the data must be zero for the encoding to be the canonical one.
    match padding {
        1 => last.trailing_zeros() >= 2,
        2 => last.trailing_zeros() >= 4,
        _ => true,
    }
}

/// The time zone identifiers of a `timezone` group (`DateTimeZone::ALL`, …). `ALL` and the
/// continent groups are PHP's own `listIdentifiers(ALL)` (the toolkit's copy: no backward-compatible
/// links, exact spelling); `ALL_WITH_BC` is PHP's `listIdentifiers(ALL_WITH_BC)` (the toolkit's
/// copy, links included, whatever the host's tz database holds); `PER_COUNTRY` is a listed name
/// whose zone lies in the country.
fn timezone_matches(name: &str, group: &str, country: Option<&str>) -> Option<bool> {
    use laravel::time::tz;
    use package_toolkit_for_rust_laravel::timezone;
    let listed = timezone::is_valid(name);
    let prefix = |continent: &str| listed && name.starts_with(&format!("{continent}/"));
    Some(match group {
        "ALL" => listed,
        "ALL_WITH_BC" => timezone::is_valid_with_bc(name),
        "UTC" => name == "UTC",
        "AFRICA" => prefix("Africa"),
        "AMERICA" => prefix("America"),
        "ANTARCTICA" => prefix("Antarctica"),
        "ARCTIC" => prefix("Arctic"),
        "ASIA" => prefix("Asia"),
        "ATLANTIC" => prefix("Atlantic"),
        "AUSTRALIA" => prefix("Australia"),
        "EUROPE" => prefix("Europe"),
        "INDIAN" => prefix("Indian"),
        "PACIFIC" => prefix("Pacific"),
        "PER_COUNTRY" => {
            let country = country?.to_uppercase();
            listed
                && tz::TimeZone::get(name)
                    .ok()
                    .and_then(|zone| zone.location())
                    .is_some_and(|location| location.country() == country)
        }
        _ => return None,
    })
}

/// `getLeadingExplicitAttributePath`.
fn leading_explicit_path(path: &str) -> Option<&str> {
    let head = path.split('*').next().unwrap_or_default().trim_end_matches('.');
    (!head.is_empty()).then_some(head)
}

/// `Arr::dot`: the leaves of `value` under `prefix`.
fn dot(prefix: &str, value: &Value, out: &mut Vec<(String, Value)>) {
    match value {
        Value::Array(items) if !items.is_empty() => {
            for (index, item) in items.iter().enumerate() {
                dot(&format!("{prefix}.{index}"), item, out);
            }
        }
        Value::Object(map) if !map.is_empty() => {
            for (key, item) in map {
                dot(&format!("{prefix}.{key}"), item, out);
            }
        }
        other => out.push((prefix.to_owned(), other.clone())),
    }
}

/// `Str::is($pattern, $value)`: `*` matches anything.
fn str_is(pattern: &str, value: &str) -> bool {
    if pattern == value {
        return true;
    }
    let escaped = regex::escape(pattern).replace(r"\*", ".*");
    Regex::new(&format!("(?s)^{escaped}\\z")).is_ok_and(|regex| regex.is_match(value))
}

/// An input value bound with its own type, as PDO's untyped binds would compare it.
fn bind(value: &Value) -> db::Expr {
    use laravel::db::IntoExpr;
    match value {
        Value::Bool(flag) => flag.into_expr(),
        Value::Number(number) => number
            .as_i64()
            .map_or_else(|| number.as_f64().unwrap_or(0.0).into_expr(), IntoExpr::into_expr),
        other => php::string(other).into_expr(),
    }
}

/// The left side of an `exists` / `unique` comparison. PostgreSQL types every bound parameter,
/// so `bigint = text` (an id sent as `"5"`) would raise where PDO's untyped bind lets the engine
/// convert: there the column is compared as text, with the value bound as its PHP string. A name
/// that isn't a plain (dotted) identifier is left to the engine as it is.
fn presence_column(column: &str, postgres: bool) -> db::Expr {
    let plain = !column.is_empty()
        && column
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    if postgres && plain {
        let quoted: Vec<String> = column.split('.').map(|part| format!("\"{part}\"")).collect();
        db::expr(db::raw!(db::AssertSqlSafe(format!(
            "cast({} as text)",
            quoted.join(".")
        ))))
    } else {
        col(column)
    }
}

/// The right side of an `exists` / `unique` comparison (see [`presence_column`]).
fn presence_value(value: &Value, postgres: bool) -> db::Expr {
    use laravel::db::IntoExpr;
    if postgres {
        php::string(value).into_expr()
    } else {
        bind(value)
    }
}

impl Validator {
    /// The text `getSize` measures with: the trimmed number, the element count, the kilobytes,
    /// or the character count.
    pub(super) fn size_text(&self, attribute: &str, item: &Item<'_>) -> String {
        let numeric: Vec<&str> = self.numeric_rules.iter().map(String::as_str).collect();
        match *item {
            Item::Value(value) if php::laravel_numeric(value) && self.has_rule(attribute, &numeric) => match value {
                Value::String(text) => php::trim(text).to_owned(),
                other => php::string(other),
            },
            Item::Value(value @ (Value::Array(_) | Value::Object(_))) => php::count(value).to_string(),
            Item::File(upload) => {
                #[allow(clippy::cast_precision_loss)]
                let kilobytes = upload.size() as f64 / 1024.0;
                php::float_string(kilobytes)
            }
            Item::Value(value) => php::mb_strlen(value).to_string(),
            Item::Missing => "0".to_owned(),
        }
    }

    /// `BigNumber::of($this->getSize(…))`; `None` for a `MathException` (an exponent past ±1000
    /// on a number, or text that isn't one).
    fn size(&self, attribute: &str, item: Item<'_>) -> Option<Decimal> {
        let text = self.size_text(attribute, &item);
        if text.contains(['e', 'E']) && php::is_numeric_str(&text) {
            let exponent = text
                .split_once('e')
                .or_else(|| text.split_once('E'))
                .map_or(0, |(_, exponent)| php::int_cast(exponent));
            if !(-1000..=1000).contains(&exponent) {
                return None;
            }
        }
        Decimal::parse(&text)
    }

    fn size_holds(&self, attribute: &str, item: Item<'_>, bound: &str, compare: Compare) -> bool {
        let (Some(size), Some(bound)) = (self.size(attribute, item), Decimal::parse(php::trim(bound))) else {
            return false;
        };
        compare.holds(size.cmp(&bound))
    }

    /// `parseDependentRuleParameters`: the other field's value and the values it is compared to.
    fn dependent(&self, parameters: &[String]) -> (Value, Vec<Value>) {
        let first = parameter(parameters, 0);
        let other = as_value(self.item(first));
        let boolean = self.rules.get(first).is_some_and(|raws| {
            raws.iter()
                .any(|raw| php::loose_eq(&Value::String("boolean".to_owned()), raw))
        });
        let mut values: Vec<Value> = parameters
            .iter()
            .skip(1)
            .map(|value| Value::String(value.clone()))
            .collect();
        if boolean || other.is_boolean() {
            values = values
                .into_iter()
                .map(|value| match value.as_str() {
                    Some("true") => Value::Bool(true),
                    Some("false") => Value::Bool(false),
                    _ => value,
                })
                .collect();
        }
        if other.is_null() {
            values = values
                .into_iter()
                .map(|value| match value.as_str() {
                    Some(text) if text.to_lowercase() == "null" => Value::Null,
                    _ => value,
                })
                .collect();
        }
        (other, values)
    }

    fn dependent_matches(&self, parameters: &[String]) -> bool {
        let (other, values) = self.dependent(parameters);
        in_values(&other, &values, other.is_boolean() || other.is_null())
    }

    fn failing_required(&self, path: &str) -> bool {
        !required(self.item(path))
    }

    /// `getDateTime`: a value `Date::parse` reads. Carbon reads a number (not numeric text) as
    /// a Unix timestamp, fractions as microseconds: `1800000000` is 2027-01-15T08:00:00Z.
    fn date_of(item: Item<'_>) -> Option<laravel::time::Timestamp> {
        match item {
            Item::Value(Value::String(text)) => dates::parse(text),
            Item::Value(Value::Number(number)) => number.as_i64().map_or_else(
                || {
                    let micros = (number.as_f64()? * 1_000_000.0).round();
                    if !micros.is_finite() || micros.abs() > 9.0e18 {
                        return None;
                    }
                    // Finite and in range, so the cast is exact to the microsecond.
                    #[allow(clippy::cast_possible_truncation)]
                    let micros = micros as i64;
                    laravel::time::Timestamp::from_microsecond(micros).ok()
                },
                |seconds| laravel::time::Timestamp::from_second(seconds).ok(),
            ),
            _ => None,
        }
    }

    fn date_with_format(format: &str, item: Item<'_>) -> Option<laravel::time::Timestamp> {
        let created = match item {
            Item::Value(value @ (Value::String(_) | Value::Number(_))) => {
                dates::create_from_format(format, &php::string(value))
            }
            _ => None,
        };
        created
            .and_then(dates::Moment::timestamp)
            .or_else(|| Self::date_of(item))
    }

    fn compare_dates(&self, attribute: &str, item: Item<'_>, parameters: &[String], compare: Compare) -> bool {
        if !is_string_or_numeric(item) {
            return false;
        }
        let first = parameter(parameters, 0);
        if let Some(format) = self
            .rule(attribute, &["DateFormat"])
            .map(|rule| parameter(&rule.parameters, 0).to_owned())
        {
            let first_date = Self::date_with_format(&format, item);
            let other_format = self
                .rule(first, &["DateFormat"])
                .map_or_else(|| format.clone(), |rule| parameter(&rule.parameters, 0).to_owned());
            let second = Self::date_with_format(&other_format, Item::Value(&Value::String(first.to_owned())));
            let second = if let Some(date) = second {
                Some(date)
            } else {
                let other = self.item(first);
                if other.is_null() {
                    return true;
                }
                Self::date_with_format(&other_format, other)
            };
            return match (first_date, second) {
                (Some(left), Some(right)) => compare.holds(left.cmp(&right)),
                _ => false,
            };
        }
        let bound = dates::parse(first)
            .or_else(|| Self::date_of(self.item(first)))
            .map(laravel::time::Timestamp::as_second);
        let date = Self::date_of(item).map(laravel::time::Timestamp::as_second);
        // PHP compares the timestamps, and `null` as a boolean against an integer.
        match (date, bound) {
            (Some(left), Some(right)) => compare.holds(left.cmp(&right)),
            (None, Some(right)) => match compare {
                Compare::Less => right != 0,
                Compare::LessOrEqual => true,
                Compare::GreaterOrEqual => right == 0,
                Compare::Greater | Compare::Equal => false,
            },
            (Some(left), None) => match compare {
                Compare::Greater => left != 0,
                Compare::GreaterOrEqual => true,
                Compare::LessOrEqual => left == 0,
                Compare::Less | Compare::Equal => false,
            },
            (None, None) => matches!(compare, Compare::LessOrEqual | Compare::GreaterOrEqual | Compare::Equal),
        }
    }

    /// The `gt`, `gte`, `lt` and `lte` rules.
    fn compare_sizes(
        &mut self,
        attribute: &str,
        parameters: &[String],
        rule: &str,
        compare: Compare,
    ) -> Result<bool, FormsError> {
        require(parameters, 1, &php::snake(rule))?;
        if laravel_numeric(self.item(attribute)) {
            self.numeric_rules.push(rule.to_owned());
        }
        let item = self.item(attribute);
        let first = parameter(parameters, 0);
        let compared = self.item(first);
        let parameter_numeric = php::laravel_numeric(&Value::String(first.to_owned()));
        if compared.is_null() && laravel_numeric(item) && parameter_numeric {
            return Ok(self.size_holds(attribute, item, first, compare));
        }
        if parameter_numeric {
            return Ok(false);
        }
        let numeric: Vec<&str> = self.numeric_rules.iter().map(String::as_str).collect();
        if self.has_rule(attribute, &numeric) && laravel_numeric(item) && laravel_numeric(compared) {
            let as_number = |item: Item<'_>| -> Option<Decimal> {
                let text = match item.value()? {
                    Value::String(text) => php::trim(text).to_owned(),
                    other => php::string(other),
                };
                if text.contains(['e', 'E']) {
                    let exponent = text
                        .split_once(['e', 'E'])
                        .map_or(0, |(_, exponent)| php::int_cast(exponent));
                    if !(-1000..=1000).contains(&exponent) {
                        return None;
                    }
                }
                Decimal::parse(&text)
            };
            return Ok(match (as_number(item), as_number(compared)) {
                (Some(left), Some(right)) => compare.holds(left.cmp(&right)),
                _ => false,
            });
        }
        let same_type = match (item, compared) {
            (Item::Value(left), Item::Value(right)) => same_type(left, right),
            (Item::File(_), Item::File(_)) => true,
            _ => false,
        };
        if !same_type {
            return Ok(false);
        }
        Ok(match (self.size(attribute, item), self.size(attribute, compared)) {
            (Some(left), Some(right)) => compare.holds(left.cmp(&right)),
            _ => false,
        })
    }

    fn mimes(item: Item<'_>, parameters: &[String]) -> bool {
        let Item::File(upload) = item else {
            return false;
        };
        if files::blocks_php_upload(upload, parameters) {
            return false;
        }
        let mut accepted: Vec<String> = parameters.to_vec();
        if accepted
            .iter()
            .any(|parameter| parameter == "jpg" || parameter == "jpeg")
        {
            accepted.push("jpg".to_owned());
            accepted.push("jpeg".to_owned());
        }
        files::guess_extension(upload).is_some_and(|extension| accepted.iter().any(|parameter| parameter == extension))
    }

    fn allows_svg_for_dimensions(&self, attribute: &str) -> bool {
        let parameters = |name: &str| -> Vec<String> {
            self.rule(attribute, &[name]).map_or_default(|rule| {
                rule.parameters
                    .iter()
                    .map(|parameter| parameter.to_lowercase())
                    .collect()
            })
        };
        self.rule(attribute, &["Image"])
            .is_some_and(|rule| rule.parameters.iter().any(|parameter| parameter == "allow_svg"))
            || parameters("Mimes").iter().any(|mime| mime == "svg")
            || parameters("Mimetypes")
                .iter()
                .any(|mime| mime == "image/svg+xml" || mime == "image/svg")
    }

    // PHP compares the stated dimensions to the image's exactly.
    #[allow(clippy::float_cmp)]
    fn dimensions(&self, attribute: &str, upload: &Upload, parameters: &[String]) -> Result<bool, FormsError> {
        let mime = files::mime_type(upload);
        if mime == "image/svg+xml" || mime == "image/svg" {
            return Ok(self.allows_svg_for_dimensions(attribute));
        }
        let Some((width, height)) = image_dimensions(upload.bytes()) else {
            return Ok(false);
        };
        require(parameters, 1, "dimensions")?;
        let named = named_parameters(parameters);
        let get = |key: &str| {
            named
                .iter()
                .find(|(name, _)| name == key)
                .and_then(|(_, value)| value.clone())
        };
        let (width, height) = (f64::from(width), f64::from(height));
        let number = |value: &str| php::number(&Value::String(value.to_owned())).unwrap_or(0.0);
        let fails_basic = get("width").is_some_and(|value| number(&value) != width)
            || get("min_width").is_some_and(|value| number(&value) > width)
            || get("max_width").is_some_and(|value| number(&value) < width)
            || get("height").is_some_and(|value| number(&value) != height)
            || get("min_height").is_some_and(|value| number(&value) > height)
            || get("max_height").is_some_and(|value| number(&value) < height);
        let ratio = |value: &str| -> f64 {
            let (numerator, denominator) = value.split_once('/').unwrap_or((value, "1"));
            let numerator = php::number(&Value::String(numerator.to_owned()))
                .filter(|n| *n != 0.0)
                .unwrap_or(1.0);
            #[allow(clippy::cast_precision_loss)]
            let denominator = Some(php::int_cast(denominator)).filter(|d| *d != 0).unwrap_or(1) as f64;
            numerator / denominator
        };
        let precision = 1.0 / (f64::max(f64::midpoint(width, height), height) + 1.0);
        let actual = width / height;
        let fails_ratio = get("ratio").is_some_and(|value| (ratio(&value) - actual).abs() > precision);
        let fails_min = get("min_ratio").is_some_and(|value| ratio(&value) - actual > precision);
        let fails_max = get("max_ratio").is_some_and(|value| actual - ratio(&value) > precision);
        Ok(!(fails_basic || fails_ratio || fails_min || fails_max))
    }

    async fn presence_count(
        &self,
        table: &str,
        column: &str,
        item: Item<'_>,
        except: Option<(&str, Value)>,
        extra: &[String],
    ) -> Result<u64, FormsError> {
        let (connection, table) = match table.split_once('.') {
            Some((connection, table)) => (Some(connection), table),
            None => (None, table),
        };
        let mut query = db::table(table.to_owned());
        let driver = match connection {
            Some(connection) => {
                query = query.connection(connection.to_owned());
                db::connection(connection)?.driver()
            }
            None => db::default_connection()?.driver(),
        };
        let postgres = matches!(driver, db::Driver::Postgres);
        let value = as_value(item);
        let condition: Condition = match &value {
            Value::Array(_) | Value::Object(_) => presence_column(column, postgres).is_in(
                php::elements(&value)
                    .into_iter()
                    .map(|element| presence_value(element, postgres))
                    .collect::<Vec<_>>(),
            ),
            other => presence_column(column, postgres).eq(presence_value(other, postgres)),
        };
        query = query.filter(condition);
        if let Some((id_column, id)) = except {
            query = query.filter(presence_column(id_column, postgres).ne(presence_value(&id, postgres)));
        }
        let mut pairs: Vec<(String, String)> = Vec::new();
        for pair in extra.chunks(2) {
            let column = pair.first().cloned().unwrap_or_default();
            let value = pair.get(1).cloned().unwrap_or_default();
            pairs.push((column, value));
        }
        for (column, value) in pairs {
            query = query.filter(match value.as_str() {
                "NULL" => col(column).is_null(),
                "NOT_NULL" => col(column).is_not_null(),
                text if text.starts_with('!') => {
                    presence_column(&column, postgres).ne(text.chars().skip(1).collect::<String>())
                }
                text if postgres => presence_column(&column, postgres).eq(text.to_owned()),
                text => col(column).eq(text.to_owned()),
            });
        }
        if let Value::Array(_) | Value::Object(_) = value {
            // `getMultiCount`: how many distinct values matched.
            let count: Option<i64> = query
                .select([col(column).count_distinct().alias("aggregate")])
                .value("aggregate")
                .await?;
            return Ok(count.and_then(|count| u64::try_from(count).ok()).unwrap_or(0));
        }
        Ok(query.count().await?)
    }

    /// Runs one rule on `attribute`'s value: whether it passes.
    #[allow(clippy::too_many_lines)]
    pub(super) async fn run(&mut self, attribute: &str, rule: &Rule, raw: &Value) -> Result<bool, FormsError> {
        let item = self.item(attribute);
        let parameters = &rule.parameters;
        let first = parameter(parameters, 0);
        let unsupported = || FormsError::UnsupportedRule {
            rule: match raw {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            },
        };
        Ok(match rule.name.as_str() {
            "Accepted" => accepted(item),
            "AcceptedIf" => {
                require(parameters, 2, "accepted_if")?;
                !self.dependent_matches(parameters) || accepted(item)
            }
            "Declined" => declined(item),
            "DeclinedIf" => {
                require(parameters, 2, "declined_if")?;
                !self.dependent_matches(parameters) || declined(item)
            }
            "ActiveUrl" => match item {
                Item::Value(Value::String(text)) => has_dns_records(text).await,
                _ => false,
            },
            "Ascii" => matches!(item, Item::Value(Value::String(text)) if text.is_ascii()),
            "Base64" => matches!(item, Item::Value(Value::String(text)) if is_canonical_base64(text)),
            // Without `*` in a field path there are no siblings for `distinct` to repeat.
            "Bail" | "Nullable" | "Sometimes" | "Distinct" => true,
            "Before" => {
                require(parameters, 1, "before")?;
                self.compare_dates(attribute, item, parameters, Compare::Less)
            }
            "BeforeOrEqual" => {
                require(parameters, 1, "before_or_equal")?;
                self.compare_dates(attribute, item, parameters, Compare::LessOrEqual)
            }
            "After" => {
                require(parameters, 1, "after")?;
                self.compare_dates(attribute, item, parameters, Compare::Greater)
            }
            "AfterOrEqual" => {
                require(parameters, 1, "after_or_equal")?;
                self.compare_dates(attribute, item, parameters, Compare::GreaterOrEqual)
            }
            "DateEquals" => {
                require(parameters, 1, "date_equals")?;
                self.compare_dates(attribute, item, parameters, Compare::Equal)
            }
            "Alpha" => match item {
                Item::Value(Value::String(text)) if first == "ascii" => matches(&ALPHA_ASCII, text),
                Item::Value(Value::String(text)) => matches(&ALPHA, text),
                _ => false,
            },
            "AlphaDash" | "AlphaNum" => {
                if is_string_or_numeric(item) {
                    let text = text(item).unwrap_or_default();
                    let regex = match (rule.name.as_str(), first == "ascii") {
                        ("AlphaDash", true) => &ALPHA_DASH_ASCII,
                        ("AlphaDash", false) => &ALPHA_DASH,
                        (_, true) => &ALPHA_NUM_ASCII,
                        (_, false) => &ALPHA_NUM,
                    };
                    matches(regex, &text)
                } else {
                    false
                }
            }
            "Array" => match item.value() {
                Some(value) if php::is_array(value) => {
                    parameters.is_empty() || keys_of(value).iter().all(|key| parameters.contains(key))
                }
                _ => false,
            },
            "ArrayKeys" => {
                require(parameters, 1, "array_keys")?;
                item.value()
                    .filter(|value| php::is_array(value))
                    .is_some_and(|value| keys_of(value).iter().all(|key| parameters.contains(key)))
            }
            "List" => item.value().is_some_and(is_list),
            "RequiredArrayKeys" => item.value().filter(|value| php::is_array(value)).is_some_and(|value| {
                let keys = keys_of(value);
                parameters.iter().all(|parameter| keys.contains(parameter))
            }),
            "Between" => {
                require(parameters, 2, "between")?;
                self.size_holds(attribute, item, first, Compare::GreaterOrEqual)
                    && self.size_holds(attribute, item, parameter(parameters, 1), Compare::LessOrEqual)
            }
            "Boolean" => match item {
                Item::Value(Value::Bool(_)) => true,
                Item::Value(Value::Number(number)) if first != "strict" => {
                    !number.is_f64() && matches!(number.as_i64(), Some(0 | 1))
                }
                Item::Value(Value::String(text)) if first != "strict" => text == "0" || text == "1",
                _ => false,
            },
            "Confirmed" => {
                let other = parameters
                    .first()
                    .cloned()
                    .unwrap_or_else(|| format!("{attribute}_confirmation"));
                identical(item, self.item(&other))
            }
            "Contains" => item.value().filter(|value| php::is_array(value)).is_some_and(|value| {
                let elements: Vec<Value> = php::elements(value).into_iter().cloned().collect();
                parameters
                    .iter()
                    .all(|parameter| php::in_array_loose(&Value::String(parameter.clone()), &elements))
            }),
            "DoesntContain" => item.value().filter(|value| php::is_array(value)).is_some_and(|value| {
                php::elements(value)
                    .into_iter()
                    .filter(|element| !php::is_array(element))
                    .all(|element| !parameters.contains(&php::string(element)))
            }),
            "Date" => match item {
                Item::Value(value @ (Value::String(_) | Value::Number(_))) => dates::is_valid_date(&php::string(value)),
                _ => false,
            },
            "DateFormat" => {
                require(parameters, 1, "date_format")?;
                match item {
                    Item::Value(value @ (Value::String(_) | Value::Number(_))) => {
                        let text = php::string(value);
                        parameters.iter().any(|format| {
                            dates::create_from_format(format, &text).is_some_and(|moment| {
                                php::loose_eq(
                                    &Value::String(dates::format(format, moment)),
                                    &Value::String(text.clone()),
                                )
                            })
                        })
                    }
                    _ => false,
                }
            }
            "Decimal" => {
                require(parameters, 1, "decimal")?;
                if laravel_numeric(item) {
                    let text = text(item).unwrap_or_default();
                    DECIMAL
                        .as_ref()
                        .and_then(|regex| regex.captures(&text))
                        .and_then(|captures| captures.get(1))
                        .is_some_and(|fraction| {
                            let decimals = i64::try_from(fraction.as_str().len()).unwrap_or(i64::MAX);
                            match parameters.get(1) {
                                None => compare_int_text(decimals, first) == Ordering::Equal,
                                Some(max) => {
                                    compare_int_text(decimals, first) != Ordering::Less
                                        && compare_int_text(decimals, max) != Ordering::Greater
                                }
                            }
                        })
                } else {
                    false
                }
            }
            "Different" => {
                require(parameters, 1, "different")?;
                parameters
                    .iter()
                    .all(|other| !self.has(other) || !identical(item, self.item(other)))
            }
            "Digits" => {
                require(parameters, 1, "digits")?;
                is_string_or_numeric(item) && {
                    let text = text(item).unwrap_or_default();
                    text.bytes().all(|byte| byte.is_ascii_digit())
                        && compare_int_text(i64::try_from(text.len()).unwrap_or(i64::MAX), first) == Ordering::Equal
                }
            }
            "DigitsBetween" => {
                require(parameters, 2, "digits_between")?;
                is_string_or_numeric(item) && {
                    let text = text(item).unwrap_or_default();
                    let length = i64::try_from(text.len()).unwrap_or(i64::MAX);
                    text.bytes().all(|byte| byte.is_ascii_digit())
                        && compare_int_text(length, first) != Ordering::Less
                        && compare_int_text(length, parameter(parameters, 1)) != Ordering::Greater
                }
            }
            "MaxDigits" | "MinDigits" => {
                require(parameters, 1, &php::snake(&rule.name))?;
                is_string_or_numeric(item) && {
                    let text = text(item).unwrap_or_default();
                    let length = i64::try_from(text.len()).unwrap_or(i64::MAX);
                    let ordering = compare_int_text(length, first);
                    text.bytes().all(|byte| byte.is_ascii_digit())
                        && if rule.name == "MaxDigits" {
                            ordering != Ordering::Greater
                        } else {
                            ordering != Ordering::Less
                        }
                }
            }
            "Dimensions" => match item {
                Item::File(upload) => self.dimensions(attribute, upload, parameters)?,
                _ => false,
            },
            "Email" => {
                if parameters
                    .iter()
                    .any(|parameter| parameter == "dns" || parameter == "spoof")
                {
                    return Err(unsupported());
                }
                match item {
                    Item::Value(Value::String(text)) if text.len() <= 254 && !text.contains(['\r', '\n']) => {
                        // Laravel runs every named validation (an unknown name is `rfc`), `rfc`
                        // alone when none is named.
                        let named = |name: &str| parameters.iter().any(|parameter| parameter == name);
                        let rfc = parameters.is_empty()
                            || parameters
                                .iter()
                                .any(|parameter| !matches!(parameter.as_str(), "filter" | "filter_unicode"));
                        (!named("filter") || filter_email(text, false))
                            && (!named("filter_unicode") || filter_email(text, true))
                            && (!rfc || is_email(text).await)
                    }
                    _ => false,
                }
            }
            "Encoding" => {
                require(parameters, 1, "encoding")?;
                let encoding = first.to_lowercase();
                let bytes: Option<Vec<u8>> = match item {
                    Item::File(upload) => Some(upload.bytes().to_vec()),
                    Item::Value(Value::String(text)) => Some(text.as_bytes().to_vec()),
                    Item::Value(value) => Some(php::string(value).into_bytes()),
                    Item::Missing => Some(Vec::new()),
                };
                let bytes = bytes.unwrap_or_default();
                match encoding.as_str() {
                    "utf-8" | "utf8" => std::str::from_utf8(&bytes).is_ok(),
                    "ascii" | "us-ascii" => bytes.is_ascii(),
                    single
                        if single.starts_with("iso-8859-") || single.starts_with("windows-125") || single == "8bit" =>
                    {
                        true
                    }
                    _ => {
                        return Err(FormsError::InvalidRule {
                            rule: "encoding".to_owned(),
                            problem: format!("Validation rule encoding parameter [{first}] is not a valid encoding."),
                        });
                    }
                }
            }
            "Exists" => {
                require(parameters, 1, "exists")?;
                let column = match parameters.get(1) {
                    Some(column) if column != "NULL" => column.clone(),
                    _ => attribute.to_owned(),
                };
                let expected = match item.value() {
                    Some(value) if php::is_array(value) => {
                        let mut unique: Vec<String> = php::elements(value).into_iter().map(php::string).collect();
                        unique.sort();
                        unique.dedup();
                        unique.len() as u64
                    }
                    _ => 1,
                };
                if expected == 0 {
                    true
                } else {
                    let extra: Vec<String> = parameters.iter().skip(2).cloned().collect();
                    self.presence_count(first, &column, item, None, &extra).await? >= expected
                }
            }
            "Unique" => {
                require(parameters, 1, "unique")?;
                let column = match parameters.get(1) {
                    Some(column) if column != "NULL" => column.clone(),
                    _ => attribute.to_owned(),
                };
                let except = match parameters.get(2) {
                    Some(id) => {
                        let id_column = parameters.get(3).cloned().unwrap_or_else(|| "id".to_owned());
                        let id = match Regex::new(r"\[(.*)\]").ok().and_then(|regex| {
                            regex
                                .captures(id)
                                .and_then(|captures| captures.get(1).map(|found| found.as_str().to_owned()))
                        }) {
                            Some(path) => php::string(&as_value(self.item(&path))),
                            None => id.clone(),
                        };
                        if id.to_lowercase() == "null" {
                            None
                        } else {
                            let id = id.replace('\\', "");
                            let value = php::filter_int_str(&id).map_or(Value::String(id), Value::from);
                            Some((id_column, value))
                        }
                    }
                    None => None,
                };
                let extra: Vec<String> = parameters.iter().skip(4).cloned().collect();
                let except = except.as_ref().map(|(column, id)| (column.as_str(), id.clone()));
                self.presence_count(first, &column, item, except, &extra).await? == 0
            }
            "Extensions" => match item {
                Item::File(upload) => {
                    !files::blocks_php_upload(upload, parameters)
                        && parameters.contains(&upload.client_extension().to_lowercase())
                }
                _ => false,
            },
            "File" => matches!(item, Item::File(_)),
            "Filled" => !self.has(attribute) || required(item),
            "Gt" => self.compare_sizes(attribute, parameters, "Gt", Compare::Greater)?,
            "Lt" => self.compare_sizes(attribute, parameters, "Lt", Compare::Less)?,
            "Gte" => self.compare_sizes(attribute, parameters, "Gte", Compare::GreaterOrEqual)?,
            "Lte" => self.compare_sizes(attribute, parameters, "Lte", Compare::LessOrEqual)?,
            "Lowercase" => matches!(item, Item::Value(Value::String(text)) if text.to_lowercase() == *text),
            "Uppercase" => matches!(item, Item::Value(Value::String(text)) if text.to_uppercase() == *text),
            "HexColor" => matches!(item, Item::Value(Value::String(text)) if matches(&HEX_COLOR, text)),
            "Image" => {
                let mut accepted: Vec<String> = ["jpg", "jpeg", "png", "gif", "bmp", "webp", "avif", "heic", "heif"]
                    .iter()
                    .map(|mime| (*mime).to_owned())
                    .collect();
                if parameters.iter().any(|parameter| parameter == "allow_svg") {
                    accepted.push("svg".to_owned());
                }
                Self::mimes(item, &accepted)
            }
            "In" => match item.value() {
                Some(value) if php::is_array(value) && self.has_rule(attribute, &["Array"]) => {
                    let elements = php::elements(value);
                    elements.iter().all(|element| !php::is_array(element))
                        && elements
                            .iter()
                            .all(|element| parameters.contains(&php::string(element)))
                }
                Some(value) if php::is_array(value) => false,
                _ => match item {
                    Item::File(_) => false,
                    other => parameters.contains(&php::string(&as_value(other))),
                },
            },
            "NotIn" => {
                let candidates: Vec<Value> = match item.value() {
                    Some(value) if php::is_array(value) => php::elements(value).into_iter().cloned().collect(),
                    _ => vec![as_value(item)],
                };
                !candidates.iter().any(|candidate| {
                    !php::is_array(candidate) && {
                        let text = php::string(candidate);
                        parameters.iter().any(|parameter| {
                            text == *parameter
                                || (php::is_numeric_str(&text)
                                    && php::is_numeric_str(parameter)
                                    && php::loose_eq(&Value::String(text.clone()), &Value::String(parameter.clone())))
                        })
                    }
                })
            }
            "InArray" => {
                require(parameters, 1, "in_array")?;
                let explicit = leading_explicit_path(first);
                let mut leaves = Vec::new();
                if let Some(path) = explicit
                    && let Some(value) = self.item(path).value()
                {
                    dot(path, value, &mut leaves);
                }
                let needle = as_value(item);
                leaves
                    .iter()
                    .any(|(key, value)| str_is(first, key) && same_type(&needle, value) && *value == needle)
            }
            "InArrayKeys" => item.value().filter(|value| php::is_array(value)).is_some_and(|value| {
                let keys = keys_of(value);
                parameters.iter().any(|parameter| keys.contains(parameter))
            }),
            "Integer" => match item {
                Item::Value(Value::Number(number)) if first == "strict" => !number.is_f64(),
                _ if first == "strict" => false,
                Item::Value(value) => php::filter_int(value).is_some(),
                _ => false,
            },
            "Ip" => text(item).is_some_and(|text| IpAddr::from_str(&text).is_ok()),
            "Ipv4" => text(item).is_some_and(|text| Ipv4Addr::from_str(&text).is_ok()),
            "Ipv6" => text(item).is_some_and(|text| Ipv6Addr::from_str(&text).is_ok()),
            "MacAddress" => text(item).is_some_and(|text| is_mac(&text)),
            "Json" => match item.value() {
                Some(Value::Null | Value::Array(_) | Value::Object(_)) | None => false,
                Some(value) => serde_json::from_str::<serde::de::IgnoredAny>(&php::string(value)).is_ok(),
            },
            "Max" => {
                require(parameters, 1, "max")?;
                self.size_holds(attribute, item, first, Compare::LessOrEqual)
            }
            "Min" => {
                require(parameters, 1, "min")?;
                self.size_holds(attribute, item, first, Compare::GreaterOrEqual)
            }
            "Size" => {
                require(parameters, 1, "size")?;
                self.size_holds(attribute, item, first, Compare::Equal)
            }
            "Mimes" => Self::mimes(item, parameters),
            "Mimetypes" => match item {
                Item::File(upload) => {
                    let mime = files::mime_type(upload);
                    let wildcard = format!("{}/*", mime.split('/').next().unwrap_or_default());
                    !files::blocks_php_upload(upload, parameters)
                        && (parameters.contains(&mime) || parameters.contains(&wildcard))
                }
                _ => false,
            },
            "Missing" => !self.has(attribute),
            "MissingIf" => {
                require(parameters, 2, "missing_if")?;
                !self.dependent_matches(parameters) || !self.has(attribute)
            }
            "MissingUnless" => {
                require(parameters, 2, "missing_unless")?;
                self.dependent_matches(parameters) || !self.has(attribute)
            }
            "MissingWith" => {
                require(parameters, 1, "missing_with")?;
                !parameters.iter().any(|other| self.has(other)) || !self.has(attribute)
            }
            "MissingWithAll" => {
                require(parameters, 1, "missing_with_all")?;
                !parameters.iter().all(|other| self.has(other)) || !self.has(attribute)
            }
            "MultipleOf" => {
                require(parameters, 1, "multiple_of")?;
                let numerator = item
                    .value()
                    .filter(|value| php::laravel_numeric(value))
                    .and_then(|value| {
                        let text = match value {
                            Value::String(text) => php::trim(text).to_owned(),
                            other => php::string(other),
                        };
                        Decimal::parse(&text)
                    });
                let denominator = Some(first)
                    .filter(|text| php::laravel_numeric(&Value::String((*text).to_owned())))
                    .and_then(|text| Decimal::parse(php::trim(text)));
                match (numerator, denominator) {
                    (Some(numerator), Some(denominator)) => {
                        if numerator.is_zero() {
                            !denominator.is_zero()
                        } else if denominator.is_zero() {
                            false
                        } else {
                            numerator.is_multiple_of(&denominator)
                        }
                    }
                    _ => false,
                }
            }
            "Numeric" => {
                if first == "strict" && is_string(item) {
                    false
                } else {
                    laravel_numeric(item)
                }
            }
            "Present" => self.has(attribute),
            "PresentIf" => {
                require(parameters, 2, "present_if")?;
                !self.dependent_matches(parameters) || self.has(attribute)
            }
            "PresentUnless" => {
                require(parameters, 2, "present_unless")?;
                self.dependent_matches(parameters) || self.has(attribute)
            }
            "PresentWith" => {
                require(parameters, 1, "present_with")?;
                !parameters.iter().any(|other| self.has(other)) || self.has(attribute)
            }
            "PresentWithAll" => {
                require(parameters, 1, "present_with_all")?;
                !parameters.iter().all(|other| self.has(other)) || self.has(attribute)
            }
            "Regex" | "NotRegex" => {
                if is_string_or_numeric(item) {
                    require(parameters, 1, &php::snake(&rule.name))?;
                    let text = text(item).unwrap_or_default();
                    // A pattern the `regex` crate can't run (lookaround, backreferences, or
                    // one PHP's `preg_match` would warn about) is refused, not failed silently.
                    let regex = pcre(first).ok_or_else(unsupported)?;
                    regex.is_match(&text) == (rule.name == "Regex")
                } else {
                    false
                }
            }
            // `validateCurrentPassword`: a guest (no hash given) fails; a guard parameter is the
            // host's to pick when it hands over the hash.
            "CurrentPassword" => match (item, &self.current_password) {
                (Item::Value(Value::String(text)), Some(hash)) => laravel::hash::check(text, hash).await,
                _ => false,
            },
            "Required" => required(item),
            "RequiredIf" => {
                require(parameters, 2, "required_if")?;
                !self.has(first) || !self.dependent_matches(parameters) || required(item)
            }
            "RequiredIfAccepted" => {
                require(parameters, 1, "required_if_accepted")?;
                !accepted(self.item(first)) || required(item)
            }
            "RequiredIfDeclined" => {
                require(parameters, 1, "required_if_declined")?;
                !declined(self.item(first)) || required(item)
            }
            "RequiredUnless" => {
                require(parameters, 2, "required_unless")?;
                self.dependent_matches(parameters) || required(item)
            }
            "RequiredWith" => parameters.iter().all(|other| self.failing_required(other)) || required(item),
            "RequiredWithAll" => parameters.iter().any(|other| self.failing_required(other)) || required(item),
            "RequiredWithout" => !parameters.iter().any(|other| self.failing_required(other)) || required(item),
            "RequiredWithoutAll" => !parameters.iter().all(|other| self.failing_required(other)) || required(item),
            "Prohibited" => !required(item),
            "ProhibitedIf" => {
                require(parameters, 2, "prohibited_if")?;
                !self.dependent_matches(parameters) || !required(item)
            }
            "ProhibitedIfAccepted" => {
                require(parameters, 1, "prohibited_if_accepted")?;
                !accepted(self.item(first)) || !required(item)
            }
            "ProhibitedIfDeclined" => {
                require(parameters, 1, "prohibited_if_declined")?;
                !declined(self.item(first)) || !required(item)
            }
            "ProhibitedUnless" => {
                require(parameters, 2, "prohibited_unless")?;
                self.dependent_matches(parameters) || !required(item)
            }
            "Prohibits" => !required(item) || parameters.iter().all(|other| !required(self.item(other))),
            "Exclude" => false,
            "ExcludeIf" => {
                require(parameters, 2, "exclude_if")?;
                !self.has(first) || !self.dependent_matches(parameters)
            }
            "ExcludeUnless" => {
                require(parameters, 2, "exclude_unless")?;
                self.dependent_matches(parameters)
            }
            "ExcludeWith" => {
                require(parameters, 1, "exclude_with")?;
                !self.has(first)
            }
            "ExcludeWithout" => {
                require(parameters, 1, "exclude_without")?;
                !parameters.iter().any(|other| self.failing_required(other))
            }
            "Same" => {
                require(parameters, 1, "same")?;
                identical(item, self.item(first))
            }
            "StartsWith" | "DoesntStartWith" | "EndsWith" | "DoesntEndWith" => {
                if is_string_or_numeric(item) {
                    let text = text(item).unwrap_or_default();
                    let found = parameters.iter().filter(|needle| !needle.is_empty()).any(|needle| {
                        if rule.name.contains("Start") {
                            text.starts_with(needle.as_str())
                        } else {
                            text.ends_with(needle.as_str())
                        }
                    });
                    found != rule.name.starts_with("Doesnt")
                } else {
                    false
                }
            }
            "String" => is_string(item),
            "Timezone" => {
                let group = parameters
                    .first()
                    .map_or_else(|| "ALL".to_owned(), |group| group.to_uppercase());
                if let Item::Value(Value::String(name)) = item {
                    timezone_matches(name, &group, parameters.get(1).map(String::as_str)).ok_or_else(unsupported)?
                } else {
                    timezone_matches("", &group, parameters.get(1).map(String::as_str)).ok_or_else(unsupported)?;
                    false
                }
            }
            "Url" => matches!(item, Item::Value(Value::String(text)) if url::is_url(text, parameters)),
            "Ulid" => matches!(item, Item::Value(Value::String(text)) if is_ulid(text)),
            "Uuid" => {
                let version = (parameters.len() == 1).then_some(first);
                matches!(item, Item::Value(Value::String(text)) if is_uuid(text, version))
            }
            // A host's guard, a PHP enum class: nothing a stored rule can reach in Rust.
            _ => return Err(unsupported()),
        })
    }
}

/// The dimensions of an image upload (`getimagesize`), for the formats the media library reads.
fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// An RFC address, as Laravel Rust's `email` rule reads one.
async fn is_email(text: &str) -> bool {
    let mut input = serde_json::Map::new();
    input.insert("email".to_owned(), Value::String(text.to_owned()));
    laravel::validation::Rules::new()
        .field("email", [laravel::validation::Rule::email()])
        .validate(&input)
        .await
        .is_ok()
}

/// PHP's `FILTER_VALIDATE_EMAIL` (`ext/filter`'s pattern; `unicode` for
/// `FILTER_FLAG_EMAIL_UNICODE`), its lookaheads checked by hand: at most 64 characters before
/// the `@`, no domain label of 64 or more, and an address literal that parses.
fn filter_email(text: &str, unicode: bool) -> bool {
    static ASCII: LazyLock<Option<Regex>> = LazyLock::new(|| email_pattern(""));
    static UNICODE: LazyLock<Option<Regex>> = LazyLock::new(|| email_pattern(r"\x{80}-\x{10FFFF}"));
    static QUAD: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"\A(?:25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])(?:\.(?:25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])){3}\z",
        )
        .ok()
    });
    let Some((local, domain)) = text.rsplit_once('@') else {
        return false;
    };
    let units = local.chars().filter(|character| *character != '"').count();
    if text.len() > 320 || units > 64 || !matches(if unicode { &UNICODE } else { &ASCII }, text) {
        return false;
    }
    if let Some(literal) = domain.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
        return match literal.get(..5) {
            Some(prefix) if prefix.eq_ignore_ascii_case("IPv6:") => literal
                .get(5..)
                .is_some_and(|address| address.parse::<std::net::Ipv6Addr>().is_ok()),
            _ => matches(&QUAD, literal),
        };
    }
    domain.split('.').all(|label| label.chars().count() < 64)
}

fn email_pattern(extra: &str) -> Option<Regex> {
    let atom = format!(r"[\x21\x23-\x27\x2A\x2B\x2D\x2F-\x39\x3D\x3F\x5E-\x7E{extra}]+");
    let quoted = format!(r"\x22(?:[\x01-\x08\x0B\x0C\x0E-\x1F\x21\x23-\x5B\x5D-\x7F{extra}]|\x5C[\x00-\x7F])*\x22");
    let word = format!("(?:{atom}|{quoted})");
    let host = r"(?:(?:xn--)?[a-z0-9]+(?:-+[a-z0-9]+)*\.){1,126}(?:[a-z][a-z0-9]*|xn--[a-z0-9]+)(?:-+[a-z0-9]+)*";
    let literal = r"\[[^\]]*\]";
    Regex::new(&format!(r"(?i)\A{word}(?:\.{word})*@(?:{host}|{literal})\z")).ok()
}

/// `active_url`: the URL's host has A or AAAA records.
async fn has_dns_records(url: &str) -> bool {
    let Some(host) = url_host(url) else {
        return false;
    };
    laravel::task::spawn_blocking(move || {
        use std::net::ToSocketAddrs;
        (format!("{host}."), 0_u16)
            .to_socket_addrs()
            .is_ok_and(|mut addresses| addresses.next().is_some())
    })
    .await
    .unwrap_or(false)
}

/// `parse_url($url, PHP_URL_HOST)`.
fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("//").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = if host_port.starts_with('[') {
        host_port.split(']').next().map(|host| host.trim_start_matches('['))?
    } else {
        host_port.split(':').next()?
    };
    (!host.is_empty() && url.contains("//")).then(|| host.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runnable_table_names_every_rule_run_implements() {
        let source = include_str!("rules.rs");
        let start = source.find("pub(super) async fn run(").unwrap_or_default();
        let end = source[start..]
            .find("_ => return Err(unsupported())")
            .unwrap_or_default()
            + start;
        let arm = regex::Regex::new(r#"(?m)^ {12}(?:\| )?((?:"[A-Za-z0-9]+"(?: \| )?)+)(?: =>|$)"#)
            .unwrap_or_else(|_| unreachable!());
        let name = regex::Regex::new(r#""([A-Za-z0-9]+)""#).unwrap_or_else(|_| unreachable!());
        let mut arms: Vec<&str> = arm
            .captures_iter(&source[start..end])
            .flat_map(|captures| {
                let names = captures.get(1).map_or("", |names| names.as_str());
                name.captures_iter(names)
                    .filter_map(|name| name.get(1).map(|name| name.as_str()))
                    .collect::<Vec<_>>()
            })
            .collect();
        arms.sort_unstable();
        arms.dedup();
        let mut table: Vec<&str> = RULES.iter().map(|(name, _)| *name).collect();
        table.sort_unstable();
        assert_eq!(table, arms);
    }

    #[test]
    fn filters_emails_as_php() {
        // `filter_var($email, FILTER_VALIDATE_EMAIL)` on PHP 8.5.
        for (email, valid) in [
            ("ann@localhost", false),
            ("ann@example.com", true),
            ("a.b@ex-ample.co", true),
            ("\"a b\"@ex.com", false),
            ("\"a.b\"@ex.com", true),
            ("a@[1.2.3.4]", true),
            ("a@[1.2.3.400]", false),
            ("a@[IPv6:::1]", true),
            ("a@[IPv6:zz]", false),
            ("a@ex..com", false),
            ("č@ex.com", false),
            ("a@ex.c0m", true),
            ("a@1ex.com", true),
            ("a@ex.1com", false),
            ("no-at-sign", false),
        ] {
            assert_eq!(filter_email(email, false), valid, "{email}");
        }
        assert!(filter_email("č@ex.com", true));
        assert!(!filter_email(&format!("{}@ex.com", "a".repeat(65)), false));
        assert!(!filter_email(&format!("a@{}.com", "b".repeat(64)), false));
    }

    #[test]
    fn pcre_patterns() {
        let check = |pattern: &str, text: &str| pcre(pattern).is_some_and(|regex| regex.is_match(text));
        assert!(check("/^(sm|md)$/", "md"));
        assert!(check("/^(sm|md)$/", "md\n"));
        assert!(!check("/^(sm|md)$/D", "md\n"));
        assert!(check("/^abc$/i", "ABC"));
        assert!(check("#^a.c$#s", "a\nc"));
        assert!(check("{^a[$]$}", "a$"));
        assert!(!check("/[0-9]/", "abc"));
        assert!(pcre("abc").is_none());
        assert!(pcre("/a/Q").is_none());
        assert!(pcre("/(?<=a)b/").is_none());
        assert!(pcre("/unterminated").is_none());
        assert!(check("(a)", "a"));
        assert!(!check("[a]m", "A"));
    }

    #[test]
    fn helpers() {
        assert!(is_canonical_base64("aGVsbG8="));
        assert!(is_canonical_base64("aGVsbA=="));
        assert!(!is_canonical_base64("aGVsbA="));
        assert!(!is_canonical_base64("aGVsbB=="));
        assert!(!is_canonical_base64("a==="));
        assert!(!is_canonical_base64("aGV$bG8="));
        assert!(is_mac("01-23-45-67-89-ab"));
        assert!(is_mac("01:23:45:67:89:AB"));
        assert!(is_mac("0123.4567.89ab"));
        assert!(!is_mac("01-23-45"));
        assert!(is_ulid("01ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(!is_ulid("81ARZ3NDEKTSV4RRFFQ69G5FAV"));
        assert!(!is_ulid("01ARZ3NDEKTSV4RRFFQ69G5FAU"));
        assert!(is_uuid("0193e6a4-0000-7000-8000-000000000001", None));
        assert!(is_uuid("0193e6a4-0000-7000-8000-000000000001", Some("7")));
        assert!(!is_uuid("0193e6a4-0000-7000-8000-000000000001", Some("4")));
        assert!(is_uuid("00000000-0000-0000-0000-000000000000", Some("nil")));
        assert!(is_uuid("00000000-0000-0000-0000-000000000000", Some("0")));
        assert!(is_uuid("ffffffff-ffff-ffff-ffff-ffffffffffff", Some("max")));
        assert!(!is_uuid("nope", Some("4")));
        assert_eq!(url_host("https://user@Ex.com:8080/p"), Some("Ex.com".to_owned()));
        assert_eq!(url_host("http://[::1]:80/"), Some("::1".to_owned()));
        assert_eq!(url_host("no-scheme"), None);
        assert_eq!(leading_explicit_path("f.g.list.*"), Some("f.g.list"));
        assert_eq!(leading_explicit_path("*.x"), None);
        assert!(str_is("f.*", "f.g.0"));
        assert_eq!(compare_int_text(3, "3"), Ordering::Equal);
        assert_eq!(compare_int_text(3, " 4"), Ordering::Less);
        assert_eq!(compare_int_text(3, "abc"), Ordering::Less);
        assert_eq!(
            named_parameters(&["width=10".to_owned(), "x".to_owned(), "width=20".to_owned()]),
            vec![("width".to_owned(), Some("20".to_owned())), ("x".to_owned(), None)]
        );
        assert!(is_list(&serde_json::json!({"0": "a", "1": "b"})));
        assert!(!is_list(&serde_json::json!({"1": "a"})));
        assert_eq!(timezone_matches("Europe/Bratislava", "ALL", None), Some(true));
        assert_eq!(
            timezone_matches("Europe/Bratislava", "PER_COUNTRY", Some("sk")),
            Some(true)
        );
        assert_eq!(timezone_matches("Europe/Bratislava", "ASIA", None), Some(false));
        assert_eq!(timezone_matches("UTC", "UTC", None), Some(true));
        assert_eq!(timezone_matches("Mars/Base", "ALL", None), Some(false));
        assert_eq!(timezone_matches("UTC", "NOPE", None), None);
    }

    /// Q38: `ALL` and the continent groups are PHP's `listIdentifiers(ALL)` (the toolkit's copy):
    /// no backward-compatible links, exact spelling. `ALL_WITH_BC` keeps the links.
    #[test]
    fn timezone_groups_follow_phps_lists() {
        for link in ["US/Eastern", "Europe/Kiev", "Etc/UTC", "GMT", "Etc/GMT+2"] {
            assert_eq!(timezone_matches(link, "ALL", None), Some(false), "{link}");
            assert_eq!(timezone_matches(link, "ALL_WITH_BC", None), Some(true), "{link}");
        }
        assert_eq!(timezone_matches("Europe/Kiev", "EUROPE", None), Some(false));
        assert_eq!(timezone_matches("Europe/Kyiv", "EUROPE", None), Some(true));
        assert_eq!(timezone_matches("America/Buenos_Aires", "AMERICA", None), Some(false));
        assert_eq!(
            timezone_matches("America/Argentina/Buenos_Aires", "AMERICA", None),
            Some(true)
        );
        assert_eq!(timezone_matches("europe/bratislava", "ALL", None), Some(false));
    }
}
