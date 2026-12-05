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
                .filter(|float| float.fract() == 0.0 && float.abs() < 9.2e18)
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
            // attributes-for-rust-laravel reads dates as `Carbon::parse` does, exponent numbers
            // (`1e3`) included, so both twins share one reading.
            Value::String(text) if !php::trim(text).is_empty() => AttributeValue::String(text.clone())
                .date()
                .map(AttributeValue::DateTime),
            _ => None,
        },
    }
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
