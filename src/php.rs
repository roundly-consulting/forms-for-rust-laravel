//! The PHP semantics the twin's goldens pin: numeric strings, `filter_var`, string casts, loose
//! `==` comparison, `blank()`, over JSON values (what PHP's `json_decode` and a request give).

use serde_json::Value;

/// PHP's `trim()` characters.
const TRIM: &[char] = &[' ', '\t', '\n', '\r', '\0', '\x0B'];

/// The whitespace PHP's numeric strings may lead and trail with.
const NUMERIC_SPACE: &[char] = &[' ', '\t', '\n', '\r', '\x0B', '\x0C'];

/// PHP's `trim($value)`.
pub(crate) fn trim(value: &str) -> &str {
    value.trim_matches(TRIM)
}

/// The numeric body of `value` without its surrounding whitespace, when it is one: an optional
/// sign, digits with an optional fraction (or a fraction alone), an optional exponent.
fn numeric_body(value: &str) -> Option<&str> {
    let body = value.trim_matches(NUMERIC_SPACE);
    let bytes = body.as_bytes();
    let mut at = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        at += 1;
    }
    let digits_start = at;
    while bytes.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    let mut digits = at - digits_start;
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        let fraction_start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        digits += at - fraction_start;
    }
    if digits == 0 {
        return None;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let mut exponent = at + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        let exponent_start = exponent;
        while bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
            exponent += 1;
        }
        if exponent > exponent_start {
            at = exponent;
        }
    }
    (at == bytes.len()).then_some(body)
}

/// PHP's `is_numeric()` on a string.
pub(crate) fn is_numeric_str(value: &str) -> bool {
    numeric_body(value).is_some()
}

/// PHP's `is_numeric()`.
pub(crate) fn is_numeric(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::String(text) => is_numeric_str(text),
        _ => false,
    }
}

/// Laravel's `isNumeric`: PHP's, without vertical tab or form feed in a string.
pub(crate) fn laravel_numeric(value: &Value) -> bool {
    match value {
        Value::String(text) => is_numeric_str(text) && !text.contains(['\x0B', '\x0C']),
        other => is_numeric(other),
    }
}

/// The number a numeric value holds (`None` for anything else).
pub(crate) fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => numeric_body(text).and_then(|body| body.parse::<f64>().ok()),
        _ => None,
    }
}

/// The leading number of `text` (after leading whitespace) and whether it is a whole number.
fn number_prefix(text: &str) -> Option<(usize, bool)> {
    let bytes = text.as_bytes();
    let mut at = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        at += 1;
    }
    let start = at;
    while bytes.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    let mut digits = at - start;
    let mut whole = true;
    if bytes.get(at) == Some(&b'.') {
        let point = at;
        at += 1;
        let fraction = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        digits += at - fraction;
        if at == fraction && digits == 0 {
            at = point;
        } else {
            whole = false;
        }
    }
    if digits == 0 {
        return None;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let mut exponent = at + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        let exponent_start = exponent;
        while bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
            exponent += 1;
        }
        if exponent > exponent_start {
            at = exponent;
            whole = false;
        }
    }
    Some((at, whole))
}

/// PHP's `(int) $text`: the leading number, truncated, `0` when none leads.
pub(crate) fn int_cast(text: &str) -> i64 {
    let trimmed = text.trim_start_matches(NUMERIC_SPACE);
    match number_prefix(trimmed) {
        None => 0,
        Some((end, true)) => {
            let prefix = trimmed.get(..end).unwrap_or_default();
            prefix
                .parse::<i64>()
                .unwrap_or_else(|_| if prefix.starts_with('-') { i64::MIN } else { i64::MAX })
        }
        Some((end, false)) => {
            let value = trimmed.get(..end).unwrap_or_default().parse::<f64>().unwrap_or(0.0);
            // Saturating, as PHP caps an out-of-range numeric string.
            #[allow(clippy::cast_possible_truncation)]
            let truncated = if value.is_nan() { 0 } else { value.trunc() as i64 };
            truncated
        }
    }
}

/// PHP's `(int) $value` for a JSON value.
pub(crate) fn int_value(value: &Value) -> i64 {
    match value {
        Value::Null | Value::Bool(false) => 0,
        Value::Bool(true) => 1,
        Value::Number(number) => number.as_i64().unwrap_or_else(|| {
            let float = number.as_f64().unwrap_or(0.0);
            #[allow(clippy::cast_possible_truncation)]
            let truncated = if float.is_nan() { 0 } else { float.trunc() as i64 };
            truncated
        }),
        Value::String(text) => int_cast(text),
        Value::Array(items) => i64::from(!items.is_empty()),
        Value::Object(map) => i64::from(!map.is_empty()),
    }
}

/// PHP's `filter_var($value, FILTER_VALIDATE_INT)`.
pub(crate) fn filter_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|float| float.fract() == 0.0 && float.abs() < 9.2e18)
                .map(|float| {
                    // In range and whole, so the cast is exact.
                    #[allow(clippy::cast_possible_truncation)]
                    let int = float as i64;
                    int
                })
        }),
        Value::Bool(true) => Some(1),
        Value::String(text) => filter_int_str(text),
        _ => None,
    }
}

/// PHP's `filter_var($text, FILTER_VALIDATE_INT)`: an optional sign and digits without a leading
/// zero, inside surrounding whitespace, within `i64`.
pub(crate) fn filter_int_str(text: &str) -> Option<i64> {
    let body = text.trim_matches(&[' ', '\t', '\n', '\r', '\x0B'][..]);
    let digits = body.strip_prefix(['+', '-']).unwrap_or(body);
    if digits.is_empty()
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
        || (digits.len() > 1 && digits.starts_with('0'))
    {
        return None;
    }
    body.strip_prefix('+').unwrap_or(body).parse::<i64>().ok()
}

/// PHP's `filter_var($value, FILTER_VALIDATE_BOOLEAN, FILTER_NULL_ON_FAILURE)` on a scalar.
pub(crate) fn filter_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Number(_) | Value::String(_) => {
            let text = string(value).to_ascii_lowercase();
            match text.trim_matches(&[' ', '\t', '\n', '\r', '\x0B'][..]) {
                "1" | "true" | "on" | "yes" => Some(true),
                "0" | "false" | "off" | "no" | "" => Some(false),
                _ => None,
            }
        }
        _ => None,
    }
}

/// PHP's `(string) $float` (`precision = 14`).
pub(crate) fn float_string(value: f64) -> String {
    if value.is_nan() {
        return "NAN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "INF" } else { "-INF" }.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let scientific = format!("{value:.13e}");
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return value.to_string();
    };
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let negative = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let sign = if negative { "-" } else { "" };
    if !(-5..15).contains(&exponent) {
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() { "0" } else { rest };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        return format!("{sign}{first}.{rest}E{exponent_sign}{}", exponent.abs());
    }
    if exponent < 0 {
        let zeros = "0".repeat(usize::try_from(-exponent - 1).unwrap_or(0));
        return format!("{sign}0.{zeros}{digits}");
    }
    let point = usize::try_from(exponent).unwrap_or(0) + 1;
    if digits.len() <= point {
        format!("{sign}{digits}{}", "0".repeat(point - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..point], &digits[point..])
    }
}

/// PHP's `(string) $value` for a scalar (`""` for null, `"1"`/`""` for a bool); an array reads
/// `"Array"`, as PHP's notice-raising cast does.
pub(crate) fn string(value: &Value) -> String {
    match value {
        Value::Null | Value::Bool(false) => String::new(),
        Value::Bool(true) => "1".to_owned(),
        Value::Number(number) => number.as_i64().map_or_else(
            || {
                number
                    .as_u64()
                    .map_or_else(|| float_string(number.as_f64().unwrap_or(0.0)), |int| int.to_string())
            },
            |int| int.to_string(),
        ),
        Value::String(text) => text.clone(),
        Value::Array(_) | Value::Object(_) => "Array".to_owned(),
    }
}

/// PHP's `(bool) $value`.
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|float| float != 0.0),
        Value::String(text) => !(text.is_empty() || text == "0"),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// Whether the value is a PHP array (a JSON list or object).
pub(crate) const fn is_array(value: &Value) -> bool {
    matches!(value, Value::Array(_) | Value::Object(_))
}

/// The number of elements of a PHP array.
pub(crate) fn count(value: &Value) -> usize {
    match value {
        Value::Array(items) => items.len(),
        Value::Object(map) => map.len(),
        _ => 0,
    }
}

/// The elements of a PHP array, in order.
pub(crate) fn elements(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => map.values().collect(),
        _ => Vec::new(),
    }
}

/// A JSON integer as itself (signed or unsigned), `None` for a float.
fn whole(number: &serde_json::Number) -> Option<i128> {
    number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from))
}

/// PHP 8's loose `$a == $b`.
pub(crate) fn loose_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(_), _) | (_, Value::Bool(_)) => truthy(a) == truthy(b),
        (Value::Null, Value::String(text)) | (Value::String(text), Value::Null) => text.is_empty(),
        (Value::Null, _) | (_, Value::Null) => !truthy(a) && !truthy(b),
        // Two integers compare exactly (PHP's int == int), not through a float, where ids
        // past 2^53 would collapse.
        (Value::Number(x), Value::Number(y)) => match (whole(x), whole(y)) {
            (Some(x), Some(y)) => x == y,
            _ => number(a) == number(b),
        },
        (Value::Number(_), Value::String(text)) | (Value::String(text), Value::Number(_)) => {
            let numeric = if matches!(a, Value::Number(_)) { a } else { b };
            let exact = match numeric {
                Value::Number(n) => whole(n).zip(
                    text.trim_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C'])
                        .parse::<i128>()
                        .ok(),
                ),
                _ => None,
            };
            if let Some((x, y)) = exact {
                x == y
            } else if is_numeric_str(text) {
                number(numeric) == number(&Value::String(text.clone()))
            } else {
                string(numeric) == *text
            }
        }
        (Value::String(left), Value::String(right)) => {
            if is_numeric_str(left) && is_numeric_str(right) {
                number(a) == number(b)
            } else {
                left == right
            }
        }
        (Value::Array(_) | Value::Object(_), Value::Array(_) | Value::Object(_)) => array_loose_eq(a, b),
        _ => false,
    }
}

/// The entries of a PHP array: list indexes as integer keys.
fn entries(value: &Value) -> Vec<(String, &Value)> {
    match value {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item))
            .collect(),
        Value::Object(map) => map.iter().map(|(key, item)| (key.clone(), item)).collect(),
        _ => Vec::new(),
    }
}

fn array_loose_eq(a: &Value, b: &Value) -> bool {
    let (left, right) = (entries(a), entries(b));
    left.len() == right.len()
        && left
            .iter()
            .all(|(key, value)| right.iter().any(|(other, item)| other == key && loose_eq(value, item)))
}

/// PHP's `in_array($needle, $haystack)` (loose).
pub(crate) fn in_array_loose(needle: &Value, haystack: &[Value]) -> bool {
    haystack.iter().any(|item| loose_eq(needle, item))
}

/// Laravel's `blank()`.
pub(crate) fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => trim(text).is_empty(),
        Value::Number(_) | Value::Bool(_) => false,
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
    }
}

/// PHP's `mb_strlen((string) $value)`.
pub(crate) fn mb_strlen(value: &Value) -> usize {
    string(value).chars().count()
}

/// PHP's ASCII whitespace (`ucwords` delimiters, PCRE's `\s`).
const fn is_php_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C')
}

/// Laravel's `Str::snake()`: unless it is all lower-case ASCII letters, the words are capitalised
/// and joined, an underscore goes before each upper-case ASCII letter that follows a character,
/// and the whole reads in lower case.
pub(crate) fn snake(value: &str) -> String {
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return value.to_owned();
    }
    let mut capitalised = Vec::new();
    let mut word_start = true;
    for character in value.chars() {
        capitalised.push(if word_start {
            character.to_ascii_uppercase()
        } else {
            character
        });
        word_start = is_php_space(character);
    }
    let compact: Vec<char> = capitalised
        .into_iter()
        .filter(|character| !is_php_space(*character))
        .collect();
    let mut out = String::new();
    for (index, character) in compact.iter().enumerate() {
        out.push(*character);
        if *character != '\n' && compact.get(index + 1).is_some_and(char::is_ascii_uppercase) {
            out.push('_');
        }
    }
    out.to_lowercase()
}

/// Laravel's `Str::studly()`: dashes and underscores split words, each word gets an upper-case
/// first letter, and the words are joined.
pub(crate) fn studly(value: &str) -> String {
    value
        .replace(['-', '_'], " ")
        .split(is_php_space)
        .filter(|word| !word.is_empty())
        .map(ucfirst)
        .collect()
}

/// PHP's `ucfirst()`.
pub(crate) fn ucfirst(value: &str) -> String {
    let mut characters = value.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + characters.as_str()
    })
}

/// `Str::isUuid($value)`: 8-4-4-4-12 hex digits, nothing around them.
pub(crate) fn is_uuid(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn numeric_strings() {
        for numeric in ["1", " 1", "1 ", "-1.5", ".5", "5.", "1e3", "+2", "1E-2"] {
            assert!(is_numeric_str(numeric), "{numeric}");
        }
        for junk in ["", " ", "abc", "1e", "0x1A", ".", "1.2.3", "1e3x", "- 1"] {
            assert!(!is_numeric_str(junk), "{junk}");
        }
        assert!(!laravel_numeric(&json!("1\x0B")));
        assert!(laravel_numeric(&json!(1)));
        assert!(!laravel_numeric(&json!(null)));
        assert_eq!(number(&json!(" 2.5 ")), Some(2.5));
    }

    #[test]
    fn filters() {
        assert_eq!(filter_int(&json!("05")), None);
        assert_eq!(filter_int(&json!("-12")), Some(-12));
        assert_eq!(filter_int(&json!("+3")), Some(3));
        assert_eq!(filter_int(&json!(" 0 ")), Some(0));
        assert_eq!(filter_int(&json!(1.0)), Some(1));
        assert_eq!(filter_int(&json!(1.5)), None);
        assert_eq!(filter_int(&json!(true)), Some(1));
        assert_eq!(filter_int(&json!(null)), None);
        assert_eq!(filter_int(&json!("99999999999999999999")), None);
        assert_eq!(filter_bool(&json!("Yes")), Some(true));
        assert_eq!(filter_bool(&json!("")), Some(false));
        assert_eq!(filter_bool(&json!(0)), Some(false));
        assert_eq!(filter_bool(&json!("maybe")), None);
        assert_eq!(filter_bool(&json!([])), None);
    }

    #[test]
    fn float_strings() {
        assert_eq!(float_string(1.5), "1.5");
        assert_eq!(float_string(1.0), "1");
        assert_eq!(float_string(-0.0), "-0");
        assert_eq!(float_string(0.1 + 0.2), "0.3");
        assert_eq!(float_string(1e15), "1.0E+15");
        assert_eq!(float_string(1.5e-7), "1.5E-7");
        assert_eq!(float_string(0.0001), "0.0001");
        assert_eq!(float_string(123_456.0), "123456");
        assert_eq!(float_string(f64::NAN), "NAN");
        assert_eq!(float_string(f64::NEG_INFINITY), "-INF");
        assert_eq!(string(&json!(true)), "1");
        assert_eq!(string(&json!([1])), "Array");
        assert_eq!(string(&json!(u64::MAX)), u64::MAX.to_string());
    }

    #[test]
    fn loose_comparison() {
        assert!(loose_eq(&json!("1"), &json!(1)));
        assert!(loose_eq(&json!("1.0"), &json!("1")));
        assert!(!loose_eq(&json!("abc"), &json!(0)));
        assert!(loose_eq(&json!(null), &json!("")));
        assert!(!loose_eq(&json!(null), &json!("0")));
        assert!(loose_eq(&json!(null), &json!(0)));
        assert!(loose_eq(&json!(null), &json!([])));
        assert!(loose_eq(&json!(true), &json!("US")));
        assert!(loose_eq(&json!(["US"]), &json!(["US"])));
        assert!(loose_eq(&json!({"0": "US"}), &json!(["US"])));
        assert!(!loose_eq(&json!(["US"]), &json!("US")));
        // Integers past 2^53 compare exactly, as PHP's int == int does.
        assert!(!loose_eq(
            &json!(9_007_199_254_740_993_i64),
            &json!(9_007_199_254_740_992_i64)
        ));
        assert!(!loose_eq(&json!(9_007_199_254_740_993_i64), &json!("9007199254740992")));
        assert!(loose_eq(&json!(u64::MAX), &json!(" 18446744073709551615")));
        assert!(loose_eq(&json!(5), &json!(5.0)));
        assert!(in_array_loose(&json!(2), &[json!("1"), json!("2")]));
        assert!(blank(&json!("  ")));
        assert!(!blank(&json!(0)));
        assert!(blank(&json!({})));
        assert_eq!(count(&json!({"a": 1})), 1);
        assert_eq!(elements(&json!(1)).len(), 0);
        assert!(!truthy(&json!({})));
    }

    #[test]
    fn strings() {
        assert_eq!(snake("f.g1.first_name"), "f.g1.first_name");
        assert_eq!(snake("firstName"), "first_name");
        assert_eq!(ucfirst("čaj"), "Čaj");
        assert_eq!(ucfirst(""), "");
        assert_eq!(mb_strlen(&json!("čšž")), 3);
        assert_eq!(trim("\0 x \n"), "x");
        assert_eq!(int_cast(" 12abc"), 12);
        assert_eq!(int_cast("1.9"), 1);
        assert_eq!(int_cast("1e3"), 1000);
        assert_eq!(int_cast("abc"), 0);
        assert_eq!(int_cast("5."), 5);
        assert_eq!(int_cast("99999999999999999999"), i64::MAX);
        assert_eq!(int_value(&json!(2.7)), 2);
        assert_eq!(int_value(&json!(true)), 1);
        assert_eq!(int_value(&json!([1])), 1);
    }
}
