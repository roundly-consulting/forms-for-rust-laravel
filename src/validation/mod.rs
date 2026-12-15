//! Laravel's validator, as the PHP twin runs it on stored rules: each field's rules (strings such
//! as `max:5`, or `[name, …parameters]` lists) by dotted path, the field names as attributes,
//! the fields' own messages. Pinned by `validation.json`.
//!
//! It is its own engine rather than `laravel::validation`, whose rules are compile-time
//! attributes: these come from the database and must answer exactly as Laravel's do (the same
//! rule semantics, implicit rules, `bail`, `sometimes`, `nullable`, messages and replacements).

pub(crate) mod dates;
mod files;
mod messages;
mod numbers;
mod rules;
mod url;

use std::collections::{BTreeMap, HashMap, HashSet};

use indexmap::IndexMap;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value};

use crate::error::FormsError;
use crate::input::{SubmissionInput, Upload};
use crate::php;

/// The rules that run on a missing or blank value.
const IMPLICIT_RULES: &[&str] = &[
    "Accepted",
    "AcceptedIf",
    "Declined",
    "DeclinedIf",
    "Filled",
    "Missing",
    "MissingIf",
    "MissingUnless",
    "MissingWith",
    "MissingWithAll",
    "Present",
    "PresentIf",
    "PresentUnless",
    "PresentWith",
    "PresentWithAll",
    "Required",
    "RequiredIf",
    "RequiredIfAccepted",
    "RequiredIfDeclined",
    "RequiredUnless",
    "RequiredWith",
    "RequiredWithAll",
    "RequiredWithout",
    "RequiredWithoutAll",
];

/// The rules that remove the attribute instead of failing it.
const EXCLUDE_RULES: &[&str] = &["Exclude", "ExcludeIf", "ExcludeUnless", "ExcludeWith", "ExcludeWithout"];

/// The rules that make a size numeric.
const NUMERIC_RULES: &[&str] = &["Numeric", "Integer", "Decimal"];

/// A value as the validator reads it: absent, a JSON value, or an upload.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Item<'a> {
    /// Not in the input.
    Missing,
    /// A JSON value.
    Value(&'a Value),
    /// An uploaded file.
    File(&'a Upload),
}

impl<'a> Item<'a> {
    /// The JSON value, when it is one.
    pub(crate) const fn value(self) -> Option<&'a Value> {
        match self {
            Self::Value(value) => Some(value),
            _ => None,
        }
    }

    /// Whether it is `null` (or missing: `Arr::get` reads `null`).
    pub(crate) const fn is_null(self) -> bool {
        matches!(self, Self::Missing | Self::Value(Value::Null))
    }
}

/// A parsed rule: Laravel's studly name (`RequiredIf`) and its parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rule {
    pub(crate) name: String,
    pub(crate) parameters: Vec<String>,
}

/// Refuses rules the validator can't run as written, when a field is defined, which would
/// otherwise fail every filled value: a rule name it doesn't implement (a typo, a host's own rule),
/// a rule missing its parameters, `email` with `dns` or `spoof`, an unknown `timezone` group, and
/// a `regex` / `not_regex` pattern the `regex` crate can't compile (lookaround, backreferences,
/// possessive or atomic groups).
///
/// # Errors
///
/// [`FormsError::UnsupportedRule`] naming the rule, or [`FormsError::InvalidRule`] for missing
/// parameters.
pub(crate) fn ensure_runnable(validations: Option<&Value>) -> Result<(), FormsError> {
    for raw in crate::models::rule_list(validations) {
        let rule = parse(&raw);
        if rule.name.is_empty() {
            continue;
        }
        if !rules::runnable(&rule)? {
            return Err(FormsError::UnsupportedRule {
                rule: match raw {
                    Value::String(text) => text,
                    other => other.to_string(),
                },
            });
        }
    }
    Ok(())
}

/// `ValidationRuleParser::parse`, for one stored rule.
pub(crate) fn parse(raw: &Value) -> Rule {
    let (name, parameters) = match raw {
        Value::Array(_) | Value::Object(_) => {
            let elements = php::elements(raw);
            let name = elements.first().map_or_default(|first| php::string(first));
            let name = match raw {
                // `Arr::get($rule, 0, '')` on an associative array reads the key `0`.
                Value::Object(map) => map.get("0").map_or_default(php::string),
                _ => name,
            };
            (
                name,
                elements
                    .iter()
                    .skip(1)
                    .map(|parameter| php::string(parameter))
                    .collect(),
            )
        }
        other => {
            let text = php::string(other);
            match text.split_once(':') {
                Some((name, parameter)) => {
                    let parameters = if ["regex", "not_regex", "notregex"].contains(&name.to_lowercase().as_str()) {
                        vec![parameter.to_owned()]
                    } else {
                        str_getcsv(parameter)
                    };
                    (name.to_owned(), parameters)
                }
                None => (text, Vec::new()),
            }
        }
    };
    let name = match php::studly(php::trim(&name)).as_str() {
        "Int" => "Integer".to_owned(),
        "Bool" => "Boolean".to_owned(),
        other => other.to_owned(),
    };
    Rule { name, parameters }
}

/// PHP's `str_getcsv($text, escape: '\\')` with `,` and `"`.
fn str_getcsv(text: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut characters = text.chars().peekable();
    let mut at_start = true;
    let mut quoted = false;
    while let Some(character) = characters.next() {
        if quoted {
            match character {
                '\\' => {
                    field.push(character);
                    if let Some(next) = characters.next() {
                        field.push(next);
                    }
                }
                '"' if characters.peek() == Some(&'"') => {
                    field.push('"');
                    characters.next();
                }
                '"' => quoted = false,
                other => field.push(other),
            }
            continue;
        }
        match character {
            ',' => {
                fields.push(std::mem::take(&mut field));
                at_start = true;
                continue;
            }
            '"' if at_start && field.trim_start_matches([' ', '\t']).is_empty() => {
                field.clear();
                quoted = true;
            }
            ' ' | '\t' => {
                field.push(character);
                continue;
            }
            other => field.push(other),
        }
        at_start = false;
    }
    fields.push(field);
    fields
}

/// Whether a lone value passes `rule` (the attributes registry's type check:
/// `Validator::make(['value' => $value], ['value' => [$rule]])`).
pub(crate) async fn passes(rule: &str, value: Option<&Value>, upload: Option<&Upload>) -> Result<bool, FormsError> {
    let mut input = SubmissionInput::new();
    if let Some(upload) = upload {
        input = input.with_upload("value", upload.clone());
    } else if let Some(value) = value {
        input.insert_value("value", value.clone());
    }
    let rules = IndexMap::from([("value".to_owned(), vec![Value::String(rule.to_owned())])]);
    match Validator::new(&input, rules, Vec::new(), HashMap::new())
        .validate()
        .await
    {
        Ok(_) => Ok(true),
        Err(FormsError::Invalid(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

/// One validation run (Laravel's `Validator`): the data, the rules by path, the messages and
/// attribute names; then the failures and the attributes an exclude rule removed.
pub(crate) struct Validator {
    values: Map<String, Value>,
    uploads: BTreeMap<String, Upload>,
    current_password: Option<laravel::hash::PasswordHash>,
    rules: IndexMap<String, Vec<Value>>,
    messages: Vec<(String, String)>,
    attributes: HashMap<String, String>,
    errors: InvalidInput,
    failed: HashMap<String, Vec<String>>,
    excluded: HashSet<String>,
    numeric_rules: Vec<String>,
}

impl Validator {
    /// A validator over `input` for `rules` (path → rule list), with custom `messages`
    /// (`path.rule` → message) and `attributes` (path → name).
    pub(crate) fn new(
        input: &SubmissionInput,
        rules: IndexMap<String, Vec<Value>>,
        messages: Vec<(String, String)>,
        attributes: HashMap<String, String>,
    ) -> Self {
        Self {
            values: input.values().clone(),
            uploads: input.uploads().clone(),
            current_password: input.current_password().cloned(),
            rules,
            messages,
            attributes,
            errors: InvalidInput::new(),
            failed: HashMap::new(),
            excluded: HashSet::new(),
            numeric_rules: Vec::new(),
        }
    }

    /// `Arr::get($data, $path)`, an upload at its path first.
    pub(crate) fn item(&self, path: &str) -> Item<'_> {
        if let Some(upload) = self.uploads.get(path) {
            return Item::File(upload);
        }
        crate::input::get(&self.values, path).map_or(Item::Missing, Item::Value)
    }

    /// `Arr::has($data, $path)`.
    pub(crate) fn has(&self, path: &str) -> bool {
        !matches!(self.item(path), Item::Missing)
    }

    /// The parsed rules of `attribute`.
    fn parsed(&self, attribute: &str) -> Vec<Rule> {
        self.rules
            .get(attribute)
            .map_or_default(|raws| raws.iter().map(parse).collect())
    }

    /// `getRule`: the first of `names` among `attribute`'s rules.
    pub(crate) fn rule(&self, attribute: &str, names: &[&str]) -> Option<Rule> {
        self.parsed(attribute)
            .into_iter()
            .find(|rule| names.contains(&rule.name.as_str()))
    }

    /// `hasRule`.
    pub(crate) fn has_rule(&self, attribute: &str, names: &[&str]) -> bool {
        self.rule(attribute, names).is_some()
    }

    /// Runs every rule; the validated data (`validated()`), or the messages.
    pub(crate) async fn validate(mut self) -> Result<SubmissionInput, FormsError> {
        let attributes: Vec<String> = self.rules.keys().cloned().collect();
        for attribute in &attributes {
            if self.is_excluded(attribute) {
                self.remove(attribute);
                continue;
            }
            let raws = self.rules.get(attribute).cloned().unwrap_or_default();
            for raw in &raws {
                self.validate_attribute(attribute, raw).await?;
                if self.is_excluded(attribute) || self.should_stop(attribute) {
                    break;
                }
            }
        }
        for attribute in &attributes {
            if self.is_excluded(attribute) {
                self.remove(attribute);
            }
        }
        if !self.errors.is_empty() {
            return Err(FormsError::Invalid(self.errors));
        }
        Ok(self.validated())
    }

    async fn validate_attribute(&mut self, attribute: &str, raw: &Value) -> Result<(), FormsError> {
        let rule = parse(raw);
        if rule.name.is_empty() {
            return Ok(());
        }
        let validatable = self.is_validatable(&rule.name, attribute);
        self.numeric_rules = NUMERIC_RULES.iter().map(|name| (*name).to_owned()).collect();
        if validatable && !self.run(attribute, &rule, raw).await? {
            self.add_failure(attribute, &rule.name, &rule.parameters);
        }
        Ok(())
    }

    fn is_implicit(rule: &str) -> bool {
        IMPLICIT_RULES.contains(&rule)
    }

    fn is_validatable(&self, rule: &str, attribute: &str) -> bool {
        if EXCLUDE_RULES.contains(&rule) {
            return true;
        }
        let item = self.item(attribute);
        let present_or_implicit = match item {
            Item::Value(Value::String(text)) if php::trim(text).is_empty() => Self::is_implicit(rule),
            _ => self.has(attribute) || Self::is_implicit(rule),
        };
        present_or_implicit
            && self.passes_optional_check(attribute)
            && (Self::is_implicit(rule)
                || !self.has_rule(attribute, &["Nullable"])
                || !matches!(item, Item::Value(Value::Null)))
            && (!["Unique", "Exists"].contains(&rule) || !self.errors.errors().contains_key(attribute))
    }

    /// `passesOptionalCheck`: with `sometimes`, only a present value whose dotted data keeps
    /// its own key (a non-empty array flattens into its children, so it doesn't).
    fn passes_optional_check(&self, attribute: &str) -> bool {
        if !self.has_rule(attribute, &["Sometimes"]) {
            return true;
        }
        match self.item(attribute) {
            Item::Missing => self.values.contains_key(attribute),
            Item::Value(value) => {
                !(php::is_array(value) && php::count(value) > 0) || self.values.contains_key(attribute)
            }
            Item::File(_) => true,
        }
    }

    fn should_stop(&self, attribute: &str) -> bool {
        if self.has_rule(attribute, &["Bail"]) {
            return self.errors.errors().contains_key(attribute);
        }
        self.has_rule(attribute, IMPLICIT_RULES)
            && self
                .failed
                .get(attribute)
                .is_some_and(|failed| failed.iter().any(|rule| Self::is_implicit(rule)))
    }

    fn add_failure(&mut self, attribute: &str, rule: &str, parameters: &[String]) {
        if EXCLUDE_RULES.contains(&rule) {
            self.excluded.insert(attribute.to_owned());
            return;
        }
        let message = self.message(attribute, rule);
        let message = self.make_replacements(&message, attribute, rule, parameters);
        self.errors.add(attribute, message);
        self.failed
            .entry(attribute.to_owned())
            .or_default()
            .push(rule.to_owned());
    }

    fn is_excluded(&self, attribute: &str) -> bool {
        let mut prefix = String::new();
        for segment in attribute.split('.') {
            prefix.push_str(segment);
            if self.excluded.contains(&prefix) {
                return true;
            }
            prefix.push('.');
        }
        false
    }

    /// `removeAttribute`: out of the data and the rules.
    fn remove(&mut self, attribute: &str) {
        forget(&mut self.values, attribute);
        let nested = format!("{attribute}.");
        self.uploads
            .retain(|path, _| path != attribute && !path.starts_with(&nested));
        self.rules.shift_remove(attribute);
    }

    /// `validated()`: each ruled attribute that is in the data (`null` included), without an
    /// array whose children have rules of their own.
    fn validated(&self) -> SubmissionInput {
        let mut result = SubmissionInput::new();
        for (key, raws) in &self.rules {
            let item = self.item(key);
            let is_array_rule = raws
                .iter()
                .map(parse)
                .any(|rule| rule.name == "Array" || rule.name == "List");
            let nested = format!("{key}.");
            let is_parent = self.rules.keys().any(|other| other.starts_with(&nested));
            if is_array_rule && !item.is_null() && is_parent {
                continue;
            }
            match item {
                Item::Missing => {}
                Item::Value(value) => result.insert_value(key, value.clone()),
                Item::File(upload) => result = result.with_upload(key.clone(), upload.clone()),
            }
        }
        result
    }
}

/// `Arr::forget($data, $path)`.
fn forget(values: &mut Map<String, Value>, path: &str) {
    if values.remove(path).is_some() {
        return;
    }
    let Some((head, rest)) = path.split_once('.') else {
        return;
    };
    match values.get_mut(head) {
        Some(Value::Object(map)) => forget(map, rest),
        Some(Value::Array(items)) => {
            let mut map: Map<String, Value> = std::mem::take(items)
                .into_iter()
                .enumerate()
                .map(|(index, item)| (index.to_string(), item))
                .collect();
            forget(&mut map, rest);
            if let Some(slot) = values.get_mut(head) {
                *slot = Value::Object(map);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_rules() {
        let rule = |raw: Value| {
            let parsed = parse(&raw);
            (parsed.name, parsed.parameters)
        };
        assert_eq!(rule(json!("required")), ("Required".to_owned(), vec![]));
        assert_eq!(rule(json!(" max:5")), ("Max".to_owned(), vec!["5".to_owned()]));
        assert_eq!(
            rule(json!("in:a,\"b,c\",d")),
            ("In".to_owned(), vec!["a".to_owned(), "b,c".to_owned(), "d".to_owned()])
        );
        assert_eq!(
            rule(json!("regex:/^(a|b),c$/")),
            ("Regex".to_owned(), vec!["/^(a|b),c$/".to_owned()])
        );
        assert_eq!(
            rule(json!("required_if:x,1")),
            ("RequiredIf".to_owned(), vec!["x".to_owned(), "1".to_owned()])
        );
        assert_eq!(rule(json!("int")).0, "Integer");
        assert_eq!(rule(json!("bool")).0, "Boolean");
        assert_eq!(
            rule(json!(["between", 1, 2])),
            ("Between".to_owned(), vec!["1".to_owned(), "2".to_owned()])
        );
        assert_eq!(rule(json!({"a": "x"})).0, "");
        assert_eq!(rule(json!(null)).0, "");
        assert_eq!(rule(json!(5)).0, "5");
        assert_eq!(rule(json!("required|email")).0, "Required|email");
    }

    #[test]
    fn splits_csv() {
        assert_eq!(str_getcsv(""), vec![String::new()]);
        assert_eq!(str_getcsv("a,,b"), vec!["a", "", "b"]);
        assert_eq!(str_getcsv("\"a\"\"b\",c"), vec!["a\"b", "c"]);
        assert_eq!(str_getcsv("\"a\\\"b\""), vec!["a\\\"b"]);
        assert_eq!(str_getcsv(" \"q\""), vec!["q"]);
        assert_eq!(str_getcsv("x\"y"), vec!["x\"y"]);
        assert_eq!(str_getcsv(" \"q\" ,a"), vec!["q ", "a"]);
    }

    #[test]
    fn forgets_paths() {
        let mut values = json!({"a": {"b": 1, "c": 2}, "l": [1, 2], "x.y": 3})
            .as_object()
            .cloned()
            .unwrap();
        forget(&mut values, "a.b");
        forget(&mut values, "l.0");
        forget(&mut values, "x.y");
        forget(&mut values, "nope.deeper");
        forget(&mut values, "lonely");
        assert_eq!(Value::Object(values), json!({"a": {"c": 2}, "l": {"1": 2}}));
    }
}
