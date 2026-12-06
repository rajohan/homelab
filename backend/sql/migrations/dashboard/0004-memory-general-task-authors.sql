-- A memory marked general is attached to every run that uses saved memory. The index
-- serves the lookup of who else wrote a task, which runs on every task read.
SET LOCAL lock_timeout = '15s';

ALTER TABLE mira_memory ADD COLUMN general boolean DEFAULT false NOT NULL;

CREATE INDEX mira_audit_task_other_authors ON mira_audit USING btree (owner, target)
    WHERE actor <> ('human:' || owner) AND action IN ('task.created', 'task.updated');
