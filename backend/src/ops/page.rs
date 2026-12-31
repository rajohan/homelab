use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, QueryBuilder, Row};
use std::{cmp::Ordering, sync::OnceLock};
use uuid::Uuid;

/// Same English numeric, case- and accent-insensitive collation as dashboard table cells.
fn compare_value(left: &Value, right: &Value, direction: Direction) -> Ordering {
    use icu_collator::{
        Collator, CollatorBorrowed, CollatorPreferences,
        options::{CollatorOptions, Strength},
        preferences::CollationNumericOrdering,
    };
    if left.is_null() || right.is_null() {
        return left.is_null().cmp(&right.is_null());
    }
    static SORT: OnceLock<CollatorBorrowed<'static>> = OnceLock::new();
    let collator = SORT.get_or_init(|| {
        let mut pref: CollatorPreferences = icu_locale_core::locale!("en").into();
        pref.numeric_ordering = Some(CollationNumericOrdering::True);
        let mut options = CollatorOptions::default();
        options.strength = Some(Strength::Primary);
        Collator::try_new(pref, options).expect("embedded English collation")
    });
    let order = match (left, right) {
        (Value::Number(a), Value::Number(b)) => a
            .as_f64()
            .and_then(|a| a.partial_cmp(&b.as_f64()?))
            .unwrap_or(Ordering::Equal),
        (Value::String(a), Value::String(b)) => collator.compare(a, b),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ => collator.compare(
            left.as_str().unwrap_or(&left.to_string()),
            right.as_str().unwrap_or(&right.to_string()),
        ),
    };
    match direction {
        Direction::Ascending => order,
        Direction::Descending => order.reverse(),
    }
}

#[derive(Deserialize, Serialize, PartialEq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sort {
    pub id: String,
    pub direction: Direction,
}

#[derive(Deserialize, Serialize, PartialEq, Copy, Clone, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Ascending,
    Descending,
}

impl Direction {
    pub fn sql(self) -> &'static str {
        match self {
            Self::Ascending => "ASC",
            Self::Descending => "DESC",
        }
    }
    fn after(self) -> &'static str {
        match self {
            Self::Ascending => ">",
            Self::Descending => "<",
        }
    }
}

impl Sort {
    pub fn descending(id: &str) -> Self {
        Self {
            id: id.into(),
            direction: Direction::Descending,
        }
    }
}
fn scalar(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({"type":["number","string","boolean","null"]})
}

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub id: String,
    pub sort: Sort,
    #[schemars(schema_with = "scalar")]
    pub value: Value,
}

pub struct Field {
    pub sql: &'static str,
    pub kind: Kind,
    pub nullable: bool,
}
#[derive(Clone, Copy)]
pub enum Kind {
    Text,
    Number,
    Timestamp,
}

/// Add a keyset predicate using a code-owned column and bound, typed cursor values.
fn seek(
    query: &mut QueryBuilder<Postgres>,
    sort: &Sort,
    cursor: Option<&Cursor>,
    field: &Field,
) -> Result<(), Error> {
    let Some(c) = cursor else { return Ok(()) };
    if sort != &c.sort {
        return Err(Error::bad("The sorting cursor does not match this table."));
    }
    let id =
        Uuid::parse_str(&c.id).map_err(|_| Error::bad("Invalid sorting cursor ID."))?;
    query.push(" AND (");
    let after = sort.direction.after();
    if c.value.is_null() {
        if !field.nullable {
            return Err(Error::bad("Unexpected empty sort cursor value."));
        }
        query
            .push(field.sql)
            .push(" IS NULL AND id ")
            .push(after)
            .push(" ")
            .push_bind(id);
    } else {
        query
            .push("(")
            .push(field.sql)
            .push(",id) ")
            .push(after)
            .push(" (");
        match (field.kind, &c.value) {
            (Kind::Text, Value::String(s)) if s.encode_utf16().count() <= 500 => {
                query.push_bind(s.to_owned());
            }
            (Kind::Number, v)
                if v.as_i64()
                    .is_some_and(|n| n.unsigned_abs() <= 9_007_199_254_740_991) =>
            {
                query.push_bind(v.as_i64().expect("bounded integer"));
            }
            (Kind::Timestamp, Value::String(s)) => {
                let date = chrono::DateTime::parse_from_rfc3339(s)
                    .map_err(|_| Error::bad("Invalid sort cursor timestamp."))?;
                query.push_bind(date.to_utc());
            }
            _ => return Err(Error::bad("Invalid sort cursor value.")),
        }
        query.push(",").push_bind(id).push(")");
        if field.nullable {
            query.push(" OR ").push(field.sql).push(" IS NULL");
        }
    }
    query.push(")");
    Ok(())
}

fn order(query: &mut QueryBuilder<Postgres>, sort: &Sort, field: &Field) {
    query
        .push(" ORDER BY ")
        .push(field.sql)
        .push(" ")
        .push(sort.direction.sql());
    if field.nullable {
        query.push(" NULLS LAST");
    }
    query.push(",id ").push(sort.direction.sql());
}

/// Start a page after an optional WITH clause. The outer projection hides sort-only columns.
pub(super) const SELECT: &str = "SELECT to_jsonb(r)-'__key'-'sort_time' AS data,r.id::text AS cursor_id,to_jsonb(r.__key) AS key FROM (SELECT ";

/// The select list must include an id and a sort expression aliased to __key.
pub fn query() -> QueryBuilder<Postgres> {
    QueryBuilder::new(SELECT)
}

pub async fn fetch<'c, T: serde::de::DeserializeOwned + Send + Unpin + 'static>(
    db: impl sqlx::PgExecutor<'c>,
    mut q: QueryBuilder<Postgres>,
    field: Field,
    sort: Sort,
    cursor: Option<&Cursor>,
    limit: i32,
) -> Result<(Vec<T>, Option<Cursor>), Error> {
    seek(&mut q, &sort, cursor, &field)?;
    order(&mut q, &sort, &field);
    let direction = sort.direction.sql();
    q.push(" LIMIT ")
        .push_bind(limit + 1)
        .push(") r ORDER BY r.__key ")
        .push(direction);
    if field.nullable {
        q.push(" NULLS LAST");
    }
    q.push(",r.id ").push(direction);
    let fetched = q.build().fetch_all(db).await?;
    let limit = limit as usize;
    let next = if fetched.len() > limit {
        let last = &fetched[limit - 1];
        Some(Cursor {
            id: last.try_get("cursor_id")?,
            sort,
            value: last
                .try_get::<Option<Value>, _>("key")?
                .unwrap_or(Value::Null),
        })
    } else {
        None
    };
    let rows = fetched
        .iter()
        .take(limit)
        .map(|row| {
            row.try_get::<sqlx::types::Json<T>, _>("data")
                .map(|json| json.0)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((rows, next))
}

/// Sort an inventory snapshot with the same comparison for seeking and ordering.
/// An unavailable column is treated as missing on every row, including the cursor.
pub fn inventory(
    rows: &mut Vec<&Value>,
    key: &str,
    unavailable: bool,
    sort: Sort,
    cursor: Option<&Cursor>,
    limit: usize,
) -> Result<Option<Cursor>, Error> {
    fn cell<'a>(row: &'a Value, key: &str, unavailable: bool) -> &'a Value {
        if unavailable { &Value::Null } else { &row[key] }
    }
    let compare = |row: &Value, value: &Value, id: &str| {
        compare_value(cell(row, key, unavailable), value, sort.direction)
            .then_with(|| row["id"].as_str().unwrap_or("").cmp(id))
    };
    if let Some(c) = cursor {
        if c.sort != sort
            || c.id.is_empty()
            || c.id.encode_utf16().count() > 500
            || c.value.is_object()
            || c.value.is_array()
            || c.value
                .as_str()
                .is_some_and(|s| s.encode_utf16().count() > 500)
        {
            return Err(Error::bad("The sorting cursor does not match this table."));
        }
        let value = if unavailable { &Value::Null } else { &c.value };
        rows.retain(|r| compare(r, value, &c.id).is_gt());
    }
    let order = |a: &&Value, b: &&Value| {
        compare(a, cell(b, key, unavailable), b["id"].as_str().unwrap_or(""))
    };
    let more = rows.len() > limit;
    if more {
        rows.select_nth_unstable_by(limit, order);
        rows.truncate(limit);
    }
    rows.sort_unstable_by(order);
    Ok(more.then(|| {
        let last = rows[limit - 1];
        Cursor {
            id: last["id"].as_str().unwrap_or("").to_owned(),
            sort,
            value: cell(last, key, unavailable).clone(),
        }
    }))
}

pub fn limit(n: Option<i32>) -> Result<i32, Error> {
    let n = n.unwrap_or(30);
    if !(1..=100).contains(&n) {
        return Err(Error::bad("Page size must be between 1 and 100."));
    }
    Ok(n)
}

pub fn params(fields: &[&str]) -> Value {
    let sort = super::object(
        json!({"id":{"enum":fields},"direction":{"enum":["ascending","descending"]}}),
        &["id", "direction"],
    );
    json!({"limit":{"type":"integer","minimum":1,"maximum":100,"default":30},
        "sort":sort,
        "cursor":super::object(json!({"id":{"type":"string","maxLength":500},"sort":sort,"value":{"type":["number","string","boolean","null"]}}),&["id","sort","value"])})
}
