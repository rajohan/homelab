use super::*;

/// Confirm that the agent actually read the cited record in this run.
/// A receipt proves access to the source, not the agent's interpretation.
pub(super) async fn checked(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    run: Option<Uuid>,
    q: &Contribution,
) -> Result<NaiveDate, Error> {
    let missing = || {
        Error::bad(
            "Cite a dated finding from a completed task, report or successful job read in this run.",
        )
    };
    let run = run.ok_or_else(|| Error::forbidden("Agent review needs an active run."))?;
    if q.conflicting || q.kind == Kind::Decision {
        return Err(Error::bad(
            "Leave decisions and conflicts for the operator.",
        ));
    }
    let source = q.sources.first().ok_or_else(missing)?;
    let date = source.date.ok_or_else(missing)?;
    bounded(source.claim.as_deref().ok_or_else(missing)?, 1, 600)?;
    let path = source.url.as_deref().ok_or_else(missing)?;
    let (tool, id, number) = if let Some(value) = path.strip_prefix("/reports/") {
        ("mira_reports_read", Some(value), None)
    } else if let Some(value) = path.strip_prefix("/tasks?task=") {
        let number = value.parse::<i32>().map_err(|_| missing())?;
        if number <= 0 || value != number.to_string() {
            return Err(missing());
        }
        ("tasks_read", None, Some(number))
    } else if let Some(value) = path
        .strip_prefix("/jobs?run=")
        .and_then(|s| s.strip_suffix("#history"))
    {
        ("ops_jobs_detail", Some(value), None)
    } else {
        return Err(missing());
    };
    let id = id
        .map(|value| {
            let id = Uuid::parse_str(value).map_err(|_| missing())?;
            if value != id.to_string() {
                return Err(missing());
            }
            Ok(id)
        })
        .transpose()?;
    let input = match id {
        Some(id) => json!({"id":id}),
        None => json!({"number":number}),
    };
    // Same single-field JSON and spelling as the tool dispatch receipt.
    // A deleted or changed record cannot be reviewed from an earlier read.
    let valid = sqlx::query_scalar::<_,bool>(
        "SELECT EXISTS (SELECT FROM mira_tool_receipts t
          JOIN mira_runs r ON r.id=t.run_id AND r.owner=$1
          WHERE t.run_id=$2 AND t.tool=$3 AND t.state='succeeded' AND t.read_only
            AND (r.automation_kind IS DISTINCT FROM 'memory' OR starts_with(t.call_id,'knowledge:'))
            AND t.input_hash=encode(sha256(convert_to($4,'UTF8')),'hex')
            AND CASE t.tool
              WHEN 'mira_reports_read' THEN EXISTS (
                SELECT FROM mira_reports p WHERE p.id=$5 AND p.owner=r.owner
                AND p.run_id IS DISTINCT FROM r.id AND p.deleted_at IS NULL
                AND NOT EXISTS (SELECT FROM mira_runs source WHERE source.id=p.run_id
                                AND source.automation_kind='memory')
                AND p.created_at<=t.created_at AND (p.created_at AT TIME ZONE 'Europe/Oslo')::date=$7)
              WHEN 'tasks_read' THEN EXISTS (
                SELECT FROM mira_tasks a WHERE a.task_number=$6 AND a.owner=r.owner
                AND a.status='done' AND a.deleted_at IS NULL AND a.updated_at<=t.created_at
                AND (a.updated_at AT TIME ZONE 'Europe/Oslo')::date=$7)
              WHEN 'ops_jobs_detail' THEN EXISTS (
                SELECT FROM job_runs j WHERE j.id=$5 AND j.state='succeeded' AND j.finished_at<=t.created_at
                AND (j.finished_at AT TIME ZONE 'Europe/Oslo')::date=$7)
              ELSE false END)",
    )
    .bind(owner).bind(run).bind(tool).bind(input.to_string())
    .bind(id).bind(number)
    .bind(date)
    .fetch_one(&mut **tx)
    .await?;
    if !valid {
        return Err(missing());
    }
    Ok(chrono::Utc::now()
        .with_timezone(&chrono_tz::Europe::Oslo)
        .date_naive())
}

// An agent may summarize a choice made in its own interactive turn. The short
// matching phrase is only for locating a single operator reply. Store the link,
// never a copy of the conversation or a caller-supplied assertion of authorship.
pub(super) async fn decision(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    run: Option<Uuid>,
    phrase: &str,
) -> Result<Source, Error> {
    let run =
        run.ok_or_else(|| Error::forbidden("A chat decision needs an active turn."))?;
    let phrase = bounded(phrase, 5, 240)?;
    memory::plain("", phrase)?;
    let replies = sqlx::query_as::<_, (Uuid, Uuid, NaiveDate)>(
        "WITH turn AS (
            SELECT r.* FROM mira_runs r
            JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            WHERE r.id=$1 AND r.owner=$2 AND r.manual AND r.automation_id IS NULL
              AND r.automation_kind IS NULL AND r.state='running' AND NOT r.cancel_requested
              AND r.task_change_id IS NULL AND NOT r.task_auto_started AND NOT r.task_resumed
              AND c.parent_run_id IS NULL AND c.deleted_at IS NULL AND c.archived_at IS NULL
        ), inputs AS (
            SELECT user_message_id AS id,conversation_id,'run.queued' AS action FROM turn
            UNION ALL
            SELECT i.id,i.conversation_id,'chat.guidance_queued'
            FROM turn r JOIN mira_chat_inputs i ON i.owner=r.owner
              AND i.run_id=r.id AND i.conversation_id=r.conversation_id
            WHERE i.state IN ('continued','delivered') AND NOT i.handoff
        )
        SELECT m.conversation_id,p.id,(p.created_at AT TIME ZONE 'Europe/Oslo')::date
        FROM inputs i JOIN mira_messages m ON m.id=i.id AND m.conversation_id=i.conversation_id
        JOIN mira_message_replies p ON p.message_id=m.id
        WHERE m.role='user' AND m.state='completed' AND m.sender IS NULL AND m.speech_id IS NULL
          AND NOT EXISTS (SELECT FROM jsonb_array_elements(m.parts) part
              WHERE part->>'id'=p.id::text AND part->>'role'='assistant')
          AND strpos(substring(m.content FROM p.offset+1 FOR coalesce(p.end_offset,length(m.content))-p.offset),$3)>0
          AND EXISTS (SELECT FROM mira_audit a WHERE a.id=m.id AND a.owner=$2
              AND a.actor='human:'||a.owner AND a.action=i.action)
        LIMIT 2"
    )
    .bind(run).bind(owner).bind(phrase).fetch_all(&mut **tx).await?;
    let [(chat, reply, date)] = replies.as_slice() else {
        return Err(Error::bad(
            "Use a distinctive phrase from one direct operator message in this turn.",
        ));
    };
    Ok(Source {
        label: "Operator message".into(),
        date: Some(*date),
        url: Some(format!("/mira/{chat}?message={reply}")),
        claim: None,
    })
}
