SELECT g.id,g.owner,g.computer_id AS "computerId",g.run_id AS "runId",r.conversation_id AS "conversationId",g.keep_open AS "keepOpen",g.mode,g.scope,g.state,g.automatic,
            g.connection_id AS "connectionId",g.target_id AS "targetId",g.run_lease AS "runLease",g.expires_at AS "expiresAt",
            invitation.deadline AS "consentExpiresAt",
            (g.expires_at<=clock_timestamp() OR (g.state='pending' AND invitation.deadline<=clock_timestamp())) AS expired,
            (g.state IN ('pending','active') AND g.expires_at>clock_timestamp()
             AND (g.state<>'pending' OR (invitation.deadline>clock_timestamp()
                 AND r.state='running' AND NOT r.cancel_requested AND r.lease_token=g.run_lease
                 AND r.lease_expires_at>clock_timestamp() AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp())))
             AND c.state='paired' AND c.platform='win32' AND c.version=g.computer_version AND c.connection_id=g.connection_id
             AND c.expires_at>clock_timestamp() AND c.connection_expires_at>clock_timestamp()
             AND (NOT g.automatic OR (c.chat_control AND r.manual AND r.task_id IS NULL
                 AND r.automation_id IS NULL AND r.ceiling_conversation_id IS NULL AND v.parent_run_id IS NULL
                 AND r.settings->>'computer'=g.computer_id::text AND v.settings->>'computer'=g.computer_id::text))
             AND ((g.keep_open AND r.manual AND r.automation_id IS NULL) OR
                (NOT g.keep_open AND r.state='running' AND NOT r.cancel_requested AND r.lease_token=g.run_lease
                 AND r.lease_expires_at>clock_timestamp() AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp())))
             AND v.deleted_at IS NULL AND v.archived_at IS NULL AND coalesce(u.enabled,true)
             AND (r.automation_id IS NULL OR (a.deleted_at IS NULL AND s.enabled AND
                 (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR i.enabled)))
             AND NOT EXISTS (SELECT 1 FROM mira_computer_commands cmd JOIN mira_tool_receipts receipt ON receipt.id=cmd.id
                 JOIN mira_runs command_run ON command_run.id=cmd.run_id AND command_run.owner=cmd.owner
                 WHERE cmd.access_id=g.id AND cmd.state IN ('queued','claimed','completed')
                 AND (cmd.expires_at<=clock_timestamp() OR receipt.state<>'running'
                    OR command_run.state<>'running' OR command_run.cancel_requested OR command_run.lease_token IS DISTINCT FROM cmd.run_lease
                    OR command_run.lease_expires_at<=clock_timestamp() OR (command_run.budget_seconds<>0 AND command_run.started_at+command_run.budget_seconds*interval '1 second'<=clock_timestamp())))
             AND g.controls=jsonb_build_array(coalesce(u.version,1),a.version,s.version,
                 CASE WHEN a.schedule->>'event'='agentmail' THEN i.version END)
            ) IS TRUE AS available,
            greatest(0,least(5000,floor(extract(epoch FROM (least(g.expires_at,c.expires_at,c.connection_expires_at,
                CASE WHEN g.keep_open THEN g.expires_at ELSE least(r.lease_expires_at,r.started_at+nullif(r.budget_seconds,0)*interval '1 second') END)-clock_timestamp()))*1000)))::int AS "validForMs"
        FROM mira_computer_access g JOIN mira_computers c ON c.id=g.computer_id AND c.owner=g.owner
        -- Keep the same clock margin as the session limit in operator::reserve.
        CROSS JOIN LATERAL (SELECT least(g.expires_at,g.created_at+interval '59 seconds') AS deadline) invitation
        JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner
        JOIN mira_conversations v ON v.id=r.conversation_id AND v.owner=g.owner
        LEFT JOIN mira_switches u ON u.owner=g.owner AND u.key='autonomy'
        LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=g.owner
        LEFT JOIN mira_switches s ON s.owner=g.owner AND s.key='automation:'||a.id::text
        LEFT JOIN mira_switches i ON i.owner=g.owner AND i.key='integration:agentmail'
        WHERE g.owner=$1
