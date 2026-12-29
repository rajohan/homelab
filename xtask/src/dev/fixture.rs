use super::{
    Result,
    process::{Environment, isolated, private_output},
};
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use argon2::{Algorithm, Argon2, Params, PasswordHasher, Version};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use totp_rs::{Builder, Secret};
use uuid::Uuid;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
pub(super) const PASSWORD: &str = "Development-only-password-123!";
pub(super) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut value = [0; N];
    getrandom::fill(&mut value)
        .map_err(|_| "Could not generate disposable key material.")?;
    Ok(value)
}
pub(super) fn secret() -> Result<String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}
pub(super) fn code() -> Result<String> {
    let totp = Builder::new()
        .with_secret(Secret::try_from_base32(SECRET)?)
        .with_issuer(Some("Homelab"))
        .with_account_name("developer")
        .build()?;
    Ok(totp.generate_current().to_string())
}

pub(super) fn keys(auth: &Path) -> Result<Environment> {
    let mut command = isolated(auth, &Environment::new());
    command.arg("generate-keys");
    Ok(serde_json::from_str(&private_output(
        command,
        "Generate disposable identity keys",
    )?)?)
}

pub(super) async fn identity(env: &Environment, user: Uuid) -> Result<()> {
    let hash = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65_536, 3, 1, None)?,
    )
    .hash_password_with_salt(PASSWORD.as_bytes(), &random::<16>()?)?
    .to_string();
    let factor = Uuid::now_v7();
    let nonce = random::<12>()?;
    let cipher =
        Aes256Gcm::new_from_slice(&STANDARD.decode(&env["HOMELAB_AUTH_ENCRYPTION_KEY"])?)
            .map_err(|_| "Invalid preview data key.")?;
    let encrypted = cipher
        .encrypt(
            (&nonce).into(),
            Payload {
                msg: &serde_json::to_vec(&json!({"secret":SECRET}))?,
                aad: format!("factor:{factor}").as_bytes(),
            },
        )
        .map_err(|_| "Could not create preview authenticator.")?;
    let (body, tag) = encrypted.split_at(encrypted.len() - 16);
    let envelope = format!(
        "v1.{}.{}.{}",
        URL_SAFE_NO_PAD.encode(nonce),
        URL_SAFE_NO_PAD.encode(tag),
        URL_SAFE_NO_PAD.encode(body)
    );
    let mut db = PgConnection::connect(&env["HOMELAB_AUTH_DATABASE_URL"]).await?;
    let mut tx = db.begin().await?;
    sqlx::query("INSERT INTO auth_users(id,username,email,password_hash,groups,created_at) VALUES($1,'developer','developer@example.test',$2,'[\"admins\"]'::jsonb,now())")
        .bind(user).bind(hash).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO auth_factors(id,user_id,kind,label,encrypted_data,created_at) VALUES($1,$2,'totp','Disposable preview authenticator',$3,now())").bind(factor).bind(user).bind(envelope).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) struct TokenFile {
    file: PathBuf,
    marker: PathBuf,
}
impl TokenFile {
    pub fn write(path: PathBuf, token: &str) -> Result<Self> {
        if !path.is_absolute() {
            return Err(
                "Choose a new absolute file in a private preview directory.".into()
            );
        }
        let mut marker = path.as_os_str().to_owned();
        marker.push(".stop");
        let marker = PathBuf::from(marker);
        match fs::symlink_metadata(&marker) {
            Ok(_) => {
                return Err(
                    "Choose a new preview credential path without a stop marker.".into(),
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut output = options.open(&path)?;
        let guard = Self { file: path, marker };
        #[cfg(windows)]
        super::process::private_access(&guard.file, false)?;
        output.write_all(token.as_bytes())?;
        Ok(guard)
    }
    pub fn stopped(&self) -> bool {
        self.marker.is_file()
    }
}
impl Drop for TokenFile {
    fn drop(&mut self) {
        for file in [&self.file, &self.marker] {
            if let Err(err) = fs::remove_file(file)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("Could not remove preview file {}: {err}", file.display());
            }
        }
    }
}

/// A synthetic Edge security status with documentation addresses and names. Nothing
/// reads Edge in the disposable app, so the page shows it as the last known status
/// with its controls off. `@m:` and `@h:` are minutes and whole hours from now.
async fn security(db: &mut PgConnection, user: Uuid) -> Result<()> {
    fn visit(value: &mut serde_json::Value, each: &mut dyn FnMut(&mut String)) {
        match value {
            serde_json::Value::String(text) => each(text),
            serde_json::Value::Array(items) => {
                items.iter_mut().for_each(|item| visit(item, each))
            }
            serde_json::Value::Object(fields) => {
                fields.values_mut().for_each(|item| visit(item, each))
            }
            _ => {}
        }
    }
    let mut status: serde_json::Value =
        serde_json::from_str(include_str!("security.json"))?;
    let mut offsets = Vec::new();
    visit(&mut status, &mut |text| {
        if text.starts_with("@m:") || text.starts_with("@h:") {
            offsets.push(text.clone());
        }
    });
    let times: std::collections::HashMap<String, String> = sqlx::query_as(
        "SELECT k, to_char(CASE WHEN k LIKE '@h:%'
            THEN date_trunc('hour', now() AT TIME ZONE 'utc') + make_interval(hours => substr(k, 4)::int)
            ELSE (now() AT TIME ZONE 'utc') + make_interval(mins => substr(k, 4)::int) END,
            'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM unnest($1::text[]) AS k",
    )
    .bind(&offsets)
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .collect();
    let actor = format!("human:{user}");
    visit(&mut status, &mut |text| {
        if let Some(time) = times.get(text.as_str()) {
            text.clone_from(time);
        } else if text == "@actor" {
            text.clone_from(&actor);
        }
    });
    sqlx::query(
        "INSERT INTO operation_snapshots(key,value,captured_at)
         VALUES ('security.edge',$1,now() - interval '1 hour')",
    )
    .bind(status)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn dashboard(
    url: &str,
    attachments: &Path,
    user: Uuid,
    token_file: Option<PathBuf>,
    computer: bool,
) -> Result<Option<TokenFile>> {
    let mut db = PgConnection::connect(url).await?;
    let mut tx = db.begin().await?;
    for (index, (severity, title)) in [
        ("success", "Application restart completed"),
        ("warning", "Application host unavailable"),
        ("info", "Scheduled maintenance finished"),
        ("error", "Application health check failed"),
    ]
    .into_iter()
    .enumerate()
    {
        sqlx::query("INSERT INTO dashboard_notifications(id,source,source_key,title,message,severity,destination) VALUES($1,'preview',$2,$3,'This is a synthetic preview notification.',$4,'applications')").bind(Uuid::now_v7()).bind(index.to_string()).bind(title).bind(severity).execute(&mut *tx).await?;
    }
    // A saved snapshot without a live metrics endpoint must stay visibly stale.
    sqlx::query(
        "INSERT INTO operation_snapshots(key,value,captured_at)
         VALUES ('infrastructure.inventory',jsonb_build_object(
            'capturedAt',now() - interval '1 hour',
            'hosts',jsonb_build_array(jsonb_build_object(
                'name','Preview host','id','preview','host','Preview host','kind','host','state','healthy',
                'memorySource','unavailable','guestMetricsAvailable',false,'load',jsonb_build_array(null,null,null))),
            'services',jsonb_build_array(jsonb_build_object(
                'name','Preview probe','id','preview-probe','kind','probe','host','Preview host','state','healthy')),
            'storage','[]'::jsonb,'networks','[]'::jsonb,'filesystems','[]'::jsonb,'applications','[]'::jsonb,
            'diskHealth','[]'::jsonb,'disks','[]'::jsonb,'power','[]'::jsonb),now() - interval '1 hour')"
    ).execute(&mut *tx).await?;
    // Retain one day of host data without a live endpoint. The probe has no archive.
    sqlx::query(
        "INSERT INTO availability_days(kind, resource, day, first_minute, observed, healthy)
         VALUES ('host','preview',floor(extract(epoch FROM now()) / 86400)::int - 1,0,
                 repeat('1',1440)::bit(1440),set_bit(repeat('1',1440)::bit(1440),720,0))"
    ).execute(&mut *tx).await?;
    // Display-only software observations. No installation targets, hosts or credentials.
    sqlx::query(
        "INSERT INTO operation_snapshots(key, value, captured_at)
         SELECT 'updates:'||source, jsonb_build_object(
            'capturedAt',now(),'repositoryMetadataAt',now(),'complete',true,
            'coveredKinds',jsonb_build_array('os'),'items',jsonb_build_array(jsonb_build_object(
              'id','preview-package','name','Preview package','kind','os','installed','1.0',
              'available',CASE WHEN status='available' THEN '1.1' END,
              'security',security,'status',status,'held',false))),now()
         FROM (VALUES ('preview-a','current',false),('preview-b','unknown',false),
                      ('preview-c','available',false),('preview-d','available',true)) AS demo(source,status,security)"
    ).execute(&mut *tx).await?;
    security(&mut tx, user).await?;
    // One finished conversation, with an actual downloadable file and separate
    // work files. No provider call, active turn, approval or follow-up is seeded.
    let owner = user.to_string();
    let chat = Uuid::now_v7();
    let request = Uuid::now_v7();
    let reply = Uuid::now_v7();
    let run = Uuid::now_v7();
    let shared = Uuid::now_v7();
    sqlx::query("INSERT INTO mira_conversations(id,owner,title) VALUES ($1,$2,'Preview inventory')")
        .bind(chat).bind(&owner).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO mira_messages(id,conversation_id,role,content,state)
        VALUES ($1,$3,'user','Summarize the preview inventory. A missing report must never be treated as a healthy garden sensor.','completed'),
               ($2,$3,'assistant','The sample lists five hosts. One has no report. See the attached inventory.','completed')")
        .bind(request).bind(reply).bind(chat).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO mira_runs(id,owner,request_key,request_hash,conversation_id,user_message_id,assistant_message_id,state,manual,priority,budget_seconds,started_at,finished_at)
        VALUES ($1,$2,'preview-inventory','preview',$3,$4,$5,'completed',true,1,120,now(),now())")
        .bind(run).bind(&owner).bind(chat).bind(request).bind(reply).execute(&mut *tx).await?;
    // A wide row and enough files and lines for both levels of the patch viewer.
    let mut patch = String::from(
        "diff --git a/inventory.csv b/inventory.csv\n--- a/inventory.csv\n+++ b/inventory.csv\n@@ -1 +1,201 @@\n host,reported,description\n",
    );
    for n in 1..=200 {
        patch.push_str(&format!(
            "+preview-{n},yes,Disposable inventory for the file preview\n"
        ));
    }
    for n in 1..=32 {
        let path = format!("regions/preview-{n}.txt");
        patch.push_str(&format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+Preview region {n}\n"));
    }
    for (id, name, mime, text) in [
        (Uuid::now_v7(), "changes.txt", "text/plain", patch.as_str()),
        (
            shared,
            "Inventory.md",
            "text/markdown",
            "# Preview inventory\n\nFour of five hosts reported. Preview E has no report.\n",
        ),
        (
            Uuid::now_v7(),
            "Observations.csv",
            "text/csv",
            "host,reported\nA,yes\nB,yes\nC,yes\nD,yes\nE,no\n",
        ),
    ] {
        fs::write(attachments.join(id.to_string()), text)?;
        sqlx::query("INSERT INTO mira_attachments(id,owner,name,media_type,bytes,sha256,ready_at,work_run_id)
            VALUES ($1,$2,$3,$4,$5,$6,now(),$7)")
            .bind(id).bind(&owner).bind(name).bind(mime).bind(i32::try_from(text.len())?)
            .bind(hex::encode(Sha256::digest(text))).bind(run).execute(&mut *tx).await?;
    }
    sqlx::query(
        "UPDATE mira_messages SET attachment_ids=jsonb_build_array($1::uuid) WHERE id=$2",
    )
    .bind(shared)
    .bind(reply)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO mira_reports(id,owner,title,kind,markdown,run_id)
        VALUES ($1,$2,'Preview inventory','summary','Four of five preview hosts reported. Check Preview E before drawing conclusions about coverage.',$3)")
        .bind(Uuid::now_v7()).bind(&owner).bind(run).execute(&mut *tx).await?;
    // A completed check can still need review. Keep this example detached
    // from live jobs and credentials, as the inventory is synthetic.
    sqlx::query("INSERT INTO mira_tool_receipts(id,run_id,call_id,tool,input_hash,state,message,proposal,finished_at)
        VALUES ($1,$2,'preview-inventory','ops_updates_check','preview','succeeded',
        'The preview check finished. Preview E did not report. Verify coverage before proceeding.',
        jsonb_build_object('jobStatus','review'),now())")
        .bind(Uuid::now_v7()).bind(run).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO dashboard_notifications(id,source,source_key,title,message,severity,destination,recipient)
        VALUES ($1,'mira',$2,'Review the preview inventory','One sample host did not report.','warning','mira',$3)")
        .bind(Uuid::now_v7()).bind(run.to_string()).bind(format!("human:{owner}"))
        .execute(&mut *tx).await?;
    // Exercise task states in the disposable dashboard without scheduling agent work.
    let finished = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mira_tasks (id, owner, title, description, status, assignee, priority, completion_criteria)
         VALUES ($1, $2, 'Review the backup inventory', 'Compare the preview hosts with the inventory.',
                 'done', 'operator', 'normal', 'Record what was checked.'),
                ($3, $2, 'Try the task board', 'Move this example to Done and optionally add a comment.',
                 'todo', 'operator', 'normal', 'The comment appears in progress.'),
                ($4, $2, 'Verify a sample restore', 'Choose a disposable recovery target before continuing.',
                 'blocked', 'operator', 'high', 'Read the restored file and compare its checksum.')"
    )
    .bind(finished)
    .bind(user.to_string())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO mira_progress (id,task_id,actor,content) VALUES ($1,$2,$3,$4)",
    )
    .bind(Uuid::now_v7())
    .bind(finished)
    .bind(format!("human:{user}"))
    .bind("All preview hosts are listed. Recovery has not been tested.")
    .execute(&mut *tx)
    .await?;
    if computer {
        sqlx::query("INSERT INTO mira_switches(owner,key,enabled) VALUES($1,'computer:browser',true)").bind(user.to_string()).execute(&mut *tx).await?;
    }
    // A fictional service ties the Knowledge views together in the disposable app.
    let [site, policy, lesson, probe, comparison, choice] =
        std::array::from_fn(|_| Uuid::now_v7());
    for (id, title, kind, status, body, links) in [
        (
            site,
            "Orchard weather station",
            "wiki",
            "verified",
            "The station writes readings to a local buffer. The garden display checks for new samples every minute.\n\n## Dependencies\n\n- Outdoor sensor\n- Garden relay\n- Sample store",
            vec![policy, lesson, probe, choice],
        ),
        (
            policy,
            "Keep collecting during an outage",
            "decision",
            "verified",
            "Keep readings on the station for up to 24 hours. Replay each timestamp once when the relay is available. This keeps the daily minimum accurate.",
            vec![comparison],
        ),
        (
            choice,
            "Treat missing samples as unknown",
            "decision",
            "chat",
            "Show an unknown sensor status when no report arrives. Only an actual reading can establish that it is healthy.",
            vec![probe],
        ),
        (
            lesson,
            "A healthy relay can serve old data",
            "lesson",
            "unverified",
            "The relay answered the health probe during the last dropout, but returned the same timestamp. Compare the age of the reading with the sensor interval.",
            vec![probe],
        ),
        (
            probe,
            "Check a delayed reading",
            "runbook",
            "verified",
            "1. Compare the sample timestamp with the station clock.\n2. Check relay connectivity and the local buffer.\n3. Confirm that two new readings appear after recovery.",
            vec![policy],
        ),
        (
            comparison,
            "Relay buffer capacity",
            "research",
            "conflicting",
            "The relay specification lists 1,440 slots. A bench run stopped after 720. Check the installed storage module before changing the retention target.",
            vec![site],
        ),
    ] {
        let mut sources = vec![
            json!({"label":"Preview inventory","url":"/reports","claim":"Fictional garden station in the development preview."}),
        ];
        if id == choice {
            let date: String = sqlx::query_scalar(
                "SELECT (now() AT TIME ZONE 'Europe/Oslo')::date::text",
            )
            .fetch_one(&mut *tx)
            .await?;
            sources = vec![
                json!({"label":"Operator message","url":format!("/mira/{chat}?message={request}"),"date":date}),
            ];
        }
        if id == comparison {
            sources.push(json!({"label":"Bench observation","claim":"The sample run stored 720 timestamps."}));
        }
        let metadata = json!({"kind":kind,"status":status,"area":"Garden","private":false,"links":links,"sources":sources});
        sqlx::query("INSERT INTO mira_memory(id,owner,title,content,version,knowledge,editor,source_run)
            VALUES ($1,$2,$3,$4,$5,$6::jsonb || jsonb_build_object('checked',
                CASE WHEN $6->>'status'='verified' THEN CURRENT_DATE END),$7,$8)")
            .bind(id).bind(&owner).bind(title).bind(body).bind(if id == policy {2} else {1})
            .bind(metadata).bind(if id == lesson || id == choice {"agent"} else {"operator"})
            .bind((id == lesson || id == choice).then_some(run)).execute(&mut *tx).await?;
    }
    sqlx::query("INSERT INTO mira_memory_versions(memory_id,version,title,content,general,knowledge,editor,updated_at)
        SELECT id,1,title,'Buffer readings until the relay returns.',false,
           knowledge || '{\"status\":\"unverified\",\"checked\":null}'::jsonb,'agent',now()-interval '2 days'
        FROM mira_memory WHERE id=$1").bind(policy).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO mira_memory(id,owner,title,content)
            VALUES ($1,$2,'Garden reports','Use degrees Celsius and show the overnight minimum.')")
        .bind(Uuid::now_v7()).bind(&owner).execute(&mut *tx).await?;
    // The development app does not require an executor or an embedding service.
    sqlx::query(
        "INSERT INTO mira_memory_chunks(memory_id,ordinal,owner,version,title,content)
        SELECT id,0,owner,version,title,content FROM mira_memory WHERE owner=$1",
    )
    .bind(&owner)
    .execute(&mut *tx)
    .await?;
    let token = if let Some(path) = token_file {
        let account = Uuid::now_v7();
        let prefix = Uuid::now_v7().to_string();
        let token = format!("hlb_{prefix}.{}", secret()?);
        sqlx::query("INSERT INTO automation_accounts(id,label,capabilities) VALUES($1,'Codex MCP demo','[\"tasks:read\",\"tasks:write\",\"calendar:read\",\"calendar:write\"]'::jsonb)").bind(account).execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO automation_personal_owners(account_id,owner) VALUES($1,$2)",
        )
        .bind(account)
        .bind(user)
        .execute(&mut *tx)
        .await?;
        sqlx::query("INSERT INTO automation_credentials(id,account_id,prefix,digest,expires_at) VALUES($1,$2,$3,$4,now()+interval '7 days')").bind(Uuid::now_v7()).bind(account).bind(prefix).bind(hex::encode(Sha256::digest(token.as_bytes()))).execute(&mut *tx).await?;
        Some(TokenFile::write(path, &token)?)
    } else {
        None
    };
    tx.commit().await?;
    Ok(token)
}
