use crate::{
    Error,
    ops::{Publication, publish_notification},
};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

pub(super) async fn fingerprint(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
) -> Result<String, Error> {
    Ok(sqlx::query_scalar(include_str!("observations_hash.sql"))
        .bind(owner)
        .bind(id)
        .fetch_one(&mut **tx)
        .await?)
}

/// Record notification baselines with the terminal result, using the same recipient and
/// alert source as the web dashboard so reports are never visible to a different owner.
pub(super) async fn notify(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<(), Error> {
    let r=sqlx::query("SELECT r.owner,r.automation_id,r.state,r.message,r.observation_hash,a.delivery,a.title,
      (SELECT count(*) FROM mira_reports p WHERE p.run_id=r.id AND p.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM mira_improvements i WHERE i.report_id=p.id AND i.owner=p.owner)) AS reports
      FROM mira_runs r LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner WHERE r.id=$1 AND r.state IN ('completed','failed','needs_attention')
      AND NOT EXISTS(SELECT 1 FROM mira_conversations c WHERE c.id=r.conversation_id AND c.parent_run_id IS NOT NULL)
      AND (r.manual OR r.automation_id IS NULL OR (a.deleted_at IS NULL AND EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=r.owner AND s.key='automation:'||a.id::text AND s.enabled)
      AND NOT EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=r.owner AND s.key='autonomy' AND NOT s.enabled)
      AND (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=r.owner AND s.key='integration:agentmail' AND s.enabled))))")
      .bind(id).fetch_optional(&mut **tx).await?;
    let Some(r) = r else { return Ok(()) };
    let mode = r.get::<Option<String>, _>("delivery");
    if mode.as_deref() == Some("silent") {
        return Ok(());
    }
    let owner: String = r.get("owner");
    let automation = r.get::<Option<Uuid>, _>("automation_id");
    let key = automation.unwrap_or(id).to_string();
    let failed = r.get::<String, _>("state") != "completed";
    let fingerprint = if failed {
        sqlx::query_scalar::<_,String>("SELECT 'failure:'||encode(sha256(convert_to(jsonb_build_array(r.state,r.message,COALESCE((SELECT jsonb_agg(to_jsonb(s)) FROM(SELECT tool,input_hash,state,message FROM mira_tool_receipts WHERE run_id=r.id ORDER BY tool,input_hash,state,message LIMIT 32)s),'[]'::jsonb))::text,'UTF8')),'hex') FROM mira_runs r WHERE r.id=$1").bind(id).fetch_one(&mut **tx).await?
    } else {
        format!(
            "completed:{}",
            r.get::<Option<String>, _>("observation_hash")
                .unwrap_or_else(|| id.to_string())
        )
    };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('mira:notice:'||$1,0))")
        .bind(&key)
        .execute(&mut **tx)
        .await?;
    let changed=sqlx::query("INSERT INTO mira_notice_state(owner,key,fingerprint) VALUES($1,$2,$3) ON CONFLICT(owner,key) DO UPDATE SET fingerprint=EXCLUDED.fingerprint WHERE mira_notice_state.fingerprint<>EXCLUDED.fingerprint").bind(&owner).bind(&key).bind(fingerprint).execute(&mut **tx).await?.rows_affected()>0;
    let count: i64 = r.get("reports");
    if (!changed && (failed || mode.as_deref() == Some("changes")))
        || (!failed && (automation.is_none() || count == 0))
    {
        return Ok(());
    }
    let (title, message, severity, destination) = if failed {
        (
            "Mira needs attention",
            "An execution did not complete. Review its result before retrying.".into(),
            "warning",
            "mira",
        )
    } else {
        (
            "Mira report ready",
            format!(
                "{} produced {}.",
                r.get::<Option<String>, _>("title")
                    .unwrap_or_else(|| "An automation".into()),
                if count == 1 { "a report" } else { "reports" }
            ),
            "info",
            "reports",
        )
    };
    let publication = Publication {
        key: id.to_string(),
        title: title.into(),
        message,
        severity: severity.into(),
        destination: Some(destination.into()),
    };
    publish_notification(tx, "mira", &publication, Some(&format!("human:{owner}")))
        .await?;
    Ok(())
}
