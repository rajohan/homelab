//! Channels and folders: how the operator groups conversations. A channel is a named
//! group of specialist agents with a leader, and its conversations are its threads. A
//! folder holds whichever conversations the operator files in it.
use super::*;
use serde::Serialize;
use sqlx::PgConnection;
use sqlx::types::Json;

const READ: &str = "mira:conversations:read";
const WRITE: &str = "mira:conversations:write";
/// The most agents one channel holds. With the thread's own responder, Mira or an
/// agent no longer in the channel, `@all` still fits the eight turns one message has.
const MEMBERS: usize = 7;
/// The most channels, and the most folders, one operator keeps.
const LIMIT: i64 = 64;
pub(super) const OPS: &[Operation] = &[
    Operation::new::<Empty>(
        "mira_channels_list",
        "List the operator's channels: named groups of specialist agents with a leader, whose conversations are the channel's threads.",
        READ,
    ),
    Operation::new::<ChannelInput>(
        "mira_channels_save",
        "Create a channel, or update one at a known version.",
        WRITE,
    ),
    Operation::new::<Versioned>(
        "mira_channels_delete",
        "Delete a channel at a known version. Its threads remain as ordinary conversations.",
        WRITE,
    ),
    Operation::new::<Empty>(
        "mira_folders_list",
        "List the folders the operator files conversations in.",
        READ,
    ),
    Operation::new::<FolderInput>(
        "mira_folders_save",
        "Create a folder, or rename one at a known version.",
        WRITE,
    ),
    Operation::new::<Versioned>(
        "mira_folders_delete",
        "Delete a folder at a known version. Its conversations remain, outside any folder.",
        WRITE,
    ),
];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChannelInput {
    /// Leave out to create a channel.
    id: Option<Uuid>,
    /// The version of the channel being updated.
    #[schemars(range(min = 1))]
    version: Option<i32>,
    #[schemars(length(min = 1, max = 40))]
    name: String,
    /// What the channel is for, as its agents are told.
    #[serde(default)]
    #[schemars(length(max = 2000))]
    purpose: String,
    /// The agents in the channel.
    #[serde(default)]
    #[schemars(length(max = 7))]
    members: Vec<Uuid>,
    /// The member who answers a message that names no one. Leave out for Mira.
    leader: Option<Uuid>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FolderInput {
    /// Leave out to create a folder.
    id: Option<Uuid>,
    /// The version of the folder being renamed.
    #[schemars(range(min = 1))]
    version: Option<i32>,
    #[schemars(length(min = 1, max = 60))]
    name: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Channel {
    id: Uuid,
    name: String,
    purpose: String,
    /// The member who answers a message that names no one. None is Mira.
    leader: Option<Uuid>,
    members: Vec<Uuid>,
    version: i32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Folder {
    id: Uuid,
    name: String,
    version: i32,
}

/// What a run in a channel's thread is told about the channel, or None outside one.
///
/// @param db Database to read the channel from.
/// @param owner Owner of the conversation.
/// @param chat The conversation.
pub(in crate::mira) async fn brief(
    db: &mut PgConnection,
    owner: &str,
    chat: Uuid,
) -> Result<Option<String>, Error> {
    let Some((name, purpose, leader)) =
        sqlx::query_as::<_, (String, String, Option<String>)>(
            "SELECT h.name,h.purpose,l.name FROM mira_conversations c
             JOIN mira_channels h ON h.id=c.channel_id AND h.owner=c.owner
             LEFT JOIN mira_agents l ON l.id=h.leader
             WHERE c.owner=$1 AND c.id=$2",
        )
        .bind(owner)
        .bind(chat)
        .fetch_optional(&mut *db)
        .await?
    else {
        return Ok(None);
    };
    let members = sqlx::query_as::<_, (String, String)>(
        "SELECT a.name,a.role FROM mira_conversations c
         JOIN mira_channel_members m ON m.channel_id=c.channel_id
         JOIN mira_agents a ON a.id=m.agent_id
         WHERE c.owner=$1 AND c.id=$2 ORDER BY lower(a.name)",
    )
    .bind(owner)
    .bind(chat)
    .fetch_all(&mut *db)
    .await?;
    let members = if members.is_empty() {
        "It has no agents as members yet.".to_owned()
    } else {
        let list = members
            .iter()
            .map(|(name, role)| format!("@{name} ({role})"))
            .collect::<Vec<_>>()
            .join(", ");
        format!("Its members are {list}; @all names them and the leader.")
    };
    let purpose = match purpose.trim() {
        "" => String::new(),
        purpose => format!(" It is for: {purpose}"),
    };
    let leader = leader.unwrap_or_else(|| "Mira".to_owned());
    Ok(Some(format!(
        "This conversation is a thread in the channel #{name}.{purpose} {members} {leader} leads it and answers a message that names no one."
    )))
}

/// Make a new conversation a thread of the channel: the leader's conversation, so the
/// leader answers a message that names no one.
///
/// @param db Database to read the channel from.
/// @param owner Owner of the conversation.
/// @param channel The channel.
/// @param settings The new conversation's validated settings, given the leader as agent.
pub(in crate::mira) async fn lead(
    db: &mut PgConnection,
    owner: &str,
    channel: Uuid,
    settings: &mut Value,
) -> Result<(), Error> {
    let leader = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT leader FROM mira_channels WHERE owner=$1 AND id=$2",
    )
    .bind(owner)
    .bind(channel)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(|| Error::missing("Channel not found."))?;
    if let Some(fields) = settings.as_object_mut() {
        match leader {
            Some(leader) => fields.insert("agent".into(), json!(leader)),
            None => fields.remove("agent"),
        };
    }
    Ok(())
}

/// Fail unless every agent belongs to the operator.
async fn require_agents(
    tx: &mut PgConnection,
    owner: &str,
    agents: &[Uuid],
) -> Result<(), Error> {
    let found = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM mira_agents WHERE owner=$1 AND id=ANY($2)",
    )
    .bind(owner)
    .bind(agents)
    .fetch_one(&mut *tx)
    .await?;
    if found != agents.len() as i64 {
        return Err(Error::missing("One of the agents no longer exists."));
    }
    Ok(())
}

async fn save_channel(
    pool: &PgPool,
    owner: &str,
    q: ChannelInput,
) -> Result<Value, Error> {
    let name = bounded(&q.name, 1, 40)?;
    if name.starts_with('#') {
        return Err(Error::bad("Name the channel without the leading #."));
    }
    let purpose = bounded(&q.purpose, 0, 2000)?;
    let mut members = Vec::with_capacity(q.members.len());
    for agent in q.members {
        if !members.contains(&agent) {
            members.push(agent);
        }
    }
    if members.len() > MEMBERS {
        return Err(Error::bad("A channel holds at most seven agents."));
    }
    if q.leader.is_some_and(|leader| !members.contains(&leader)) {
        return Err(Error::bad("Choose the leader among the channel's members."));
    }
    let mut tx = pool.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('mira:channels:' || $1,0))",
    )
    .bind(owner)
    .execute(&mut *tx)
    .await?;
    require_agents(&mut tx, owner, &members).await?;
    let taken = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM mira_channels WHERE owner=$1
             AND lower(name)=lower($2) AND id IS DISTINCT FROM $3)",
    )
    .bind(owner)
    .bind(name)
    .bind(q.id)
    .fetch_one(&mut *tx)
    .await?;
    if taken {
        return Err(Error::conflict("Another channel already has this name."));
    }
    let (id, event) = if let Some(id) = q.id {
        let version = q.version.ok_or_else(|| {
            Error::bad("Give the version of the channel being updated.")
        })?;
        let changed = sqlx::query(
            "UPDATE mira_channels SET name=$4,purpose=$5,leader=$6,version=version+1,updated_at=now()
             WHERE id=$1 AND owner=$2 AND version=$3",
        )
        .bind(id)
        .bind(owner)
        .bind(version)
        .bind(name)
        .bind(purpose)
        .bind(q.leader)
        .execute(&mut *tx)
        .await?;
        require_changed(changed.rows_affected())?;
        sqlx::query("DELETE FROM mira_channel_members WHERE channel_id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        (id, "conversation.channel_updated")
    } else {
        let count = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM mira_channels WHERE owner=$1",
        )
        .bind(owner)
        .fetch_one(&mut *tx)
        .await?;
        if count >= LIMIT {
            return Err(Error::conflict("Delete a channel before adding another."));
        }
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO mira_channels(id,owner,name,purpose,leader) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(id)
        .bind(owner)
        .bind(name)
        .bind(purpose)
        .bind(q.leader)
        .execute(&mut *tx)
        .await?;
        (id, "conversation.channel_created")
    };
    sqlx::query(
        "INSERT INTO mira_channel_members(channel_id,agent_id) SELECT $1,unnest($2::uuid[])",
    )
    .bind(id)
    .bind(&members)
    .execute(&mut *tx)
    .await?;
    crate::event(&mut tx, owner, event, &id.to_string()).await?;
    tx.commit().await?;
    Ok(json!(Record { id }))
}

async fn save_folder(pool: &PgPool, owner: &str, q: FolderInput) -> Result<Value, Error> {
    let name = bounded(&q.name, 1, 60)?;
    let mut tx = pool.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('mira:folders:' || $1,0))",
    )
    .bind(owner)
    .execute(&mut *tx)
    .await?;
    let taken = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM mira_folders WHERE owner=$1
             AND lower(name)=lower($2) AND id IS DISTINCT FROM $3)",
    )
    .bind(owner)
    .bind(name)
    .bind(q.id)
    .fetch_one(&mut *tx)
    .await?;
    if taken {
        return Err(Error::conflict("Another folder already has this name."));
    }
    let (id, event) = if let Some(id) = q.id {
        let version = q
            .version
            .ok_or_else(|| Error::bad("Give the version of the folder being renamed."))?;
        let changed = sqlx::query(
            "UPDATE mira_folders SET name=$4,version=version+1,updated_at=now()
             WHERE id=$1 AND owner=$2 AND version=$3",
        )
        .bind(id)
        .bind(owner)
        .bind(version)
        .bind(name)
        .execute(&mut *tx)
        .await?;
        require_changed(changed.rows_affected())?;
        (id, "conversation.folder_renamed")
    } else {
        let count = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM mira_folders WHERE owner=$1",
        )
        .bind(owner)
        .fetch_one(&mut *tx)
        .await?;
        if count >= LIMIT {
            return Err(Error::conflict("Delete a folder before adding another."));
        }
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO mira_folders(id,owner,name) VALUES($1,$2,$3)")
            .bind(id)
            .bind(owner)
            .bind(name)
            .execute(&mut *tx)
            .await?;
        (id, "conversation.folder_created")
    };
    crate::event(&mut tx, owner, event, &id.to_string()).await?;
    tx.commit().await?;
    Ok(json!(Record { id }))
}

/// Delete a channel or folder. Its conversations stay, no longer in it.
async fn delete(
    pool: &PgPool,
    owner: &str,
    table: &str,
    q: Versioned,
) -> Result<Value, Error> {
    let (sql, event) = match table {
        "channel" => (
            "DELETE FROM mira_channels WHERE id=$1 AND owner=$2 AND version=$3",
            "conversation.channel_deleted",
        ),
        _ => (
            "DELETE FROM mira_folders WHERE id=$1 AND owner=$2 AND version=$3",
            "conversation.folder_deleted",
        ),
    };
    let mut tx = pool.begin().await?;
    let changed = sqlx::query(sql)
        .bind(q.id)
        .bind(owner)
        .bind(q.version)
        .execute(&mut *tx)
        .await?;
    require_changed(changed.rows_affected())?;
    crate::event(&mut tx, owner, event, &q.id.to_string()).await?;
    tx.commit().await?;
    Ok(Value::Null)
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_channels_list" => {
            let _: Empty = serde_json::from_value(input)?;
            let rows = sqlx::query_scalar::<_, Json<Channel>>(
                "SELECT to_jsonb(s) FROM (
                    SELECT h.id,h.name,h.purpose,h.leader,h.version,
                        coalesce((SELECT jsonb_agg(m.agent_id ORDER BY lower(a.name))
                            FROM mira_channel_members m JOIN mira_agents a ON a.id=m.agent_id
                            WHERE m.channel_id=h.id),'[]'::jsonb) AS members
                    FROM mira_channels h WHERE h.owner=$1 ORDER BY lower(h.name)
                ) s",
            )
            .bind(owner)
            .fetch_all(pool)
            .await?;
            Ok(json!(rows.into_iter().map(|row| row.0).collect::<Vec<_>>()))
        }
        "mira_folders_list" => {
            let _: Empty = serde_json::from_value(input)?;
            let rows = sqlx::query_scalar::<_, Json<Folder>>(
                "SELECT to_jsonb(s) FROM (
                    SELECT id,name,version FROM mira_folders WHERE owner=$1 ORDER BY lower(name)
                ) s",
            )
            .bind(owner)
            .fetch_all(pool)
            .await?;
            Ok(json!(rows.into_iter().map(|row| row.0).collect::<Vec<_>>()))
        }
        "mira_channels_save" => {
            save_channel(pool, owner, serde_json::from_value(input)?).await
        }
        "mira_folders_save" => {
            save_folder(pool, owner, serde_json::from_value(input)?).await
        }
        "mira_channels_delete" => {
            delete(pool, owner, "channel", serde_json::from_value(input)?).await
        }
        "mira_folders_delete" => {
            delete(pool, owner, "folder", serde_json::from_value(input)?).await
        }
        _ => Err(Error::missing("Unknown channel or folder operation.")),
    }
}
