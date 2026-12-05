//! A form's live structure as the actions read it (the PHP `$form->fields`): its live groups,
//! and the live fields of those groups in the order PHP's through-relation returns them; with
//! each field's input path and its visibility (the PHP `Field::isVisible`).

use std::collections::HashMap;

use serde_json::Value;

use crate::error::FormsError;
use crate::models::{Field, Form, Group};
use crate::php;

/// A form with its live groups and fields.
#[derive(Debug, Clone)]
pub(crate) struct Layout {
    pub(crate) form: Form,
    groups: HashMap<i64, Group>,
    pub(crate) fields: Vec<Field>,
}

impl Layout {
    /// Loads `form`'s groups and the live fields of its live groups.
    pub(crate) async fn load(form: &Form) -> Result<Self, FormsError> {
        // Trashed groups too: a field's path names its group even once the group is trashed
        // (PHP's `Field::group()` is `withTrashed()`); only live groups' fields are laid out.
        let groups: Vec<Group> = Group::query().filter(Group::form_id.eq(form.id)).get().await?;
        let ids: Vec<i64> = groups
            .iter()
            .filter(|group| group.deleted_at.is_none())
            .map(|group| group.id)
            .collect();
        let mut fields: Vec<Field> = if ids.is_empty() {
            Vec::new()
        } else {
            Field::query()
                .filter(Field::group_id.is_in(ids) & Field::kept())
                .get()
                .await?
        };
        // The through-relation's rows come in the unique index's order on the twin's tables.
        fields.sort_by(|a, b| (a.group_id, &a.key, a.id).cmp(&(b.group_id, &b.key, b.id)));
        Ok(Self {
            form: form.clone(),
            groups: groups.into_iter().map(|group| (group.id, group)).collect(),
            fields,
        })
    }

    /// The group of `field`.
    pub(crate) fn group_of(&self, field: &Field) -> Option<&Group> {
        self.groups.get(&field.group_id)
    }

    /// The field's input path: `form.group.field`.
    pub(crate) fn path(&self, field: &Field) -> String {
        let group = self.group_of(field).map_or("", |group| group.key.as_str());
        field.path_in(&self.form.key, group)
    }

    /// Whether `field` shows for `input` (`$request->all()`): every condition it holds matches.
    /// A condition that isn't an object or names no field is skipped.
    pub(crate) fn is_visible(&self, field: &Field, input: &Value) -> bool {
        let Some(conditions) = field.conditions.as_ref() else {
            return true;
        };
        for condition in php::elements(conditions) {
            let Value::Object(condition) = condition else {
                continue;
            };
            let Some(reference) = condition.get("field").filter(|value| !value.is_null()) else {
                continue;
            };
            if matches!(reference, Value::Array(_) | Value::Object(_)) {
                continue;
            }
            let path = self.condition_path(field, &php::string(reference));
            let actual = data_get(input, &path).cloned().unwrap_or(Value::Null);
            let operator = condition
                .get("operator")
                .filter(|value| !value.is_null())
                .map_or_else(|| "=".to_owned(), php::string);
            let expected = condition.get("value").cloned().unwrap_or(Value::Null);
            if !matches(&actual, &operator, &expected) {
                return false;
            }
        }
        true
    }

    /// The input path a condition's reference points at: `group.field` within the form; a bare
    /// key is the field of that key in the field's own group first, then by group order and key.
    fn condition_path(&self, field: &Field, reference: &str) -> String {
        if reference.contains('.') {
            return format!("{}.{reference}", self.form.key);
        }
        let mut candidates: Vec<(&Field, &Group)> = self
            .fields
            .iter()
            .filter(|candidate| candidate.key == reference)
            .filter_map(|candidate| self.group_of(candidate).map(|group| (candidate, group)))
            .collect();
        candidates.sort_by_key(|(candidate, _)| candidate.id);
        candidates.sort_by(|(a, group_a), (b, group_b)| {
            (b.group_id == field.group_id)
                .cmp(&(a.group_id == field.group_id))
                .then(group_a.order.cmp(&group_b.order))
                .then(a.group_id.cmp(&b.group_id))
        });
        let group = candidates
            .first()
            .map(|(_, group)| *group)
            .or_else(|| self.group_of(field));
        let group_key = group.map_or("", |group| group.key.as_str());
        format!("{}.{group_key}.{reference}", self.form.key)
    }
}

/// `data_get($target, $path)`: object keys and list indexes, segment by segment.
pub(crate) fn data_get<'a>(target: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = target;
    for segment in path.split('.') {
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// The PHP `matchesCondition`: loose comparisons, as `==` and `in_array` make them.
fn matches(actual: &Value, operator: &str, expected: &Value) -> bool {
    match operator {
        "!=" => !php::loose_eq(actual, expected),
        "in" => is_list(expected) && php::in_array_loose(actual, &owned(expected)),
        "not_in" => is_list(expected) && !php::in_array_loose(actual, &owned(expected)),
        "filled" => !php::blank(actual),
        "empty" => php::blank(actual),
        _ => php::loose_eq(actual, expected),
    }
}

const fn is_list(value: &Value) -> bool {
    matches!(value, Value::Array(_) | Value::Object(_))
}

fn owned(value: &Value) -> Vec<Value> {
    php::elements(value).into_iter().cloned().collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_paths() {
        let value = json!({"f": {"g": {"a": 1}, "l": [0, 2]}});
        assert_eq!(data_get(&value, "f.g.a"), Some(&json!(1)));
        assert_eq!(data_get(&value, "f.l.1"), Some(&json!(2)));
        assert_eq!(data_get(&value, "f.l.x"), None);
        assert_eq!(data_get(&value, "f.g.a.b"), None);
        assert!(matches(&json!("US"), "in", &json!({"a": "US"})));
        assert!(!matches(&json!("US"), "in", &json!("US")));
        assert!(!matches(&json!("US"), "not_in", &json!("US")));
    }
}
