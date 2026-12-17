-- The author of a normal note may correct it. A later run must be in
-- the same open conversation under the same specialist id. A delegated
-- assignment cannot edit its parent's comments or a previous assignment.
n.revision IS NOT NULL AND ($4::text=n.actor OR ($5::uuid IS NOT NULL AND EXISTS (
    SELECT FROM mira_runs writer
    JOIN mira_runs current_run ON current_run.id=$5 AND current_run.owner=writer.owner
        AND current_run.conversation_id=writer.conversation_id
        AND (current_run.settings->>'agent') IS NOT DISTINCT FROM (writer.settings->>'agent')
    JOIN mira_conversations c ON c.id=writer.conversation_id AND c.owner=writer.owner
    WHERE writer.owner=t.owner AND writer.id=CASE WHEN n.actor LIKE 'mira:%'
        AND pg_input_is_valid(substr(n.actor,6),'uuid') THEN substr(n.actor,6)::uuid END
        AND c.parent_run_id IS NULL AND c.deleted_at IS NULL AND c.archived_at IS NULL
        AND current_run.ceiling_conversation_id IS NULL AND writer.ceiling_conversation_id IS NULL
        AND current_run.manual AND writer.manual AND current_run.automation_id IS NULL
        AND writer.automation_id IS NULL AND current_run.state='running'
        AND NOT current_run.cancel_requested AND current_run.lease_expires_at>clock_timestamp()
        AND (writer.settings->>'agent' IS NULL OR EXISTS(
            SELECT FROM mira_agents a WHERE a.owner=writer.owner AND a.id::text=writer.settings->>'agent'))
)))
