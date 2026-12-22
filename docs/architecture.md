# Architecture

## Operating principles

The operator and Mira can both run the lab. Mira normally handles routine
operations and asks the operator for decisions. Manual controls remain usable
independently of the model. Specialists work within delegated permissions.
A closed task or completed model turn alone gives no assurance that an action
succeeded. Follow the result through verification, recovery or an explicit
blocker. Record work completed elsewhere in the task history.

Compare desired configuration to observed state before planning changes.
Authorize the exact change, check current conditions, apply it once and
verify the outcome. An automation may restart a low-risk service only with
positive evidence that it is idle. Auth, networking, databases and active
agent work require their own [maintenance rules](maintenance.md).

The recovery goal is to reconstruct a host from the repository, existing
secret stores and [backups](monitoring-operations.md#recovery-readiness).
Daily recovery points meet the operator's one-day data loss tolerance.
Downtime depends on the service. Preserve a working DNS resolver on PVE
or Sentinel throughout routine maintenance. Verify resolution independently
of host health. Use the [restore checks](host-recovery.md#verify-a-restored-host)
to establish what is actually recoverable.

## Independent applications

Auth and dashboard have separate listeners, builds, runtime secrets and deployment lifecycles.
Source lives in one repository on Main. Shared browser packages compile into each application's
artifact; there is no shared filesystem dependency in production. Restarting dashboard must not
restart auth. Edge and Main still share the PVE/database failure domain; separation is not HA.

The dashboard is an OIDC client with a backend-for-frontend (BFF), not a second password
authority. Settings calls same-origin BFF endpoints. Auth validates every action against its
central session, using the dashboard's narrowly scoped opaque access token. Sign-in is served
by auth. Both approved UI origins can perform WebAuthn ceremonies under one explicitly chosen
RP ID; arbitrary sibling origins are not accepted.

## Ownership

- `backend/auth/src` owns accounts, MFA, sessions, protected mutations and encrypted email delivery.
- `backend/auth/src/oidc` owns the issuer, consent and grant lifecycle. `forward.rs` enforces resource policies and short-lived handoffs.
- `backend/database` initializes and adopts the Auth and dashboard schemas from `backend/sql`.
- `backend/src/web/identity.rs` owns the confidential dashboard OIDC client and token-free browser boundary.
- `packages/ui/src/components`: reusable presentation, forms, fields, dialogs and status primitives.
- `packages/ui/src/features/identity`: account panels/dialogs, API schemas and verification coordination.
- `packages/contracts` supplies TypeScript types and form schemas to the React apps. Rust and TypeScript both read the JSON catalogs for automation permissions, activity fields and improvement policy.

Axum serves Auth and the dashboard. Their Rust services handle OIDC and API requests.
Valibot validates browser forms. The Rust services validate incoming requests and publish MCP tool schemas. The Rust contract exporter and `xtask/src/contracts.rs` generate the HTTP types,
validators and MCP tool types under `packages/contracts/src/generated`. Keep handwritten
presentation helpers and form schemas outside that directory.

PostgreSQL owns all durable auth state, rate limits and one-use operations. There is no separate
Valkey dependency to reconcile for identity. Account-level row locks serialize security changes;
token consumption and revocation are transactional. Dashboard stores no identity tables and
never imports auth persistence.

### Documentation and recall

[Knowledge](knowledge.md) and Memory share the same owner, PostgreSQL tables
and search index. Distinct permissions control personal recall and shared
technical references. Release files enter the library from the build context.
Manual edits live in the database until the operator requests a reviewed
documentation PR. An import cannot set a release path or grant write access.
Keep the [recovery guide](host-recovery.md) available outside the application.

## UI and behavior

React, Tailwind and TanStack Query/Router provide the shell. Shared controls use native
forms, dialogs and popovers. A shared coordinator resumes only explicitly rejected stale-proof actions.
It binds replay to the current user/session, keeps original form input, and cancels on unmount,
logout, user change or cancellation. It never retries an ambiguous network outcome.

Generic UI never imports identity features or app internals. Apps import presentation from
`@homelab/ui` and account behavior from `@homelab/ui/identity`; these are aliases to the same shared source tree. The shared `PasswordForm` owns confirmation
validation; the generic `FieldsForm` accepts validation without knowing about passwords.

Each React component lives in its own named file; `react/no-multi-comp` enforces this. Related
components sit together in `layout/`, `pages/`, `components/panels/` or `components/dialogs/`.
Hooks and API clients are separate from presentation. Dashboard handlers live
in `backend/src/web`. The dashboard and MCP use the same operations in
`backend/src/ops` and agent services in `backend/src/mira`. Auth keeps its
HTTP and issuer modules in `backend/auth/src/http` and `backend/auth/src/oidc`.

Auth and Dashboard share colors, focus indicators, scrollbar styling and interaction
patterns through [the UI stylesheet](../packages/ui/src/styles/index.css). Keep repeated
presentation in shared components. See [shared configuration](foundation-configuration.md#shared-theme-and-tooling)
for the app-specific build inputs.

Rspack compiles the TypeScript and React entry points with SWC and builds the
stylesheets with Tailwind's Rspack-compatible loader. The dashboard enables SWC's
React Compiler for its client code and imported shared components. The import rules
reserve memoization for the compiler. Overview loads with the navigation. The router
loads the other pages on demand. Markdown inputs supply their own reference tools so
the navigation does not need an editor. Auth renders the
shared React sign-out view at build time and bundles the exact inline style and script
hashes for the Rust issuer.

Infrastructure reads the configured monitoring backend and preserves unavailable/stale states.
Application metadata is collected by the worker into the separate dashboard database. The web
process reads snapshots and admits narrowly defined jobs; only the worker receives optional
Docker mTLS credentials. Auth never receives them. Loki queries use configured exact selectors,
not browser-provided query expressions. See [application operations](applications.md).

Notifications are an independent persistence and presentation module. Producers publish bounded,
immutable events with an idempotency key. Personal acknowledgements are separate receipts;
acknowledging an event cannot hide it for another operator. Job outcomes publish in the settlement
transaction, and application availability publishes only on transitions. See [notifications](notifications.md).

Show approvals, blockers and exceptions from any agent on Overview. Link to
the affected item. Keep task sections in the same order across states with
drag and drop and keyboard alternatives. Keep approvals above the chat
composer. Preserve Grid, Masonry and List in Files. Require an explicit
request to load external images in agent replies. User-authored text can
load them directly.

Keep headings and status separate. Use the same in-page section selector
on wide screens and its single dropdown when space is tight. Keep sort
controls beside their heading when space allows. Give long, incrementally
loaded lists an internal scroll area. Avoid nested page scrollbars.

## Runtime and delivery

The Cargo workspace and root Bun manifest each have a committed lockfile. Auth has its own deployable
image. Main services share one image with Chromium and the bundled browser worker;
browser sessions and code execution still use their existing resource boundaries.
The small network proxy retains its separate image and existing network scopes.

The disposable preview builds the same Auth and dashboard assets as production and
starts the native services with temporary PostgreSQL and synthetic identities.
The dashboard serves its lazy chunks, stylesheet, icons and install manifest under
`/assets`. The Windows WebViews embed their own named JavaScript and CSS resources
compiled from the shared source.

See [releases](releases.md), [dependencies](dependencies.md) and [operations](identity-operations.md).
