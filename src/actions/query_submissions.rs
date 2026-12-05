use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use laravel::model::Model;

use super::create_submission::parse_uuid;
use crate::data::AssembledSubmission;
use crate::error::FormsError;
use crate::models::{Field, FormSubmission, Group, Submission};
use crate::query::SubmissionQuery;

/// Reads a form's submissions put back together (the PHP `SubmissionQuery::get`): each uuid's
/// rows as one [`AssembledSubmission`], its values typed and ordered by group then field; a field
/// key two groups share reads `group.field`.
#[derive(Debug, Clone, Copy, Default)]
pub struct QuerySubmissions;

impl QuerySubmissions {
    /// The action.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The submissions, by their first row's creation (newest first unless asked otherwise).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, query: &SubmissionQuery) -> Result<Vec<AssembledSubmission>, FormsError> {
        let mut filter = Submission::form_id.eq(query.form.id) & Submission::kept();
        if !query.include_drafts {
            filter &= Submission::final_rows();
        }
        if let Some(sender) = &query.sender {
            filter &= Submission::sent_by(sender);
        }
        if let Some(uuid) = &query.uuid {
            let Some(uuid) = parse_uuid(uuid) else {
                return Ok(Vec::new());
            };
            filter &= Submission::uuid.eq(uuid);
        }
        if let Some(status) = query.status {
            // A subquery scoped to the form (PHP's `whereHas`), never a list of every uuid in
            // that status across all forms bound one parameter each.
            filter &= Submission::uuid.is_in(
                laravel::db::table(<FormSubmission as Model>::META.table)
                    .select(["uuid"])
                    .filter(
                        FormSubmission::form_id.eq(query.form.id)
                            & FormSubmission::status.eq(status)
                            & FormSubmission::kept(),
                    ),
            );
        }
        let rows = Submission::query()
            .filter(filter)
            .order_by(Submission::id.asc())
            .get()
            .await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        // The form's fields and groups (trashed ones too), read by the form: no parameter per
        // row, which past ~65k rows would exceed the engine's bind limit.
        let form_fields = Field::query().filter(Field::form_id.eq(query.form.id)).get().await?;
        let shared = shared_keys(&form_fields);
        let fields: HashMap<i64, Field> = form_fields.into_iter().map(|field| (field.id, field)).collect();
        let groups: HashMap<i64, Group> = Group::query()
            .filter(Group::form_id.eq(query.form.id))
            .get()
            .await?
            .into_iter()
            .map(|group| (group.id, group))
            .collect();
        let mut by_uuid: IndexMap<String, Vec<&Submission>> = IndexMap::new();
        for row in &rows {
            by_uuid.entry(row.uuid.to_string()).or_default().push(row);
        }
        let mut assembled: Vec<AssembledSubmission> = by_uuid
            .into_values()
            .map(|rows| assemble(&rows, &fields, &groups, &shared))
            .collect();
        // By the second, as PHP's `getTimestamp()` compares; ties keep the rows' order.
        let second =
            |submission: &AssembledSubmission| submission.submitted_at.map(laravel::time::Timestamp::as_second);
        if query.latest {
            assembled.sort_by_key(|a| std::cmp::Reverse(second(a)));
        } else {
            assembled.sort_by_key(second);
        }
        Ok(assembled)
    }
}

/// The field keys two of the form's groups share, deleted fields included.
fn shared_keys(fields: &[Field]) -> HashSet<String> {
    let mut groups_by_key: HashMap<&str, HashSet<i64>> = HashMap::new();
    for field in fields {
        groups_by_key.entry(&field.key).or_default().insert(field.group_id);
    }
    groups_by_key
        .into_iter()
        .filter(|(_, groups)| groups.len() > 1)
        .map(|(key, _)| key.to_owned())
        .collect()
}

fn assemble(
    rows: &[&Submission],
    fields: &HashMap<i64, Field>,
    groups: &HashMap<i64, Group>,
    shared: &HashSet<String>,
) -> AssembledSubmission {
    let mut ordered: Vec<(&Submission, &Field, &Group)> = rows
        .iter()
        .filter_map(|row| Some((*row, fields.get(&row.field_id)?, groups.get(&row.group_id)?)))
        .collect();
    ordered.sort_by(|(a, field_a, group_a), (b, field_b, group_b)| {
        group_a
            .order
            .cmp(&group_b.order)
            .then(a.group_id.cmp(&b.group_id))
            .then(field_a.order.cmp(&field_b.order))
            .then(a.id.cmp(&b.id))
    });
    let mut values = IndexMap::new();
    for (row, field, group) in ordered {
        let key = if shared.contains(&field.key) {
            format!("{}.{}", group.key, field.key)
        } else {
            field.key.clone()
        };
        values.insert(key, row.typed_value_for(field));
    }
    let first = rows.first();
    AssembledSubmission {
        uuid: first.map_or_default(|row| row.uuid.to_string()),
        values,
        sender_id: first.and_then(|row| row.sender_id),
        sender_type: first.and_then(|row| row.sender_type.clone()),
        submitted_at: first.and_then(|row| row.created_at),
    }
}
