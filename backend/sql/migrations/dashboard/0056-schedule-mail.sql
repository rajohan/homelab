-- Preserve existing schedules and in-flight work. New schedules opt into
-- message content only for an incoming email trigger or an explicit choice.
ALTER TABLE mira_automations ADD COLUMN mail_scope text NOT NULL DEFAULT 'none'
    CHECK (mail_scope IN ('none', 'counts', 'message', 'thread', 'inbox'));
UPDATE mira_automations SET mail_scope=CASE kind
    WHEN 'brief' THEN 'counts' WHEN 'improvement' THEN 'none' ELSE 'inbox' END;

-- A running job or a step already in the queue cannot inherit broader access.
ALTER TABLE mira_runs ADD COLUMN mail_scope text
    CHECK (mail_scope IN ('none', 'counts', 'message', 'thread', 'inbox'));
UPDATE mira_runs r SET mail_scope=a.mail_scope FROM mira_automations a
    WHERE a.id=r.automation_id AND a.owner=r.owner AND a.kind=r.automation_kind
    AND r.state IN ('queued', 'running');
