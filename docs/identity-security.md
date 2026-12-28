# Identity security model

## Trust boundaries

Auth receives its database credential, data-encryption key, OIDC signing keys,
configured client secrets, proxy credential and Resend sender access. It runs
independently of the dashboard, worker and host administration tools.
The dashboard uses a separate OIDC client and session encryption key. Its other
application credentials stay outside the Auth deployment.

Account creation is operator-only. There is no public signup or unauthenticated bootstrap.
Accounts have stable UUID subjects, lowercase usernames and explicit groups. Existing UUIDs
may be supplied only for a reviewed account-linking migration, never inferred from an email
address.

## Account UI availability

Self-service account management intentionally lives only in dashboard Settings. Auth
`/account` redirects there; there is no second account page to maintain on the auth origin.
That includes the first security method: after the password, the sign-in sends an account
without one to the dashboard, which shows only the security key and authenticator app panels
of Settings until one is registered. The auth service owns authentication, OIDC, ForwardAuth
and account-security APIs, which remain operational without dashboard. During a dashboard
outage, users with a security method can still sign in to other services, but an account
without one cannot register it, and other account changes are unavailable, until dashboard
returns.
Operator recovery remains available through the auth CLI; this does not bypass the MFA
requirement or automatically enroll a factor.

## Passwords and sessions

Passwords are Argon2id hashes (64 MiB, time cost 3). Hash/verification concurrency is bounded
globally and login/proof/recovery requests are rate limited in PostgreSQL. A limit on a client
counts one IPv4 address, or the /64 an IPv6 address is in, as the proxy Traefik trusts saw it.
Unknown-user login still performs password verification. Password hashes are rechecked under
the user lock before committing a login or password change, including concurrent recovery
races.

Central sessions have random 256-bit opaque cookies; only SHA-256 token digests are stored.
Production cookies are Secure, HttpOnly, SameSite=Lax and host-only with the `__Host-` prefix.
By default, absolute lifetime is 12 hours and idle lifetime one hour. An explicit, unchecked-by-default
**Remember me** choice uses 30 days absolute and seven days idle. All five durations, including
step-up, are bounded deployment settings; see the operations guide. Remembered sessions still
require enrolled MFA at login and recent proof for sensitive changes. Absolute expiry never slides.
The same central policy gates cookies, account APIs, protocol tokens and expiry cleanup. Successful password proof and protected
account mutations renew idle activity transactionally; failed actions and passive reads do not.
Sensitive changes require proof within
five minutes. At most 16 password-only sessions and 16 MFA-completed sessions are retained
per account. Password-only logins cannot evict MFA-completed sessions or their OIDC grants;
the completed-session cap is enforced only after a successful second factor. A password alone only allows the restricted enrollment flow below.

Every account needs a security method. A password-only session of an account without one
is restricted to registering it: it can read its own session and account, register the first
authenticator app or security key with a recent password, prove the password again and sign
out. Auth refuses everything else with `MFA_ENROLLMENT_REQUIRED` and issues such a session
an OIDC grant for the dashboard only, never for another client. The dashboard backend accepts
a session only when Auth reports it as signed in, so with that grant every dashboard API, MCP,
the terminal and Mira still answer `401`; only the account routes it forwards to Auth work,
under the rule above. The dashboard shows such a session the security methods of Settings and
nothing else. Registering the first method verifies the session, signs out the account's other
sessions and revokes the grant the dashboard held, so the dashboard signs in again and gets
new credentials for the verified session; the Auth session cookie itself stays the same.
Password reset by email stays available for recovery. Machine tokens are unaffected.

State-changing requests that are authenticated by the session cookie carry
`X-Homelab-CSRF`. The token is a one-way derivation of the session cookie, so it is bound to
that session and cannot be used to sign in. The session response returns it only to the auth
origin, and the HttpOnly cookie stays unreadable to scripts. A request without the matching
token is refused with `CSRF_REQUIRED` before anything changes. This adds to the existing
`Origin` and JSON content-type checks; requests that another site started are also refused
by their `Sec-Fetch-Site` header. The dashboard calls Auth from its backend with a Bearer
token and no cookie, so it needs no cookie-bound CSRF token.

The dashboard's HttpOnly JWE cookie carries its opaque account-scope token to its BFF, not to
browser JavaScript. Every BFF request still checks central state. Removing a session deletes its
grant-bound protocol records immediately; keeping a stale cookie does not preserve access.
Signed ID tokens already issued to third-party apps cannot be recalled cryptographically:
those apps must enforce their own session lifetimes, logout and/or introspection policy.

Password reset revokes every session but **does not remove MFA**. Ordinary password changes
revoke other sessions and pending challenges. Operator recovery is an explicit CLI action;
resetting MFA requires the additional `--reset-mfa` option.

## MFA and WebAuthn

TOTP is six digits/30 seconds with a one-step clock window. Accepted counters cannot be reused,
including concurrent requests. Ten recovery codes are generated, shown once, stored as hashes
and consumed transactionally. First-factor enrollment revokes other sessions. The last
factor cannot be removed; register its replacement first.

The browser uses SimpleWebAuthn to talk to the authenticator. Homelab Auth uses
`webauthn-rs` to verify registration and assertion signatures, the allowed origin, RP ID,
challenge, credential ownership, user presence and required user verification. Each challenge
belongs to one user and session. The database retains counters and the advertised transports.
Both security-key buttons suggest an external key and support USB and NFC.
When a key reports both transports, Auth passes both hints to the browser.
For missing, unknown or one-sided USB/NFC hints, the browser discovers the
connection so a dual-mode key can work on a phone and a computer.

To replace an unusable key, verify with a recovery code or another enrolled
method. Use **Settings → Security keys → Add** and verify the replacement
before removing the old entry. Keep a separate recovery method available.

Choose an RP ID covering **only domains you control**, before enrollment. With separate auth
and dashboard origins, a common parent RP ID permits modal ceremonies from both. The backend
accepts only those two configured origins. Moving to another RP ID requires re-enrollment;
a different port/origin is not an interchangeable callback alias.

Physical YubiKey USB, YubiKey NFC on iPhone, cancellation/PIN retries and native Nextcloud
authorization are mandatory manual gates. Software-signed test authenticators prove backend
verification logic, not hardware/browser UX.

## OIDC

The Rust issuer owns authorization code, S256 PKCE, claims, discovery,
JWKS, userinfo, refresh rotation, token introspection/revocation and confirmed RP logout.
Confidential clients and exact redirect/logout URIs are statically configured; no dynamic
registration, implicit flow, wildcard callback or arbitrary OAuth origin is accepted.
Client-secret-basic and client-secret-post are supported. Browser CORS to token endpoints is
disabled; use a confidential server-side client.

Only dashboard can request `account` scope. Every client requires MFA. A newly created account
without a factor registers one in dashboard Settings with a restricted session; it cannot use
anything else in the dashboard, a protected resource or another OIDC client before that. Every client, including dashboard, requires explicit
**Approve** or **Deny** when the provider requests consent. Registration never grants automatic
approval. The shared-design auth page shows the server-validated app name, callback origin and
requested scopes; the browser cannot choose additional scopes or a different client. Denial returns
`access_denied` without signing out the central account. Dashboard presents a deliberate retry page,
not JSON or an automatic sign-in loop. A decision is bound to the displayed interaction and account;
a conflicting replay is rejected rather than silently continuing the opposite decision. The transaction locks the OIDC interaction row with `FOR UPDATE` before recording
a decision. Auth holds one of its seven pool connections for the shared data-key
lock while it serves requests. The other connections serve account and protocol
requests and background work.

User-owned approval receipts persist across central-session logout and expiry. They contain the
approved scopes and a fingerprint of recipient metadata, never tokens. Additional permissions,
changed recipient names/destinations, explicit `prompt=consent`, or revocation require approval again.
Settings lists approved apps with a step-up-protected revocation action that removes the receipt,
revokes its session-bound grants and queues supported back-channel logout. Other accounts' receipts
are unaffected. Protocol grants and tokens remain bound to an actual live central session: remembering
consent is not remembering authentication, and never bypasses group or MFA checks. Existing pre-consent
grants without a client binding are rejected and require a fresh app sign-in. No dynamic client
registration is enabled.

Leaving a sign-in page open does not extend its OIDC interaction lifetime. After
successful authentication, an expired interaction can restart once automatically
at the registered client's single-origin entry point. This creates fresh protocol
state rather than replaying an expired code, nonce or consent decision. Unknown,
removed, disallowed or multi-origin clients fall back to account settings. The
expired request's deep link is not recovered. The same-origin, cookie-authenticated
restart endpoint accepts only a public client identifier, never a return URL;
normal client, group, MFA and consent checks still apply to the new request.
A per-tab retry guard prevents redirect loops, and explicit consent failures
require an explicit restart instead of silently replaying Approve or Deny.

When a client asks for a new sign-in (`prompt=login`, `select_account` or an exceeded
`max_age`), the browser's current session stays valid while the sign-in page asks for the
password and verification again. Leaving that page does not sign the browser out. Once the
new session is verified, the session this browser held before is revoked with its grants;
sessions on other devices stay.

RP logout always uses Auth's CSRF-validated POST before ending the central session.
A validated ID-token hint matching both the current central account and the current
client's protocol SID automatically submits that form, avoiding a second confirmation
after an app's Log out action. A missing hint or a valid hint without a matching session requires confirmation.
An invalid signature is rejected. Session-bound back-channel logout uses signed logout
tokens, with an encrypted transactional retry queue for Settings revocation,
recovery, expiry and RP logout. Each new grant receives a fresh SID; delayed delivery cannot
target a subsequent login. Receivers must support the protocol and duplicate delivery.
Client failure does not undo central revocation. See the operations guide for retry bounds
and per-client qualification; no unsupported consumer is assumed to have logged out.

## ForwardAuth and public endpoints

Requests are accepted only from a proxy presenting the dedicated constant-time-checked
credential. Forwarded host/protocol/path are validated against explicit route policies.
Authentication failure, database failure, unknown hosts and missing configuration fail closed.

Resource sessions use per-host encrypted cookies, not a parent-domain cookie shared by every
application. Resource activity renews idle time only with consistent same-origin Origin or
Sec-Fetch-Site evidence forwarded by the trusted proxy; sibling or headerless requests can
remain authorized but do not extend idle lifetime. A short-lived handoff ticket binds the central session, destination, browser nonce
and one-time redemption. Spoofed identity headers, unrelated hosts and replayed tickets fail.

Edge's route files are host files under `backend/host/files/edge/etc/homelab-edge/dynamic`.
Every router for a public name carries the `edge-sources` allow list: Cloudflare, which fronts those names, and
the private networks. A direct connection to Edge's address from anywhere else gets 403. The one exception is
`proxy.rajohan.no`, which is not behind Cloudflare: its `/v0/proxy/` stream links are open to any source and every
other path there needs a private client. A new public router needs `edge-sources` too.
Traefik writes an access log for the public application routers only, to `/var/log/traefik-edge/access.log`.
It records time, source address, host, method, status, size, duration and router, and never the path, query or
headers, because application paths carry tokens. The file is separate from the journal so that a flood cannot
hide Traefik's own warnings; logrotate bounds it and Alloy ships it as `traefik-access`. Stream links are limited
to 20 requests a second per source address, and the refused requests are not logged.

### Cloudflare range review

On workers with a release repository, **Jobs → Schedules → Check Cloudflare IP ranges**
compares the release's two Edge files daily with the [IPv4 list](https://www.cloudflare.com/ips-v4/),
[IPv6 list](https://www.cloudflare.com/ips-v6/) and [public API](https://api.cloudflare.com/client/v4/ips).
A failed or conflicting response fails the check. A confirmed change produces one notification
until the difference changes or clears. The check uses the files shipped with the worker.
Use the host configuration check separately to find local edits on Edge.

To request a single [draft PR from Mira](mira-improvements.md), create an automation with
the **Cloudflare ranges changed** event, review its **Code permissions** and enable it.
Keep automatic work enabled. Run the check in Jobs to pick up an outstanding change.
The fixed proposal check accepts only the required public CIDR lines in
`traefik.yml` and `edge-sources.yml` against their exact original files. Local clients stay
off the trusted proxy list. A stale observation or changed base file stops submission.
Inspect the result in Automations and Jobs if an attempt is blocked. Merge, release
and activation on Edge require separate review.

Public exceptions are exact paths, segment prefixes, or ordered path rules anchored with Rust's `regex` crate.
Unknown origins are denied; registered origins default to MFA with allowed groups.
Ambiguous encoded separators, malformed encoding and control characters are denied. Inventory media manifests, catalog/meta/stream/subtitle APIs, StremThru stream links,
CometNet, Hydra, authenticated NZB endpoints, short links and Nextcloud WebDAV/mobile
**before changing the route policy**. Do not blanket-protect endpoints whose non-browser clients cannot log in.

## Email and sensitive state

Resend receives email only through its fixed HTTPS API with a timeout and idempotency key.
A transactional outbox encrypts messages at rest, bounds retries and expires undelivered
proofs. Public reset admission is limited atomically to four jobs per minute across all
requesters, alongside per-IP/per-name limits, without checking whether an account exists.
All three limits and enqueueing commit in one admission transaction, so a rejected local
attempt cannot consume global capacity. This
keeps anonymous reset work below the maintenance worker's capacity and reserves throughput
for authenticated verification mail. Over-capacity requests receive the same rate-limit
response for known and unknown accounts. Verification/reset tokens expire after 30 minutes and are consumed once. Link tokens
are in URL fragments and immediately removed from browser history; they are not query strings
in proxy logs. Changing email requires proof and verification of the new address before the
current address changes; a previous verified address receives a notification.

TOTP secrets, WebAuthn stored payloads, protocol records and outbox messages use AES-256-GCM
with purpose-bound authenticated data. Metadata needed for indexing remains plaintext.
Never replace the encryption key casually: existing encrypted records would become unreadable.
The offline `rotate-data-key` command verifies and re-encrypts all persistent encrypted columns
atomically. Stop every auth process, follow the documented check/apply/secret-update sequence
and retain backup-era keys. Cookie keys and OIDC signing keys have distinct lifecycles.

Logs contain bounded event names, not credentials, raw requests, tokens or email bodies.
**Settings → Security activity** retains 90 days of sanitized events.
Auth filters the full history before pagination. Categories can overlap.
For example, a password reset can appear in both **Passwords** and
**Account recovery**. Use **All events** for the complete timeline.

Development delivery prints synthetic mail to the local terminal.
Never enter production identities into the disposable preview.

## Browser and proxy hardening

Built HTML/assets include CSP (self-hosted scripts, no frames/objects/base injection), nosniff
and no-referrer headers. JSON APIs use no-store. Auth and the dashboard let browsers keep
their content-hashed `/assets` files for a year and gzip-compress them. The dashboard also
compresses its MCP JSON responses, and its tool results there carry only `structuredContent`,
without the text copy other MCP clients get. Auth compresses no API response, because one can carry a secret.
Production must be behind verified HTTPS,
with rate limits/body bounds and no direct app exposure. Proxy logs must omit cookies,
Authorization, proxy credentials and sensitive callback query strings. TLS inside the trusted
deployment network and firewall boundaries must be reviewed separately.

Maintained libraries reduce protocol/crypto risk, but this custom integration is not an
independently audited or OpenID-certified product. The Rust service has been exercised with independent OIDC clients in an isolated environment.
