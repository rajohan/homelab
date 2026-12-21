-- A pending sign-in from revision 43 must never request a sign-out.
ALTER TABLE public.mira_chatgpt_login
    ADD COLUMN action text DEFAULT 'login' NOT NULL,
    ADD COLUMN target_session text,
    ADD COLUMN invalidated_at timestamp with time zone,
    ADD CONSTRAINT mira_chatgpt_login_action CHECK ((action = 'login' AND target_session IS NULL) OR
        (action IN ('switch', 'logout') AND target_session IS NOT NULL AND
         target_session ~ '^[0-9a-f]{64}$' AND worker_id IS NOT NULL));
