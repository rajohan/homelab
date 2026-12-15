-- One entry per PR proposal, plus checks without a proposal. The job and
-- proposal of an automatic improvement can share a UUID. Never pair on ID.
WITH entries AS (
    SELECT p.created_at, p.id, 'code' AS kind,
        jsonb_build_object('kind','code', 'id',p.id, 'title',p.content->>'title',
            'state',p.state, 'message',p.message, 'updatedAt',p.updated_at,
            'commit',p.content->>'commit', 'number',p.number, 'checkId',j.id) AS summary
    FROM mira_code_publications p
    LEFT JOIN mira_code_jobs j ON j.id=p.check_id AND j.owner=p.owner
    WHERE p.owner=$1
    UNION ALL
    SELECT j.created_at, j.id, 'job',
        jsonb_build_object('kind','job', 'id',j.id, 'title',j.content->>'title',
            'state',j.state, 'message',j.message, 'updatedAt',j.updated_at,
            'phase',j.phase, 'cleanup',j.cleanup, 'cancelRequested',j.cancel_requested)
    FROM mira_code_jobs j
    WHERE j.owner=$1 AND NOT EXISTS (
        SELECT FROM mira_code_publications p WHERE p.check_id=j.id AND p.owner=j.owner
    )
)
SELECT summary, created_at, id, kind FROM entries
WHERE $2::timestamptz IS NULL OR (created_at,id,kind)<($2,$3,$4)
ORDER BY created_at DESC,id DESC,kind DESC LIMIT 21
