SET default_tablespace = '';

SET default_table_access_method = heap;

CREATE TABLE public.auth_audit_events (
    id uuid NOT NULL,
    user_id uuid,
    event text NOT NULL,
    created_at timestamp with time zone NOT NULL
);

CREATE TABLE public.auth_challenges (
    digest text NOT NULL,
    user_id uuid NOT NULL,
    session_id uuid,
    purpose text NOT NULL,
    encrypted_data text NOT NULL,
    expires_at timestamp with time zone NOT NULL
);

CREATE TABLE public.auth_factors (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    kind text NOT NULL,
    label text NOT NULL,
    credential_id text,
    encrypted_data text NOT NULL,
    counter bigint DEFAULT 0 NOT NULL,
    created_at timestamp with time zone NOT NULL,
    last_used_at timestamp with time zone
);

CREATE TABLE public.auth_grant_sessions (
    grant_id text NOT NULL,
    client_id text,
    encrypted_logout text,
    session_id uuid NOT NULL,
    user_id uuid NOT NULL
);

CREATE TABLE public.auth_logout_outbox (
    id text NOT NULL,
    encrypted_data text NOT NULL,
    created_at timestamp with time zone NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    next_attempt_at timestamp with time zone NOT NULL,
    attempts integer DEFAULT 0 NOT NULL
);

CREATE TABLE public.auth_mail_outbox (
    id uuid NOT NULL,
    proof_digest text,
    encrypted_data text NOT NULL,
    created_at timestamp with time zone NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    next_attempt_at timestamp with time zone NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    sent_at timestamp with time zone
);

CREATE TABLE public.auth_oidc_approvals (
    user_id uuid NOT NULL,
    client_id text NOT NULL,
    client_name text NOT NULL,
    fingerprint text NOT NULL,
    scopes jsonb NOT NULL,
    approved_at timestamp with time zone NOT NULL
);

CREATE TABLE public.auth_oidc_records (
    digest text NOT NULL,
    model text NOT NULL,
    encrypted_data text NOT NULL,
    grant_id text,
    uid text,
    user_code text,
    consumed_at integer,
    expires_at timestamp with time zone NOT NULL
);

CREATE TABLE public.auth_rate_buckets (
    digest text NOT NULL,
    attempts integer NOT NULL,
    expires_at timestamp with time zone NOT NULL
);

CREATE TABLE public.auth_recovery_codes (
    user_id uuid NOT NULL,
    digest text NOT NULL
);

CREATE TABLE public.auth_sessions (
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    token_hash text NOT NULL,
    remember boolean DEFAULT false NOT NULL,
    created_at timestamp with time zone NOT NULL,
    last_seen_at timestamp with time zone NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    password_at timestamp with time zone NOT NULL,
    mfa_at timestamp with time zone,
    user_agent text NOT NULL
);

CREATE TABLE public.auth_users (
    id uuid NOT NULL,
    username text NOT NULL,
    email text NOT NULL,
    email_verified boolean DEFAULT false NOT NULL,
    password_hash text NOT NULL,
    groups jsonb NOT NULL,
    created_at timestamp with time zone NOT NULL
);

ALTER TABLE ONLY public.auth_audit_events
    ADD CONSTRAINT auth_audit_events_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.auth_challenges
    ADD CONSTRAINT auth_challenges_pkey PRIMARY KEY (digest);

ALTER TABLE ONLY public.auth_factors
    ADD CONSTRAINT auth_factors_credential_id_key UNIQUE (credential_id);

ALTER TABLE ONLY public.auth_factors
    ADD CONSTRAINT auth_factors_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.auth_grant_sessions
    ADD CONSTRAINT auth_grant_sessions_pkey PRIMARY KEY (grant_id);

ALTER TABLE ONLY public.auth_logout_outbox
    ADD CONSTRAINT auth_logout_outbox_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.auth_mail_outbox
    ADD CONSTRAINT auth_mail_outbox_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.auth_oidc_approvals
    ADD CONSTRAINT auth_oidc_approvals_pkey PRIMARY KEY (user_id, client_id);

ALTER TABLE ONLY public.auth_oidc_records
    ADD CONSTRAINT auth_oidc_records_pkey PRIMARY KEY (digest);

ALTER TABLE ONLY public.auth_rate_buckets
    ADD CONSTRAINT auth_rate_buckets_pkey PRIMARY KEY (digest);

ALTER TABLE ONLY public.auth_recovery_codes
    ADD CONSTRAINT auth_recovery_codes_pkey PRIMARY KEY (user_id, digest);

ALTER TABLE ONLY public.auth_sessions
    ADD CONSTRAINT auth_sessions_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.auth_sessions
    ADD CONSTRAINT auth_sessions_token_hash_key UNIQUE (token_hash);

ALTER TABLE ONLY public.auth_users
    ADD CONSTRAINT auth_users_email_key UNIQUE (email);

ALTER TABLE ONLY public.auth_users
    ADD CONSTRAINT auth_users_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.auth_users
    ADD CONSTRAINT auth_users_username_key UNIQUE (username);

CREATE INDEX auth_audit_user_time_idx ON public.auth_audit_events USING btree (user_id, created_at);

CREATE INDEX auth_challenges_expiry_idx ON public.auth_challenges USING btree (expires_at);

CREATE INDEX auth_factors_user_idx ON public.auth_factors USING btree (user_id);

CREATE INDEX auth_oidc_expiry_idx ON public.auth_oidc_records USING btree (expires_at);

CREATE INDEX auth_oidc_grant_idx ON public.auth_oidc_records USING btree (grant_id);

CREATE INDEX auth_oidc_uid_idx ON public.auth_oidc_records USING btree (uid);

CREATE INDEX auth_sessions_user_idx ON public.auth_sessions USING btree (user_id);

ALTER TABLE ONLY public.auth_audit_events
    ADD CONSTRAINT auth_audit_events_user_id_auth_users_id_fkey FOREIGN KEY (user_id) REFERENCES public.auth_users(id) ON DELETE SET NULL;

ALTER TABLE ONLY public.auth_challenges
    ADD CONSTRAINT auth_challenges_session_id_auth_sessions_id_fkey FOREIGN KEY (session_id) REFERENCES public.auth_sessions(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.auth_challenges
    ADD CONSTRAINT auth_challenges_user_id_auth_users_id_fkey FOREIGN KEY (user_id) REFERENCES public.auth_users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.auth_factors
    ADD CONSTRAINT auth_factors_user_id_auth_users_id_fkey FOREIGN KEY (user_id) REFERENCES public.auth_users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.auth_grant_sessions
    ADD CONSTRAINT auth_grant_sessions_session_id_auth_sessions_id_fkey FOREIGN KEY (session_id) REFERENCES public.auth_sessions(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.auth_grant_sessions
    ADD CONSTRAINT auth_grant_sessions_user_id_auth_users_id_fkey FOREIGN KEY (user_id) REFERENCES public.auth_users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.auth_mail_outbox
    ADD CONSTRAINT auth_mail_outbox_proof_digest_auth_challenges_digest_fkey FOREIGN KEY (proof_digest) REFERENCES public.auth_challenges(digest) ON DELETE CASCADE;

ALTER TABLE ONLY public.auth_oidc_approvals
    ADD CONSTRAINT auth_oidc_approvals_user_id_auth_users_id_fkey FOREIGN KEY (user_id) REFERENCES public.auth_users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.auth_recovery_codes
    ADD CONSTRAINT auth_recovery_codes_user_id_auth_users_id_fkey FOREIGN KEY (user_id) REFERENCES public.auth_users(id) ON DELETE CASCADE;

ALTER TABLE ONLY public.auth_sessions
    ADD CONSTRAINT auth_sessions_user_id_auth_users_id_fkey FOREIGN KEY (user_id) REFERENCES public.auth_users(id) ON DELETE CASCADE;
