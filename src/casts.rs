//! Reading a stored raw value back as its field's type (the PHP `Field::castStoredValue`): a
//! value that doesn't convert stays as stored. Pinned by `casts.json`.

use attributes_for_rust_laravel::{AttributeType, AttributeValue};
use serde_json::Value;

use crate::php;

/// A JSON value as it is: text, a number, a flag or an array.
pub(crate) fn raw(value: &Value) -> AttributeValue {
    match value {
        Value::Null => AttributeValue::Null,
        Value::Bool(flag) => AttributeValue::Bool(*flag),
        Value::Number(number) => number.as_i64().map_or_else(
            || AttributeValue::Float(number.as_f64().unwrap_or(0.0)),
            AttributeValue::Int,
        ),
        Value::String(text) => AttributeValue::String(text.clone()),
        Value::Array(_) | Value::Object(_) => AttributeValue::Array(value.clone()),
    }
}

/// `raw` read back as `kind`, or as stored when it doesn't convert.
pub(crate) fn cast(kind: AttributeType, value: &Value) -> AttributeValue {
    if value.is_null() {
        return AttributeValue::Null;
    }
    convert(kind, value).unwrap_or_else(|| raw(value))
}

fn convert(kind: AttributeType, value: &Value) -> Option<AttributeValue> {
    match kind {
        AttributeType::String => None,
        AttributeType::Integer => match value {
            Value::Number(number) if number.is_i64() => number.as_i64().map(AttributeValue::Int),
            Value::Number(number) => number
                .as_f64()
                .filter(|float| float.floor() == *float && float.abs() < 9.2e18)
                .map(|float| {
                    // Whole and in range, so the cast is exact.
                    #[allow(clippy::cast_possible_truncation)]
                    let int = float as i64;
                    AttributeValue::Int(int)
                }),
            Value::String(text) => php::filter_int_str(text).map(AttributeValue::Int),
            _ => None,
        },
        AttributeType::Float => match value {
            Value::Number(_) => php::number(value).map(AttributeValue::Float),
            Value::String(text) if php::is_numeric_str(text) => php::number(value).map(AttributeValue::Float),
            _ => None,
        },
        AttributeType::Boolean => match value {
            Value::Bool(flag) => Some(AttributeValue::Bool(*flag)),
            Value::Number(_) | Value::String(_) => php::filter_bool(value).map(AttributeValue::Bool),
            _ => None,
        },
        AttributeType::Array => match value {
            Value::Array(_) | Value::Object(_) => Some(AttributeValue::Array(value.clone())),
            Value::String(text) => match serde_json::from_str::<Value>(text) {
                Ok(decoded @ (Value::Array(_) | Value::Object(_))) => Some(AttributeValue::Array(decoded)),
                _ => None,
            },
            _ => None,
        },
        AttributeType::DateTime => match value {
            Value::String(text) if !php::trim(text).is_empty() => exponent_date(text)
                .or_else(|| AttributeValue::String(text.clone()).date())
                .map(AttributeValue::DateTime),
            _ => None,
        },
    }
}

/// `Carbon::parse` of a numeric string with an exponent (`1e3`): Carbon reads a numeric string
/// as `@<string>`, and PHP's parser takes `@1` as the timestamp and the exponent's digits as
/// seconds added in the timestamp's direction, its own sign ignored (`1e3` and `1e-3` are
/// 00:00:04, `-1e3` is 23:59:56 the day before).
fn exponent_date(text: &str) -> Option<laravel::time::ZonedDateTime> {
    if !php::is_numeric_str(text) {
        return None;
    }
    let number = text
        .trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C'])
        .trim_end();
    let (mantissa, exponent) = number.split_once(['e', 'E'])?;
    let seconds: f64 = mantissa.parse().ok()?;
    let added: f64 = exponent.trim_start_matches(['+', '-']).parse::<u32>().ok()?.into();
    let total = if mantissa.starts_with('-') {
        seconds - added
    } else {
        seconds + added
    };
    let micros = (total * 1_000_000.0).round();
    if !micros.is_finite() || micros.abs() > 9.0e18 {
        return None;
    }
    // Finite and in range, so the cast is exact to the microsecond.
    #[allow(clippy::cast_possible_truncation)]
    let micros = micros as i64;
    laravel::time::Timestamp::from_microsecond(micros)
        .ok()
        .map(|instant| instant.to_zoned_datetime(laravel::time::tz::TimeZone::UTC))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn converts_or_keeps() {
        assert_eq!(cast(AttributeType::Integer, &json!(null)), AttributeValue::Null);
        assert_eq!(cast(AttributeType::Integer, &json!(-0.0)), AttributeValue::Int(0));
        assert_eq!(cast(AttributeType::Integer, &json!(1.5)), AttributeValue::Float(1.5));
        assert_eq!(
            cast(AttributeType::Integer, &json!("05")),
            AttributeValue::String("05".to_owned())
        );
        assert_eq!(cast(AttributeType::Float, &json!(" 12")), AttributeValue::Float(12.0));
        assert_eq!(cast(AttributeType::Float, &json!(true)), AttributeValue::Bool(true));
        assert_eq!(cast(AttributeType::Boolean, &json!("off")), AttributeValue::Bool(false));
        assert_eq!(
            cast(AttributeType::Boolean, &json!([])),
            AttributeValue::Array(json!([]))
        );
        assert_eq!(
            cast(AttributeType::Array, &json!("[1")),
            AttributeValue::String("[1".to_owned())
        );
        assert_eq!(
            cast(AttributeType::Array, &json!("{\"k\":1}")),
            AttributeValue::Array(json!({"k": 1}))
        );
        assert_eq!(
            cast(AttributeType::DateTime, &json!("  ")),
            AttributeValue::String("  ".to_owned())
        );
        assert_eq!(cast(AttributeType::String, &json!(5)), AttributeValue::Int(5));
        let second = |text: &str| match cast(AttributeType::DateTime, &json!(text)) {
            AttributeValue::DateTime(date) => Some(date.timestamp().as_microsecond()),
            _ => None,
        };
        assert_eq!(second("1e3"), Some(4_000_000));
        assert_eq!(second("1e-3"), Some(4_000_000));
        assert_eq!(second("-1e3"), Some(-4_000_000));
        assert_eq!(second("1.5e3"), Some(4_500_000));
        assert_eq!(second(" 0e5"), Some(5_000_000));
        assert_eq!(second("1e3x"), None);
    }
}
