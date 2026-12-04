DELETE FROM mira_computers WHERE id IN (
    SELECT c.id FROM mira_computers c
    WHERE (c.state = 'revoked' OR (c.state = 'pending' AND c.expires_at <= now()))
      AND c.created_at < now() - interval '1 hour'
      AND NOT EXISTS (SELECT FROM mira_computer_access a WHERE a.computer_id = c.id)
    ORDER BY c.created_at, c.id
    LIMIT 100 FOR UPDATE OF c SKIP LOCKED
)
