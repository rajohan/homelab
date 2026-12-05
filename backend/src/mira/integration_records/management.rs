use super::*;

// These transitions only change local intent. A running provider request keeps its
// outcome and its cleanup lease, even if the operator cancels the surrounding job.
pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Versioned>(
        "mira_code_cancel",
        "Cancel a draft or queued code publication.",
    ),
    Operation::operator::<Versioned>(
        "mira_code_inspect",
        "Request inspection of an attempted code publication.",
    ),
    Operation::operator::<Versioned>(
        "mira_code_jobs_cancel",
        "Cancel a code job and allow outstanding cleanup to finish.",
    ),
    Operation::operator::<Versioned>(
        "mira_mail_cancel",
        "Cancel an outgoing draft before delivery starts.",
    ),
    Operation::operator::<Versioned>(
        "mira_publications_cancel",
        "Cancel a draft or queued website publication.",
    ),
    Operation::operator::<Versioned>(
        "mira_social_cancel",
        "Cancel local Moltbook delivery or pending verification.",
    ),
];
macro_rules! cancel_before_dispatch {
    ($table:literal,$message:literal) => {concat!("UPDATE ",$table," SET state='cancelled',message='",$message,
        "',version=version+1,updated_at=now() WHERE owner=$1 AND id=$2 AND version=$3 AND state IN ('draft','queued')")};
}
pub(in crate::mira) async fn call(
    pool: &PgPool,
    owner: &str,
    name: &str,
    input: Value,
) -> Result<Value, Error> {
    let q: Versioned = serde_json::from_value(input)?;
    if q.version < 1 {
        return Err(Error::bad("A positive record version is required."));
    }
    let (action,statement,conflict)=match name{
        "mira_code_cancel"=>("code.cancelled",cancel_before_dispatch!("mira_code_publications","Cancelled before publication."),"This proposal changed or publication already started."),
        "mira_publications_cancel"=>("publication.cancelled",cancel_before_dispatch!("mira_publications","Cancelled before publication."),"This draft changed or publication already started. Refresh to see its outcome."),
        "mira_mail_cancel"=>("mail.cancelled",cancel_before_dispatch!("mira_mail_drafts","Cancelled before sending."),"This draft changed or sending has already started. Refresh to see its outcome."),
        "mira_social_cancel"=>("social.cancelled","UPDATE mira_social_drafts SET state='cancelled',answer=NULL,verification_code=NULL,
            message='Local delivery cancelled. Existing Moltbook content has not been deleted.',version=version+1,updated_at=now()
            WHERE owner=$1 AND id=$2 AND version=$3 AND state IN ('draft','queued','verification_required','queued_verification')","This draft changed or a provider request already started."),
        "mira_code_inspect"=>("code.inspection_requested","UPDATE mira_code_publications SET inspection_requested=true,version=version+1,updated_at=now()
            WHERE owner=$1 AND id=$2 AND version=$3 AND state IN ('published','needs_attention') AND NOT inspection_requested","This proposal changed or inspection is already pending."),
        "mira_code_jobs_cancel"=>("code_jobs.cancel_requested","UPDATE mira_code_jobs SET cancel_requested=true,outcome='cancelled',
            state=CASE WHEN cleanup='not_needed' THEN 'cancelled' ELSE state END,phase=CASE WHEN cleanup='not_needed' THEN 'closed' ELSE phase END,
            version=version+1,updated_at=now() WHERE owner=$1 AND id=$2 AND version=$3 AND cleanup IN ('not_needed','pending') AND state IN ('draft','queued','running','needs_attention')","The job changed. Refresh before cancelling."),
        _=>return Err(Error::missing("Unknown integration action.")),
    };
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, owner).await?;
    let changed = sqlx::query(statement)
        .bind(owner)
        .bind(q.id)
        .bind(q.version)
        .execute(&mut *tx)
        .await?;
    if changed.rows_affected() != 1 {
        return Err(Error::conflict(conflict));
    }
    crate::event(&mut tx, owner, action, &q.id.to_string()).await?;
    let result = if name == "mira_code_jobs_cancel" {
        Collection::for_tool("mira_code_jobs_read")
            .expect("built-in job query")
            .one(&mut *tx, owner, q.id)
            .await?
    } else {
        Value::Null
    };
    tx.commit().await?;
    Ok(result)
}
