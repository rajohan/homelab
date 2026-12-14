# Identity operations

## Scoped configuration

Start with the nonsecret `.env.example` for the runtime settings. Empty secret placeholders intentionally
prevent production startup. Use Doppler injection or the existing root-protected RAM delivery,
not committed env files, Docker build arguments or machine-specific project helpers.

Use separate least-privilege runtime configs: `apps_homelab_auth` on Edge and
`apps_homelab_dashboard` on Main. A single canonical value may be referenced by consumers;
do not copy the same credential into unrelated configs. Neither scope needs host access.

A missing or invalid setting stops Auth before it serves. Its log line
`Identity configuration is invalid` gives the setting and what it must be, for example
`HOMELAB_AUTH_STEP_UP_MAX_AGE_SECONDS must be a whole number between 30 and 3600 seconds`,
never the value. Administrative commands print the same reason. Other startup failures
keep their fixed message, because certificate and SQL errors can repeat secret values.

Auth reads `HOMELAB_AUTH_RESEND_API_KEY` from its own scope. The move from
`RESEND_API_KEY` was verified on 2026-09-15. Keep the canonical value in
`prd` and a reference in the Auth scope. Dashboard needs no Resend access.
Set `HOMELAB_AUTH_EMAIL_FROM` to a verified sender and qualify delivery
before enabling email verification or recovery on a new deployment.

## Database and keys

Provision a dedicated auth database and owner, not PostgreSQL superuser access or an app's
existing database. Production requires `sslmode=verify-full`, trusted CA roots and matching
server name. The Rust identity service uses a SQLx pool of up to seven connections.

Prefer direct PostgreSQL for this small identity pool. If using PgBouncer, separately test
prepared-statement support/session pooling, ownership, migrations and reconnection. Do not
silently change the project's SQL driver options to accommodate an unqualified pool.

Generate independent random material with `homelab-auth generate-keys` **only in a private
operator terminal or a protected pipe to the secret manager**. Its JSON output contains private
keys; never paste it into an issue, chat or CI log. It generates the data key, proxy
key, RSA JWKS and dashboard session key. Set `HOMELAB_DASHBOARD_OIDC_AUTH_METHOD` to match the dashboard client's
`token_endpoint_auth_method` in `HOMELAB_AUTH_CLIENTS`: `client_secret_post` (default) or
`client_secret_basic`. Check both methods when qualifying changes to login.

Each OIDC client also needs its own random secret
(at least 32 characters). Do not reuse the shared human web password.

Initialize an empty identity database with its scoped connection in `DATABASE_URL`:

```sh
homelab-db identity init
```

For an existing deployment, follow the [baseline prerequisites](operations.md#configuration-and-rollout).
Run `homelab-db identity inspect` and `homelab-db identity adopt` against the
versioned database while writers are stopped. Verify revision 1 again with `inspect`.
The SQL source is `backend/sql/baseline/identity.sql`. An unversioned database
needs the older conversion procedure in the prerequisites. Never edit its journal by hand.
The Auth image contains both executables. Supply private JSON on standard input
to `homelab-auth create-user` to create the first operator.

```json
{
    "username": "operator",
    "email": "operator@example.test",
    "password": "<private password>",
    "groups": ["admins"]
}
```

Replace placeholders privately. Passwords do not belong in shell arguments/history. This is
not an example to copy into a shared terminal log. The optional `id` field is a UUID reserved
for an approved account-linking migration. Email starts unverified.
Account creation also queues the first verification email atomically. The running auth
worker delivers it through Resend with normal retries. Its link expires after 30 minutes,
only confirms that initial mailbox, and does not sign the user in. Opening the link
submits the proof in the browser and returns to the auth entry page with a success notice;
no additional Verify button is required.

Recovery uses the same private-stdin pattern with `username` and `password`:
`homelab-auth recover-user`; add `--reset-mfa` only when approved. It revokes sessions and pending
proofs and records an operator recovery event. It does not silently disable MFA.

## Backup, recovery and rotation

Use the existing PostgreSQL/PBS backup system. Include the auth schema, migrations/release
reference and independently recoverable encryption/signing keys from Doppler. Database files
alone cannot decrypt factors or protocol state without the data key. Do not add one-off
production dumps, Kopia or another parallel backup job.

Restore into an isolated database first, with the matching keys and no outbound email/client
traffic. Verify account records, factor payload readability and a synthetic login. Decide
explicitly whether restored sessions are revoked before service resumes. Never restore an old
identity database over a live one as a casual application rollback.

The supported offline data-key rotation command processes all six encrypted record types in
bounded batches within one PostgreSQL transaction. Password hashes, account IDs, factors and
their metadata are preserved. A corrupt record, wrong old key, or failed verification aborts
the whole operation; the database remains encrypted with the old key. On an isolated copy, exercise multiple batches, every encrypted column,
rollback and rotation back to the original key.

1. Take the normal verified PBS backup and retain its matching old key securely.
2. Stop **all** auth replicas, background workers and administrative writers. Rotation is an
   offline maintenance operation; table locks protect the transaction, not an old process
   restarted with the wrong key after commit.
3. Keep the current `HOMELAB_AUTH_ENCRYPTION_KEY` injected. Supply private JSON on stdin:
   `{ "nextEncryptionKey": "<new random 32-byte base64 key>" }`.
   Do not put keys in command arguments, repository files, chat or logs.
4. Run `homelab-auth rotate-data-key --check`. It verifies every candidate without
   modifying records.
5. With services still stopped, supply the same private input to
   `homelab-auth rotate-data-key --service-stopped`. This commits the verified
   re-encryption atomically and reports only per-table counts.
6. Update the canonical Doppler data key to the new value **before restarting any auth
   process**, then verify readiness, TOTP/WebAuthn and normal login. These are two operational
   steps: PostgreSQL and Doppler cannot be committed as one transaction. If secret publication
   fails, leave services stopped, retain both keys and resume publication or rotate back.
   Never start the old key against the newly encrypted database.

The old key remains necessary for pre-rotation PBS backups. Do not delete it until their
retention has elapsed. Existing encrypted ForwardAuth cookies become invalid and re-enter SSO;
persistent MFA enrollment is retained. The dashboard's separate key is not changed.
Replacing the dashboard session key invalidates its JWE cookies. For signing rotation, publish old and
new identified public JWKs through the overlap period; qualify which key is selected for new
signatures and do not remove a key while valid tokens still reference it.

## Monitoring

The monitoring inventory probes `/health/ready` over IPv4 and IPv6 for both Auth and
dashboard. Check `/health/live` separately when diagnosing an outage. Production startup checks the identity revision against the release.
Readiness checks required tables. Neither applies migrations. Use
`homelab-db identity inspect` for the full schema fingerprint check.
Dashboard readiness checks configured
identity wiring, not every downstream dependency. Also probe a synthetic unauthenticated
protected endpoint for denial, OIDC discovery/JWKS and actual Resend delivery status separately.

Watch the Auth service for persistent readiness failures, `Identity maintenance failed`,
repeated `Request failed` messages and delivery failures. The first failed attempt
for a queued email emits `email_delivery_failed`. A later retry may succeed.
Do not ingest credentials, client data or callback tokens.

## Release and recovery checks

1. Use reviewed image digests and verify the scoped credentials, database TLS,
   schema revision, approved sender and an isolated PBS restore.
2. Qualify password, email, TOTP, recovery codes, USB and NFC security keys,
   cancellation, Settings replay and session revocation with disposable accounts.
3. Before changing an issuer or client, record callbacks, subject mappings, groups,
   ForwardAuth consumers and public media exceptions. Preserve client identifiers.
   A changed RP ID may require WebAuthn enrollment again.
4. Check both client authentication methods, refresh and logout, expired sessions,
   proxy header handling and deliberate unauthenticated API access. Verify desktop,
   mobile and media consumers, pgAdmin identity headers, local and Mesh access.
5. Get explicit approval for routing or account changes. Test a single client first.
   Keep the previous routing, client configuration, keys and matching database backup
   available. If verification fails, restore that configuration and reconcile any
   writes before switching back. Never merge live identity stores.

## Removing the last security method

Removing one factor while another remains preserves the current session's OIDC grants.
The last factor cannot be removed and MFA cannot be turned off: register the replacement
first, then remove the old one. Only the operator CLI's `--reset-mfa` clears every factor.
The account can then only sign in with its password and register a new factor in dashboard
Settings: the sign-in sends it to the dashboard, which shows only the security methods until
one is registered. This needs the dashboard to be running. Accounts that have a factor sign
in to other services while the dashboard is down; an account without one waits for it.

## Browser request and WebAuthn boundaries

The private dashboard API (`/api/mcp`) requires an `Origin` header that exactly matches the
dashboard on every request, before it validates a session or records activity. Requests
without it, including same-site sibling requests, are rejected. `Sec-Fetch-Site` is not
consulted. Passive session polling does not renew the idle deadline.

WebAuthn RP IDs are checked against the Public Suffix List, including private suffixes.
Use an owned domain covering the approved UI origins, not a suffix such as `com`, `co.uk`
or `github.io`. The explicit development mode permits `localhost`; production does not.
The suffix list is bundled in the pinned Rust `psl` dependency, with no startup network lookup.

## Public resource exceptions

`HOMELAB_AUTH_POLICY_FILE` selects a deployment-owned YAML policy, for example
`/etc/homelab-auth/access-policy.yml` on Edge. Start from
`apps/auth/config/access-policy.homelab.yml`; the file contains a top-level `routes`
list. Keep this non-secret policy in version control, mount it read-only in the auth
deployment and restart auth after a reviewed edit. Secret values remain in Doppler.
The Rust service reads the policy file. The old `HOMELAB_AUTH_ROUTES` variable has no effect.
A missing, malformed, oversized or schema-invalid policy prevents configured startup.
Unknown origins remain denied; an empty list grants no ForwardAuth destinations.

Each route is a per-origin allowlist for ForwardAuth. `publicPaths` matches exact
paths; `publicPrefixes` matches path-segment prefixes ending in `/`, never the whole root.
Unknown origins are denied. Other paths require a current MFA session and an allowed group.
Encoded ambiguous separators cannot turn a protected path into a public exception.

These exceptions bypass Homelab sign-in only. An app's own manifest/configuration token,
API key or other endpoint checks still apply. Before changing routes, inventory the actual Stremio
routes, including token-prefixed paths, and qualify unauthenticated manifests, catalogs,
metadata, streams and subtitles without exposing the configuration/admin pages.
Ordered `resourceRules` use Rust's `regex` crate on the normalized URL path without
the query string. Patterns must start with `^/` or `(?i)^/`. The first matching rule
wins (`bypass`, `two_factor` or `deny`). Put admin restrictions before public exceptions.
No match defaults to MFA and the route's groups; unknown origins are denied. YAML `&admin`
defines a reusable rule and `*admin` reuses it, rather than acting as a wildcard.

The checked-in policy originated from Edge's Authelia configuration on 2026-09-15.
It now lists 13 origins. Compare it with the deployed policy before any routing change.
Attach ForwardAuth to each protected Traefik router; a policy cannot protect a service
whose router bypasses the middleware. Do not wrap the auth service in its own login middleware:
its public login/OIDC endpoints and authenticated account APIs enforce their own boundaries.

## Recovery queue and passive account reads

Account snapshots never extend session activity, whether reached through the dashboard
BFF or directly on auth. Authenticated same-origin dashboard API work and successful security
operations remain active; passive polling cannot defeat idle expiry.

Password-reset requests always enqueue the same encrypted job before responding.
Account lookup and recovery eligibility are evaluated by the existing maintenance worker,
not on the public request's timing path. Unknown and unverified accounts produce no email.
Proof emails reference their challenge with a cascading foreign key; replacing, consuming
or revoking that challenge also removes its queued message, including delayed retries.

## OIDC logout delivery and client qualification

Clients opt in with both `backchannel_logout_uri` (exact HTTPS endpoint) and
`backchannel_logout_session_required: true`. Optional `groups` defaults to `["admins"]`.
A fresh grant gets a fresh protocol SID. Signed logout tokens are produced by the Rust identity service with issuer, audience, issued time, event, JTI, subject and SID;
they contain no nonce. Settings revocation, recovery, expiry and confirmed RP logout revoke
central grants and atomically enqueue encrypted notifications.

The maintenance worker processes at most five messages per pass, with exponential retry from
15 seconds up to five minutes and a 24-hour expiry. Downstream failure never restores central
access. Confirmed RP logout wakes the worker. A receiver may get the same SID
more than once and must accept repeated invalidation. A changed/removed endpoint is not sent old session data.
The first failed attempt emits `oidc_logout_delivery_failed`. Cleanup reports the number
of expired, undelivered entries in `oidc_logout_delivery_expired`. Investigate those clients
separately. Central revocation alone cannot confirm a remote logout.

Only registered exact logout endpoints may receive outbound OIDC POSTs. Redirects are not
followed. Dynamic registration and remote client metadata/JWKS are not enabled. Private LAN
destinations are allowed only through this operator-managed endpoint inventory.

The dashboard BFF has no independently authorized server-side session: it checks central
state on every protected request. It does not need a redundant logout receiver or local
revocation database. A stale browser cookie cannot grant continued access.

Preserve existing client IDs, callbacks, authentication methods and secret references
when upgrading. Test each receiver and subject/SID mapping before enabling back-channel
logout. For Nextcloud `user_oidc`, use the configured provider identifier in
`/apps/user_oidc/backchannel-logout/{providerIdentifier}`. Native mobile app passwords
and tokens have a separate revocation policy.

## Doppler expressions

Keep canonical credentials in `prd`. Define the database URL, Auth client JSON and
cross-app names and origins in their consuming scopes using direct references to the
required leaf values. Provision the dedicated database, TLS and routing separately.

## Configurable session lifetimes

Set these nonsecret values in the scoped auth deployment environment (or its Doppler config), then
restart auth. No build or source edit is required. Dashboard and ForwardAuth follow central validity.

| Variable                                     | Default | Meaning                            |
| -------------------------------------------- | ------- | ---------------------------------- |
| `HOMELAB_AUTH_SESSION_MAX_AGE_SECONDS`       | 43200   | Normal session: 12 hours absolute  |
| `HOMELAB_AUTH_SESSION_IDLE_TIMEOUT_SECONDS`  | 3600    | Normal session: one hour inactive  |
| `HOMELAB_AUTH_REMEMBER_MAX_AGE_SECONDS`      | 2592000 | Remember me: 30 days absolute      |
| `HOMELAB_AUTH_REMEMBER_IDLE_TIMEOUT_SECONDS` | 604800  | Remember me: seven days inactive   |
| `HOMELAB_AUTH_STEP_UP_MAX_AGE_SECONDS`       | 300     | Fresh security proof: five minutes |

**Remember me** is off by default at password sign-in. Enable it only on a trusted device.
It never skips enrolled MFA. The same Auth form and lifetimes apply to the website and Windows app.
Absolute expiry does not slide. Passive session polling does not count as activity. Bounds are checked
at startup: idle cannot exceed absolute expiry, remembered limits cannot be shorter than normal ones,
and step-up is between 30 seconds and one hour, no longer than normal idle. Absolute limits are capped
at 30 days. A value outside its bounds stops Auth, and the log names the setting and its allowed
range. Shortening a policy also restricts existing sessions; increasing it does not extend an
already stored absolute expiry or cookie. A new login adopts the new full lifetime.

Approved applications are separate from Remember me. Consent persists per account across logouts,
until revoked in Settings or superseded by recipient/permission changes. All registered clients
require initial approval, including dashboard; client registration alone grants nothing.
