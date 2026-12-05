//! The messages: a field's own, the application's `validation` language lines, then Laravel's
//! English ones (`lang/en/validation.php`, embedded), with Laravel's placeholder replacements.

use package_toolkit_for_rust_laravel::{locale, translation};
use serde_json::Value;

use super::{Item, Validator};
use crate::php;

/// Laravel's `lang/en/validation.php`, flattened.
const ENGLISH: &[(&str, &str)] = &[
    ("accepted", "The :attribute field must be accepted."),
    (
        "accepted_if",
        "The :attribute field must be accepted when :other is :value.",
    ),
    ("active_url", "The :attribute field must be a valid URL."),
    ("after", "The :attribute field must be a date after :date."),
    (
        "after_or_equal",
        "The :attribute field must be a date after or equal to :date.",
    ),
    ("alpha", "The :attribute field must only contain letters."),
    (
        "alpha_dash",
        "The :attribute field must only contain letters, numbers, dashes, and underscores.",
    ),
    (
        "alpha_num",
        "The :attribute field must only contain letters and numbers.",
    ),
    ("any_of", "The :attribute field is invalid."),
    ("array", "The :attribute field must be an array."),
    (
        "array_keys",
        "The :attribute field must only contain the following keys: :values.",
    ),
    (
        "ascii",
        "The :attribute field must only contain single-byte alphanumeric characters and symbols.",
    ),
    ("base64", "The :attribute field must be a valid Base64 string."),
    ("before", "The :attribute field must be a date before :date."),
    (
        "before_or_equal",
        "The :attribute field must be a date before or equal to :date.",
    ),
    (
        "between.array",
        "The :attribute field must have between :min and :max items.",
    ),
    (
        "between.file",
        "The :attribute field must be between :min and :max kilobytes.",
    ),
    ("between.numeric", "The :attribute field must be between :min and :max."),
    (
        "between.string",
        "The :attribute field must be between :min and :max characters.",
    ),
    ("boolean", "The :attribute field must be true or false."),
    ("can", "The :attribute field contains an unauthorized value."),
    ("confirmed", "The :attribute field confirmation does not match."),
    ("contains", "The :attribute field is missing a required value."),
    ("current_password", "The password is incorrect."),
    ("date", "The :attribute field must be a valid date."),
    ("date_equals", "The :attribute field must be a date equal to :date."),
    ("date_format", "The :attribute field must match the format :format."),
    ("decimal", "The :attribute field must have :decimal decimal places."),
    ("declined", "The :attribute field must be declined."),
    (
        "declined_if",
        "The :attribute field must be declined when :other is :value.",
    ),
    ("different", "The :attribute field and :other must be different."),
    ("digits", "The :attribute field must be :digits digits."),
    (
        "digits_between",
        "The :attribute field must be between :min and :max digits.",
    ),
    ("dimensions", "The :attribute field has invalid image dimensions."),
    ("distinct", "The :attribute field has a duplicate value."),
    (
        "doesnt_contain",
        "The :attribute field must not contain any of the following: :values.",
    ),
    (
        "doesnt_end_with",
        "The :attribute field must not end with one of the following: :values.",
    ),
    (
        "doesnt_start_with",
        "The :attribute field must not start with one of the following: :values.",
    ),
    ("email", "The :attribute field must be a valid email address."),
    ("encoding", "The :attribute field must be encoded in :encoding."),
    (
        "ends_with",
        "The :attribute field must end with one of the following: :values.",
    ),
    ("enum", "The selected :attribute is invalid."),
    ("exists", "The selected :attribute is invalid."),
    (
        "extensions",
        "The :attribute field must have one of the following extensions: :values.",
    ),
    ("file", "The :attribute field must be a file."),
    ("filled", "The :attribute field must have a value."),
    ("gt.array", "The :attribute field must have more than :value items."),
    ("gt.file", "The :attribute field must be greater than :value kilobytes."),
    ("gt.numeric", "The :attribute field must be greater than :value."),
    (
        "gt.string",
        "The :attribute field must be greater than :value characters.",
    ),
    ("gte.array", "The :attribute field must have :value items or more."),
    (
        "gte.file",
        "The :attribute field must be greater than or equal to :value kilobytes.",
    ),
    (
        "gte.numeric",
        "The :attribute field must be greater than or equal to :value.",
    ),
    (
        "gte.string",
        "The :attribute field must be greater than or equal to :value characters.",
    ),
    ("hex_color", "The :attribute field must be a valid hexadecimal color."),
    ("image", "The :attribute field must be an image."),
    ("in", "The selected :attribute is invalid."),
    ("in_array", "The :attribute field must exist in :other."),
    (
        "in_array_keys",
        "The :attribute field must contain at least one of the following keys: :values.",
    ),
    ("integer", "The :attribute field must be an integer."),
    ("ip", "The :attribute field must be a valid IP address."),
    ("ipv4", "The :attribute field must be a valid IPv4 address."),
    ("ipv6", "The :attribute field must be a valid IPv6 address."),
    ("json", "The :attribute field must be a valid JSON string."),
    ("list", "The :attribute field must be a list."),
    ("lowercase", "The :attribute field must be lowercase."),
    ("lt.array", "The :attribute field must have less than :value items."),
    ("lt.file", "The :attribute field must be less than :value kilobytes."),
    ("lt.numeric", "The :attribute field must be less than :value."),
    ("lt.string", "The :attribute field must be less than :value characters."),
    (
        "lte.array",
        "The :attribute field must not have more than :value items.",
    ),
    (
        "lte.file",
        "The :attribute field must be less than or equal to :value kilobytes.",
    ),
    (
        "lte.numeric",
        "The :attribute field must be less than or equal to :value.",
    ),
    (
        "lte.string",
        "The :attribute field must be less than or equal to :value characters.",
    ),
    ("mac_address", "The :attribute field must be a valid MAC address."),
    ("max.array", "The :attribute field must not have more than :max items."),
    (
        "max.file",
        "The :attribute field must not be greater than :max kilobytes.",
    ),
    ("max.numeric", "The :attribute field must not be greater than :max."),
    (
        "max.string",
        "The :attribute field must not be greater than :max characters.",
    ),
    (
        "max_digits",
        "The :attribute field must not have more than :max digits.",
    ),
    ("mimes", "The :attribute field must be a file of type: :values."),
    ("mimetypes", "The :attribute field must be a file of type: :values."),
    ("min.array", "The :attribute field must have at least :min items."),
    ("min.file", "The :attribute field must be at least :min kilobytes."),
    ("min.numeric", "The :attribute field must be at least :min."),
    ("min.string", "The :attribute field must be at least :min characters."),
    ("min_digits", "The :attribute field must have at least :min digits."),
    ("missing", "The :attribute field must be missing."),
    (
        "missing_if",
        "The :attribute field must be missing when :other is :value.",
    ),
    (
        "missing_unless",
        "The :attribute field must be missing unless :other is :value.",
    ),
    (
        "missing_with",
        "The :attribute field must be missing when :values is present.",
    ),
    (
        "missing_with_all",
        "The :attribute field must be missing when :values are present.",
    ),
    ("multiple_of", "The :attribute field must be a multiple of :value."),
    ("not_in", "The selected :attribute is invalid."),
    ("not_regex", "The :attribute field format is invalid."),
    ("numeric", "The :attribute field must be a number."),
    (
        "password.letters",
        "The :attribute field must contain at least one letter.",
    ),
    (
        "password.mixed",
        "The :attribute field must contain at least one uppercase and one lowercase letter.",
    ),
    (
        "password.numbers",
        "The :attribute field must contain at least one number.",
    ),
    (
        "password.symbols",
        "The :attribute field must contain at least one symbol.",
    ),
    (
        "password.uncompromised",
        "The given :attribute has appeared in a data leak. Please choose a different :attribute.",
    ),
    ("present", "The :attribute field must be present."),
    (
        "present_if",
        "The :attribute field must be present when :other is :value.",
    ),
    (
        "present_unless",
        "The :attribute field must be present unless :other is :value.",
    ),
    (
        "present_with",
        "The :attribute field must be present when :values is present.",
    ),
    (
        "present_with_all",
        "The :attribute field must be present when :values are present.",
    ),
    ("prohibited", "The :attribute field is prohibited."),
    (
        "prohibited_if",
        "The :attribute field is prohibited when :other is :value.",
    ),
    (
        "prohibited_if_accepted",
        "The :attribute field is prohibited when :other is accepted.",
    ),
    (
        "prohibited_if_declined",
        "The :attribute field is prohibited when :other is declined.",
    ),
    (
        "prohibited_unless",
        "The :attribute field is prohibited unless :other is in :values.",
    ),
    ("prohibits", "The :attribute field prohibits :other from being present."),
    ("regex", "The :attribute field format is invalid."),
    ("required", "The :attribute field is required."),
    (
        "required_array_keys",
        "The :attribute field must contain entries for: :values.",
    ),
    ("required_if", "The :attribute field is required when :other is :value."),
    (
        "required_if_accepted",
        "The :attribute field is required when :other is accepted.",
    ),
    (
        "required_if_declined",
        "The :attribute field is required when :other is declined.",
    ),
    (
        "required_unless",
        "The :attribute field is required unless :other is in :values.",
    ),
    (
        "required_with",
        "The :attribute field is required when :values is present.",
    ),
    (
        "required_with_all",
        "The :attribute field is required when :values are present.",
    ),
    (
        "required_without",
        "The :attribute field is required when :values is not present.",
    ),
    (
        "required_without_all",
        "The :attribute field is required when none of :values are present.",
    ),
    ("same", "The :attribute field must match :other."),
    ("size.array", "The :attribute field must contain :size items."),
    ("size.file", "The :attribute field must be :size kilobytes."),
    ("size.numeric", "The :attribute field must be :size."),
    ("size.string", "The :attribute field must be :size characters."),
    (
        "starts_with",
        "The :attribute field must start with one of the following: :values.",
    ),
    ("string", "The :attribute field must be a string."),
    ("timezone", "The :attribute field must be a valid timezone."),
    ("unique", "The :attribute has already been taken."),
    ("uploaded", "The :attribute failed to upload."),
    ("uppercase", "The :attribute field must be uppercase."),
    ("url", "The :attribute field must be a valid URL."),
    ("ulid", "The :attribute field must be a valid ULID."),
    ("uuid", "The :attribute field must be a valid UUID."),
];

/// The size rules, whose message depends on what is measured.
pub(super) const SIZE_RULES: &[&str] = &["Size", "Between", "Min", "Max", "Gt", "Lt", "Gte", "Lte"];

/// `$translator->get($key)` for a `validation.*` line: the application's (current locale, then
/// the fallback one), then Laravel's English; `None` without one.
pub(super) fn line(key: &str) -> Option<String> {
    if let Some(line) = translation::get_in(&locale::current(), key) {
        return Some(line);
    }
    let item = key.strip_prefix("validation.")?;
    ENGLISH
        .iter()
        .find(|(name, _)| *name == item)
        .map(|(_, message)| (*message).to_owned())
}

/// `str_replace($search, $replace, $subject)` with pairs, one after the other.
fn replace_all(message: &str, pairs: &[(&str, &str)]) -> String {
    let mut message = message.to_owned();
    for (search, value) in pairs {
        if !search.is_empty() {
            message = message.replace(search, value);
        }
    }
    message
}

fn upper(value: &str) -> String {
    value.to_uppercase()
}

/// Laravel's `replaceWhileKeepingCase`: `:name`, `:NAME`, `:Name` for each placeholder.
fn keep_case(message: &str, mapping: &[(&str, String)]) -> String {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for (name, value) in mapping {
        pairs.push((format!(":{name}"), value.clone()));
        pairs.push((format!(":{}", upper(name)), upper(value)));
        pairs.push((format!(":{}", php::ucfirst(name)), php::ucfirst(value)));
    }
    let borrowed: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(search, value)| (search.as_str(), value.as_str()))
        .collect();
    replace_all(message, &borrowed)
}

/// `:values`, `:VALUES`, `:Values` from a list joined by `glue`.
fn values_placeholders(message: &str, placeholder: &str, values: &[String], glue: &str) -> String {
    let joined = values.join(glue);
    let capitalised: Vec<String> = values.iter().map(|value| php::ucfirst(value)).collect();
    replace_all(
        message,
        &[
            (&format!(":{placeholder}"), &joined),
            (&format!(":{}", upper(placeholder)), &upper(&joined)),
            (&format!(":{}", php::ucfirst(placeholder)), &capitalised.join(glue)),
        ],
    )
}

/// The English ordinal of a position (`Number::ordinal`, whose locale stays `en`).
fn ordinal(value: i64) -> String {
    let suffix = match (value % 10, value % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{value}{suffix}")
}

const POSITION_WORDS: [&str; 10] = [
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
];

/// `str_ireplace($search, $replace, $subject)` for ASCII placeholders.
fn replace_ignoring_case(message: &str, search: &str, value: &str) -> String {
    let lower = message.to_ascii_lowercase();
    let needle = search.to_ascii_lowercase();
    if needle.is_empty() || !lower.contains(&needle) {
        return message.to_owned();
    }
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = lower.get(at..).and_then(|rest| rest.find(&needle)) {
        out.push_str(message.get(at..at + found).unwrap_or_default());
        out.push_str(value);
        at += found + needle.len();
    }
    out.push_str(message.get(at..).unwrap_or_default());
    out
}

impl Validator {
    /// The `:attribute` text for a path: the field's name, the application's
    /// `validation.attributes` line, or the path in words.
    pub(super) fn displayable_attribute(&self, attribute: &str) -> String {
        if let Some(name) = self.local_attribute(attribute).filter(|name| truthy_text(name)) {
            return name;
        }
        if let Some(name) = line(&format!("validation.attributes.{attribute}")).filter(|name| truthy_text(name)) {
            return name;
        }
        php::snake(attribute).replace('_', " ")
    }

    fn local_attribute(&self, attribute: &str) -> Option<String> {
        if let Some(name) = self.attributes.get(attribute) {
            return Some(name.clone());
        }
        self.attributes
            .iter()
            .find_map(|(key, name)| (key.contains('*') && wildcard_matches(key, attribute)).then(|| name.clone()))
    }

    /// `getDisplayableValue`: the application's `validation.values` line, else the value as text.
    pub(super) fn displayable_value(&self, attribute: &str, value: &Value) -> String {
        if php::is_array(value) {
            return "array".to_owned();
        }
        let text = php::string(value);
        if let Some(line) = line(&format!("validation.values.{attribute}.{text}")) {
            return line;
        }
        match value {
            Value::Bool(flag) => if *flag { "true" } else { "false" }.to_owned(),
            Value::Null => "empty".to_owned(),
            _ => text,
        }
    }

    fn displayable_parameter(&self, attribute: &str, parameter: &str) -> String {
        self.displayable_value(attribute, &Value::String(parameter.to_owned()))
    }

    fn attribute_list(&self, parameters: &[String]) -> Vec<String> {
        parameters
            .iter()
            .map(|parameter| self.displayable_attribute(parameter))
            .collect()
    }

    /// `getAttributeType`: what a size rule measures.
    pub(super) fn attribute_type(&self, attribute: &str) -> &'static str {
        let numeric: Vec<&str> = self.numeric_rules.iter().map(String::as_str).collect();
        if self.has_rule(attribute, &numeric) {
            "numeric"
        } else if self.has_rule(attribute, &["Array", "List"]) {
            "array"
        } else if matches!(self.item(attribute), Item::File(_)) {
            "file"
        } else {
            "string"
        }
    }

    /// `getMessage`: the field's own message, the application's custom line, the size line, the
    /// rule's line, or the key.
    pub(super) fn message(&self, attribute: &str, rule: &str) -> String {
        let lower = php::snake(rule);
        let is_size = SIZE_RULES.contains(&rule);
        if let Some(message) = self.inline_message(attribute, &lower) {
            return message;
        }
        let custom = format!("validation.custom.{attribute}.{lower}");
        let candidates = if is_size {
            vec![format!("{custom}.{}", self.attribute_type(attribute)), custom]
        } else {
            vec![custom]
        };
        for key in &candidates {
            if let Some(message) = line(key).or_else(|| wildcard_custom(key)) {
                return message;
            }
        }
        if is_size {
            let key = format!("validation.{lower}.{}", self.attribute_type(attribute));
            return line(&key).unwrap_or(key);
        }
        let key = format!("validation.{lower}");
        line(&key).unwrap_or(key)
    }

    /// `getInlineMessage` / `getFromLocalArray` over the fields' messages.
    fn inline_message(&self, attribute: &str, lower: &str) -> Option<String> {
        let mut keys = vec![format!("{attribute}.{lower}"), lower.to_owned(), attribute.to_owned()];
        if self.attribute_type(attribute) != "file" {
            let short = format!("{attribute}.{}", php::snake(lower));
            if !keys.contains(&short) {
                keys.push(short);
            }
        }
        keys.iter().find_map(|key| {
            self.messages
                .iter()
                .find(|(source, _)| {
                    if source.contains('*') {
                        wildcard_matches(source, key)
                    } else {
                        source == key
                    }
                })
                .map(|(_, message)| message.clone())
        })
    }

    /// `makeReplacements`: the field placeholders, then the rule's own.
    pub(super) fn make_replacements(
        &self,
        message: &str,
        attribute: &str,
        rule: &str,
        parameters: &[String],
    ) -> String {
        let shown = self.displayable_attribute(attribute);
        let mut message = replace_all(
            message,
            &[
                (":attribute", &shown),
                (":ATTRIBUTE", &upper(&shown)),
                (":Attribute", &php::ucfirst(&shown)),
            ],
        );
        if message.contains(":input") {
            let shown = match self.item(attribute) {
                Item::File(_) => None,
                Item::Value(value) if php::is_array(value) => None,
                Item::Value(value) => Some(self.displayable_value(attribute, value)),
                Item::Missing => Some(self.displayable_value(attribute, &Value::Null)),
            };
            if let Some(shown) = shown {
                message = message.replace(":input", &shown);
            }
        }
        message = position_placeholder(&message, attribute, "index", |segment| segment.to_string());
        message = position_placeholder(&message, attribute, "position", |segment| (segment + 1).to_string());
        message = position_placeholder(&message, attribute, "ordinal-position", |segment| ordinal(segment + 1));
        self.replace_rule(&message, attribute, rule, parameters)
    }

    #[allow(clippy::too_many_lines)]
    fn replace_rule(&self, message: &str, attribute: &str, rule: &str, parameters: &[String]) -> String {
        let first = parameters.first().map_or("", String::as_str);
        let in_values = || -> Vec<String> {
            parameters
                .iter()
                .map(|parameter| self.displayable_parameter(attribute, parameter))
                .collect()
        };
        match rule {
            "AcceptedIf" | "DeclinedIf" | "MissingIf" | "PresentIf" | "RequiredIf" | "ProhibitedIf" => {
                let value = self.displayable_value(first, self.item(first).value().unwrap_or(&Value::Null));
                keep_case(
                    message,
                    &[("other", self.displayable_attribute(first)), ("value", value)],
                )
            }
            "Between" | "DigitsBetween" => replace_all(
                message,
                &[(":min", first), (":max", parameters.get(1).map_or("", String::as_str))],
            ),
            "DateFormat" => replace_all(message, &[(":format", first)]),
            "Decimal" => {
                let decimal = parameters
                    .get(1)
                    .map_or_else(|| first.to_owned(), |second| format!("{first}-{second}"));
                replace_all(message, &[(":decimal", &decimal)])
            }
            "Different"
            | "Same"
            | "InArray"
            | "RequiredIfAccepted"
            | "RequiredIfDeclined"
            | "ProhibitedIfAccepted"
            | "ProhibitedIfDeclined" => keep_case(message, &[("other", self.displayable_attribute(first))]),
            "Digits" => replace_all(message, &[(":digits", first)]),
            "Encoding" => replace_all(message, &[(":encoding", first)]),
            "Extensions" | "Mimetypes" | "Mimes" => replace_all(message, &[(":values", &parameters.join(", "))]),
            "Min" | "MinDigits" => replace_all(message, &[(":min", first)]),
            "Max" | "MaxDigits" => replace_all(message, &[(":max", first)]),
            "MissingUnless" | "PresentUnless" => {
                let other = self.displayable_attribute(first);
                let value = self.displayable_parameter(first, parameters.get(1).map_or("", String::as_str));
                replace_all(message, &[(":other", &other), (":value", &value)])
            }
            "MissingWith" | "MissingWithAll" | "PresentWith" | "PresentWithAll" | "RequiredWith"
            | "RequiredWithAll" | "RequiredWithout" | "RequiredWithoutAll" => {
                values_placeholders(message, "values", &self.attribute_list(parameters), " / ")
            }
            "Prohibits" => values_placeholders(message, "other", &self.attribute_list(parameters), " / "),
            "MultipleOf" => replace_all(message, &[(":value", first)]),
            "In" | "NotIn" | "InArrayKeys" | "RequiredArrayKeys" | "EndsWith" | "DoesntEndWith" | "StartsWith"
            | "DoesntStartWith" | "DoesntContain" => values_placeholders(message, "values", &in_values(), ", "),
            "ArrayKeys" => {
                let message = values_placeholders(message, "values", &in_values(), ", ");
                let unexpected: Vec<String> = match self.item(attribute).value() {
                    Some(Value::Object(map)) => map
                        .keys()
                        .filter(|key| !parameters.contains(key))
                        .map(|key| self.displayable_parameter(attribute, key))
                        .collect(),
                    Some(Value::Array(items)) => (0..items.len())
                        .map(|index| index.to_string())
                        .filter(|key| !parameters.contains(key))
                        .map(|key| self.displayable_parameter(attribute, &key))
                        .collect(),
                    _ => Vec::new(),
                };
                keep_case(&message, &[("unexpected", unexpected.join(", "))])
            }
            "Size" => replace_all(message, &[(":size", first)]),
            "Gt" | "Lt" | "Gte" | "Lte" => match self.item(first).value() {
                None | Some(Value::Null) => replace_all(message, &[(":value", &self.displayable_attribute(first))]),
                Some(value) => {
                    let size = self.size_text(attribute, &Item::Value(value));
                    replace_all(message, &[(":value", &size)])
                }
            },
            "RequiredUnless" | "ProhibitedUnless" => {
                let other = self.displayable_attribute(first);
                let values: Vec<String> = parameters
                    .iter()
                    .skip(1)
                    .map(|value| self.displayable_parameter(first, value))
                    .collect();
                let message = replace_all(
                    message,
                    &[
                        (":other", &other),
                        (":OTHER", &upper(&other)),
                        (":Other", &php::ucfirst(&other)),
                    ],
                );
                values_placeholders(&message, "values", &values, ", ")
            }
            "Before" | "BeforeOrEqual" | "After" | "AfterOrEqual" | "DateEquals" => {
                let date = if super::dates::parse(first).is_some() {
                    self.displayable_parameter(attribute, first)
                } else {
                    self.displayable_attribute(first)
                };
                replace_all(message, &[(":date", &date)])
            }
            "Dimensions" => {
                let mut message = message.to_owned();
                for (key, value) in super::rules::named_parameters(parameters) {
                    message = message.replace(&format!(":{key}"), value.as_deref().unwrap_or_default());
                }
                message
            }
            _ => message.to_owned(),
        }
    }
}

/// Whether a PHP string is truthy (not `""` or `"0"`).
fn truthy_text(text: &str) -> bool {
    !text.is_empty() && text != "0"
}

/// A key with `*` wildcards (each standing for one segment) matching `key`.
pub(super) fn wildcard_matches(pattern: &str, key: &str) -> bool {
    let escaped = regex::escape(pattern).replace(r"\*", "([^.]*)");
    regex::Regex::new(&format!("^{escaped}\\z")).is_ok_and(|regex| regex.is_match(key))
}

/// `getWildcardCustomMessages`: an application `validation.custom` key with wildcards.
fn wildcard_custom(key: &str) -> Option<String> {
    let short = key.strip_prefix("validation.custom.")?;
    let current = locale::current();
    let mut locales = vec![current.clone()];
    let fallback = locale::fallback();
    if fallback != current {
        locales.push(fallback);
    }
    locales.iter().find_map(|locale| {
        translation::keys(translation::APP_NAMESPACE, locale, "validation")
            .into_iter()
            .filter_map(|line_key| line_key.strip_prefix("custom.").map(str::to_owned))
            .find(|custom| custom.contains('*') && wildcard_matches(custom, short))
            .and_then(|custom| translation::get_in(locale, &format!("validation.custom.{custom}")))
    })
}

/// `replaceIndexOrPositionPlaceholder`: numeric path segments for `:index`, `:first-index`, ….
fn position_placeholder(message: &str, attribute: &str, placeholder: &str, modifier: impl Fn(i64) -> String) -> String {
    let lower = message.to_ascii_lowercase();
    if !lower.contains(&format!(":{placeholder}")) && !lower.contains(&format!("-{placeholder}")) {
        return message.to_owned();
    }
    let mut message = message.to_owned();
    let mut numeric_index = 1_usize;
    for segment in attribute.split('.') {
        if php::is_numeric_str(segment) {
            let value = modifier(php::int_cast(segment));
            if numeric_index == 1 {
                message = replace_ignoring_case(&message, &format!(":{placeholder}"), &value);
            }
            if let Some(word) = POSITION_WORDS.get(numeric_index - 1) {
                message = replace_ignoring_case(&message, &format!(":{word}-{placeholder}"), &value);
            }
            numeric_index += 1;
        }
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(ordinal(1), "1st");
        assert_eq!(ordinal(12), "12th");
        assert_eq!(ordinal(23), "23rd");
        assert_eq!(ordinal(102), "102nd");
        assert_eq!(
            replace_ignoring_case("At :Index and :INDEX.", ":index", "3"),
            "At 3 and 3."
        );
        assert_eq!(
            position_placeholder("Item :position (:second-index)", "f.2.g.5", "position", |v| (v + 1)
                .to_string()),
            "Item 3 (:second-index)"
        );
        assert_eq!(
            position_placeholder("Item :second-index", "f.2.g.5", "index", |v| v.to_string()),
            "Item 5"
        );
        assert_eq!(
            position_placeholder("plain", "f.2", "index", |v| v.to_string()),
            "plain"
        );
        assert!(wildcard_matches("f.*.a", "f.g1.a"));
        assert!(!wildcard_matches("f.*.a", "f.g1.x.a"));
        assert_eq!(
            keep_case(":other/:OTHER/:Other", &[("other", "kind".to_owned())]),
            "kind/KIND/Kind"
        );
        assert_eq!(
            line("validation.required").as_deref(),
            Some("The :attribute field is required.")
        );
        assert_eq!(
            line("validation.between.array").as_deref(),
            Some("The :attribute field must have between :min and :max items.")
        );
        assert_eq!(line("validation.nope"), None);
        assert_eq!(line("other.required"), None);
        assert!(!truthy_text("0"));
    }
}
