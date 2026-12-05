use super::*;

const READ: &str = "mira:memory:read";
const WRITE: &str = "mira:memory:write";

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Memory {
    id: Uuid,
    title: String,
    content: String,
    version: i32,
    updated_at: String,
}
pub(super) const OPS: &[Operation] = &[
    Operation::new::<List>("mira_memory_list", "Search the owner's saved memory.", READ),
    Operation::new::<Create>("mira_memory_create", "Save an explicit memory.", WRITE),
    Operation::new::<Update>(
        "mira_memory_update",
        "Update a particular version of a saved memory.",
        WRITE,
    ),
    Operation::new::<Versioned>(
        "mira_memory_delete",
        "Delete a particular version of a saved memory.",
        WRITE,
    ),
];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct List {
    before: Option<Uuid>,
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    // Older dashboard clients share their page shape with archived conversations.
    #[serde(default, rename = "archived")]
    _archived: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    #[schemars(length(min = 1, max = 160))]
    title: String,
    #[schemars(length(max = 32000))]
    content: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Update {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    #[schemars(length(min = 1, max = 160))]
    title: String,
    #[schemars(length(max = 32000))]
    content: String,
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "mira_memory_list" {
        let q: List = serde_json::from_value(input)?;
        let rows = sqlx::query_scalar::<_, sqlx::types::Json<Memory>>(
            r#"
            SELECT to_jsonb(m) FROM (
                SELECT id,title,content,version,updated_at::text AS "updatedAt"
                FROM mira_memory WHERE owner=$1 AND ($2::uuid IS NULL OR id < $2)
                    AND strpos(lower(title || ' ' || content), lower($3)) > 0
                ORDER BY id DESC LIMIT 30
            ) m"#,
        )
        .bind(owner)
        .bind(q.before)
        .bind(bounded(&q.search, 0, 160)?)
        .fetch_all(pool)
        .await?;
        return Ok(output::Page::from_rows(rows, 30, |m| m.id));
    }
    let mut tx = pool.begin().await?;
    let result = write_in(&mut tx, owner, op, input).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn write_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let (id, event, value) = match op {
        "mira_memory_create" => {
            let q: Create = serde_json::from_value(input)?;
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO mira_memory (id,owner,title,content) VALUES($1,$2,$3,$4)",
            )
            .bind(id)
            .bind(owner)
            .bind(bounded(&q.title, 1, 160)?)
            .bind(bounded(&q.content, 0, 32000)?)
            .execute(&mut **tx)
            .await?;
            (id, "memory.created", json!(Record { id }))
        }
        "mira_memory_update" => {
            let q: Update = serde_json::from_value(input)?;
            let result=sqlx::query("UPDATE mira_memory SET title=$4,content=$5,version=version+1,updated_at=now() WHERE id=$1 AND owner=$2 AND version=$3")
                .bind(q.id).bind(owner).bind(q.version).bind(bounded(&q.title,1,160)?).bind(bounded(&q.content,0,32000)?)
                .execute(&mut **tx).await?;
            require_changed(result.rows_affected())?;
            (q.id, "memory.updated", json!(Record { id: q.id }))
        }
        "mira_memory_delete" => {
            let q: Versioned = serde_json::from_value(input)?;
            let result = sqlx::query(
                "DELETE FROM mira_memory WHERE id=$1 AND owner=$2 AND version=$3",
            )
            .bind(q.id)
            .bind(owner)
            .bind(q.version)
            .execute(&mut **tx)
            .await?;
            require_changed(result.rows_affected())?;
            (q.id, "memory.deleted", Value::Null)
        }
        _ => return Err(Error::missing("Unknown memory operation.")),
    };
    crate::event(tx, owner, event, &id.to_string()).await?;
    Ok(value)
}
