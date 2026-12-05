//! What a host hands in for a submission: the values (PHP's `$request->all()`) and the uploads by
//! field path (PHP's `$request->file()`).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use laravel::hash::PasswordHash;
use laravel::http::UploadedFile;
use serde_json::{Map, Value};

use crate::error::FormsError;

/// An uploaded file: its bytes and the client's file name (the PHP `UploadedFile`).
#[derive(Clone, PartialEq, Eq)]
pub struct Upload {
    name: String,
    bytes: Arc<Vec<u8>>,
}

impl fmt::Debug for Upload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Upload")
            .field("name", &self.name)
            .field("size", &self.bytes.len())
            .finish()
    }
}

impl Upload {
    /// An upload of `bytes` named `name` by the client.
    pub fn from_bytes(bytes: impl Into<Vec<u8>>, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            bytes: Arc::new(bytes.into()),
        }
    }

    /// Reads a request's uploaded file. Its size is bounded by the application's body limit.
    ///
    /// # Errors
    ///
    /// The temporary file can't be read.
    pub async fn from_uploaded_file(file: &UploadedFile) -> Result<Self, FormsError> {
        let bytes = file
            .bytes()
            .await
            .map_err(|error| FormsError::Framework(laravel::Error::from(error)))?;
        Ok(Self::from_bytes(bytes, file.client_name()))
    }

    /// The client's file name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The client's extension: what follows the name's last dot (PHP's
    /// `getClientOriginalExtension`).
    #[must_use]
    pub fn client_extension(&self) -> &str {
        self.name.rsplit_once('.').map_or("", |(_, extension)| extension)
    }

    /// The bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The size in bytes.
    #[must_use]
    pub fn size(&self) -> usize {
        self.bytes.len()
    }
}

/// A submission's input: the nested values, `{form: {group: {field: value}}}` as a request posts
/// them, and the uploads by their dotted field path (`contact.about.cv`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubmissionInput {
    values: Map<String, Value>,
    uploads: BTreeMap<String, Upload>,
    current_password: Option<PasswordHash>,
}

impl SubmissionInput {
    /// No values, no uploads.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The request's values: a JSON object (anything else holds no values).
    #[must_use]
    pub fn from_json(values: Value) -> Self {
        Self {
            values: match values {
                Value::Object(map) => map,
                _ => Map::new(),
            },
            uploads: BTreeMap::new(),
            current_password: None,
        }
    }

    /// The input for `form_key` from flat `group.field` values (PHP's
    /// `InteractsWithForms::formRequest`, `Arr::undot`).
    pub fn for_form<K, V>(form_key: &str, values: impl IntoIterator<Item = (K, V)>) -> Self
    where
        K: AsRef<str>,
        V: Into<Value>,
    {
        let mut nested = Value::Object(Map::new());
        for (key, value) in values {
            set(&mut nested, key.as_ref(), value.into());
        }
        let mut root = Value::Object(Map::new());
        set_key(&mut root, form_key, nested);
        Self::from_json(root)
    }

    /// Adds an upload at its dotted field path.
    #[must_use]
    pub fn with_upload(mut self, path: impl Into<String>, upload: Upload) -> Self {
        self.uploads.insert(path.into(), upload);
        self
    }

    /// The logged-in sender's password hash (`auth_password()` of the request's user), which the
    /// `current_password` rule checks a value against (PHP reads the guard's user). Without it,
    /// `current_password` fails, as it does for a guest in PHP.
    #[must_use]
    pub fn with_current_password(mut self, hash: impl Into<PasswordHash>) -> Self {
        self.current_password = Some(hash.into());
        self
    }

    /// The password hash `current_password` checks against.
    #[must_use]
    pub const fn current_password(&self) -> Option<&PasswordHash> {
        self.current_password.as_ref()
    }

    /// The values.
    #[must_use]
    pub const fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    /// The uploads, by dotted path.
    #[must_use]
    pub const fn uploads(&self) -> &BTreeMap<String, Upload> {
        &self.uploads
    }

    /// The value at a dotted path (PHP's `$request->input($path)`); a missing one is `None`.
    #[must_use]
    pub fn input(&self, path: &str) -> Option<&Value> {
        get(&self.values, path)
    }

    /// The upload at a dotted path (PHP's `$request->file($path)`).
    #[must_use]
    pub fn file(&self, path: &str) -> Option<&Upload> {
        self.uploads.get(path)
    }

    /// Everything as JSON (PHP's `$request->all()`): the values, each upload at its path as
    /// `{"upload": name}`.
    #[must_use]
    pub fn all_json(&self) -> Value {
        let mut all = Value::Object(self.values.clone());
        for (path, upload) in &self.uploads {
            set(&mut all, path, serde_json::json!({ "upload": upload.name() }));
        }
        all
    }

    pub(crate) fn remove_upload(&mut self, path: &str) {
        self.uploads.remove(path);
    }

    pub(crate) fn insert_value(&mut self, path: &str, value: Value) {
        let mut root = Value::Object(std::mem::take(&mut self.values));
        set(&mut root, path, value);
        if let Value::Object(map) = root {
            self.values = map;
        }
    }
}

/// `data_get($values, $path)` over JSON: object keys, list indexes. A literal dotted key
/// (`{"form.group.field": …}`) is never read, as neither `data_get` nor the validator (which
/// escapes dots in data keys) reads one: visibility, validation and storage see the same value.
pub(crate) fn get<'a>(values: &'a Map<String, Value>, path: &str) -> Option<&'a Value> {
    let mut segments = path.split('.');
    let mut current = values.get(segments.next()?)?;
    for segment in segments {
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// `data_set($target, $path, $value)`: creates the objects on the way, replacing scalars.
pub(crate) fn set(target: &mut Value, path: &str, value: Value) {
    let Some((head, rest)) = path.split_once('.') else {
        set_key(target, path, value);
        return;
    };
    // A list keeps its shape only for an index it holds; any other key turns it into an object
    // keyed by position, as a PHP array would read.
    let index = match target {
        Value::Array(items) => head.parse::<usize>().ok().filter(|index| *index < items.len()),
        _ => None,
    };
    if index.is_none() {
        let map = match std::mem::take(target) {
            Value::Object(map) => map,
            Value::Array(items) => items
                .into_iter()
                .enumerate()
                .map(|(index, item)| (index.to_string(), item))
                .collect(),
            _ => Map::new(),
        };
        *target = Value::Object(map);
    }
    let slot = match (target, index) {
        (Value::Array(items), Some(index)) => items.get_mut(index),
        (Value::Object(map), _) => Some(map.entry(head.to_owned()).or_insert_with(|| Value::Object(Map::new()))),
        _ => None,
    };
    if let Some(slot) = slot {
        if !matches!(slot, Value::Object(_) | Value::Array(_)) {
            *slot = Value::Object(Map::new());
        }
        set(slot, rest, value);
    }
}

fn set_key(current: &mut Value, key: &str, value: Value) {
    match current {
        Value::Object(map) => {
            map.insert(key.to_owned(), value);
        }
        Value::Array(items) => match key.parse::<usize>() {
            Ok(index) if index < items.len() => {
                if let Some(slot) = items.get_mut(index) {
                    *slot = value;
                }
            }
            _ => {
                let mut map: Map<String, Value> = std::mem::take(items)
                    .into_iter()
                    .enumerate()
                    .map(|(index, item)| (index.to_string(), item))
                    .collect();
                map.insert(key.to_owned(), value);
                *current = Value::Object(map);
            }
        },
        _ => {
            let mut map = Map::new();
            map.insert(key.to_owned(), value);
            *current = Value::Object(map);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn undots_and_reads() {
        let input = SubmissionInput::for_form("contact", [("about.name", json!("Ann")), ("about.age", json!(41))])
            .with_upload("contact.about.cv", Upload::from_bytes(b"%PDF".to_vec(), "cv.pdf"));
        assert_eq!(
            Value::Object(input.values().clone()),
            json!({"contact": {"about": {"name": "Ann", "age": 41}}})
        );
        assert_eq!(input.input("contact.about.name"), Some(&json!("Ann")));
        assert_eq!(input.input("contact.about.missing"), None);
        assert_eq!(input.file("contact.about.cv").map(Upload::name), Some("cv.pdf"));
        assert_eq!(
            input.file("contact.about.cv").map(Upload::client_extension),
            Some("pdf")
        );
        assert_eq!(
            input.all_json(),
            json!({"contact": {"about": {"name": "Ann", "age": 41, "cv": {"upload": "cv.pdf"}}}})
        );
        assert!(format!("{:?}", input.file("contact.about.cv")).contains("size: 4"));
        assert_eq!(Upload::from_bytes(Vec::new(), "noext").client_extension(), "");
    }

    #[test]
    fn sets_through_lists_and_scalars() {
        let mut value = json!({"a": ["x", "y"], "s": "scalar"});
        set(&mut value, "a.1", json!("z"));
        set(&mut value, "a.k", json!(1));
        set(&mut value, "s.deep.er", json!(true));
        set(&mut value, "l.0", json!(1));
        assert_eq!(
            value,
            json!({"a": {"0": "x", "1": "z", "k": 1}, "s": {"deep": {"er": true}}, "l": {"0": 1}})
        );
        let mut list = json!([[1], 2]);
        set(&mut list, "0.0", json!(9));
        set(&mut list, "1.x", json!(3));
        assert_eq!(list, json!([[9], {"x": 3}]));
        let mut scalar = json!(5);
        set(&mut scalar, "a", json!(1));
        assert_eq!(scalar, json!({"a": 1}));
        let map = json!({"a.b": 1, "l": [0, {"x": 2}]});
        let map = map.as_object().unwrap();
        // A literal dotted key is not read (PHP's `data_get`).
        assert_eq!(get(map, "a.b"), None);
        assert_eq!(get(map, "l.1.x"), Some(&json!(2)));
        assert_eq!(get(map, "l.x"), None);
        assert_eq!(get(map, "a.b.c"), None);
        let mut input = SubmissionInput::from_json(json!("not an object"));
        input.insert_value("f.g.a", json!(1));
        assert_eq!(input.input("f.g.a"), Some(&json!(1)));
    }
}
