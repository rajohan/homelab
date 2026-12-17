-- A revision is also the audit id for the current text. The original id
-- stays stable for paging. Scheduler notes and work outcomes have no revision.
ALTER TABLE public.mira_progress
    ADD COLUMN revision uuid,
    ADD COLUMN edited_at timestamptz,
    ADD CONSTRAINT mira_progress_edited_comment CHECK
        (edited_at IS NULL OR (revision IS NOT NULL AND revision <> id));

-- An operator can also start work from the task. That action writes a
-- similarly attributed receipt, but only comments share the original audit id.
UPDATE public.mira_progress p SET revision=p.id
FROM public.mira_tasks t, public.mira_audit a
WHERE t.id=p.task_id AND t.owner=a.owner AND t.deleted_at IS NULL
    AND p.actor='human:'||t.owner AND a.actor=p.actor AND a.target=t.id::text
    AND a.action='task.progress_added' AND a.id=p.id;

CREATE UNIQUE INDEX mira_progress_revision ON public.mira_progress (revision)
    WHERE revision IS NOT NULL;

-- Keep the existing read paths indexed as corrections join the stream of
-- operator feedback. No comment contents go into the audit or event stream.
DROP INDEX public.mira_audit_task_changes_latest;
DROP INDEX public.mira_audit_task_changes_recent;
DROP INDEX public.mira_audit_task_work_latest;
DROP INDEX public.mira_audit_task_work_recent;
CREATE INDEX mira_audit_task_changes_latest ON public.mira_audit (owner,target,created_at DESC NULLS LAST,id DESC NULLS LAST)
    WHERE actor='human:'||owner AND action IN ('task.created','task.updated','task.progress_added','task.progress_edited','task.progress_deleted');
CREATE INDEX mira_audit_task_changes_recent ON public.mira_audit (created_at)
    WHERE actor='human:'||owner AND action IN ('task.created','task.updated','task.progress_added','task.progress_edited','task.progress_deleted');
CREATE INDEX mira_audit_task_work_latest ON public.mira_audit (owner,target,id DESC NULLS LAST)
    WHERE actor='human:'||owner AND action IN ('task.created','task.updated','task.progress_added','task.progress_edited','task.progress_deleted');
CREATE INDEX mira_audit_task_work_recent ON public.mira_audit (created_at)
    WHERE actor='human:'||owner AND action IN ('task.auto_start_requested','task.resume_requested','task.updated','task.progress_added','task.progress_edited','task.progress_deleted');
