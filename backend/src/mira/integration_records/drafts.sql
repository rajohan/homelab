-- $1 is the owner, $2 the allowed integration kinds. Drafts and their tool receipts
-- commit together. Only code jobs record which receipt created the current content.
WITH actions AS (
        SELECT id,'code' AS kind,created_at,state,owner,conversation_id,NULL::uuid AS receipt FROM mira_code_publications
        UNION ALL SELECT id,'job',created_at,CASE WHEN cleanup='pending' THEN 'needs_attention' ELSE state END,owner,conversation_id,source_receipt_id FROM mira_code_jobs
        UNION ALL SELECT id,'mail',created_at,state,owner,conversation_id,NULL FROM mira_mail_drafts
        UNION ALL SELECT id,'publication',created_at,state,owner,conversation_id,NULL FROM mira_publications
        UNION ALL SELECT id,'social',created_at,state,owner,conversation_id,NULL FROM mira_social_drafts
    ), owned AS (
        SELECT id,kind,created_at,conversation_id,receipt,
            (SELECT c.id FROM mira_conversations c
             WHERE c.id=actions.conversation_id AND c.owner=$1 AND c.deleted_at IS NULL
               AND (NOT EXISTS(SELECT FROM mira_runs r WHERE r.conversation_id=c.id AND NOT r.manual)
                    OR EXISTS(SELECT FROM mira_runs r WHERE r.conversation_id=c.id AND r.manual))) AS chat
        FROM actions WHERE state='draft' AND owner=$1 AND kind=ANY($2::text[])
)
