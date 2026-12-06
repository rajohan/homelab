# Dashboard operations

The Rust dashboard and worker are independent processes sharing a dedicated
PostgreSQL database. Auth keeps its own database and remains independent of both.
No Docker socket, root SSH access, arbitrary shell command or client-provided URL is
exposed by this foundation. The optional [operator terminal](terminal.md) is a separate,
opt-in process with its own SSH identities and recent-MFA check.

## Job progress

Job handlers await `claim.progress(pool, message)` before meaningful
steps and readiness waits, using short, code-owned text rather than raw errors, secrets,
commands or provider responses. This is shared by maintenance, telemetry and application
jobs; no Docker-specific progress protocol is required. Handlers remain responsible for
describing their own work, so new job types must add their appropriate messages.

Progress updates are fenced by the current live, uncancelled claim. The latest message
is stored on the run; consecutive duplicates are ignored and event history is capped at
1,000 messages per run. Existing history retention applies. Final status and notifications
are still produced by the worker's atomic settlement, not by a handler claiming success.
An open active run refreshes every second in the foreground and stops polling at a
terminal state. Closing the dialog does not cancel the job. Cancel through Jobs explicitly.
Security confirmation is shared by the entire dashboard, including actions outside Settings.

## Configuration and rollout

Use a dedicated dashboard database/role. Do not point these settings at the Auth database.
Store credentials in the existing scoped Doppler delivery, not in a committed `.env`.

| Setting                                | Purpose                                                         | Default      |
| -------------------------------------- | --------------------------------------------------------------- | ------------ |
| `HOMELAB_DASHBOARD_DATABASE_URL`       | Dashboard PostgreSQL connection with verified TLS in production | Unconfigured |
| `HOMELAB_DASHBOARD_METRICS_URL`        | Prometheus-compatible API base URL, including any tenant prefix | Disabled     |
| `HOMELAB_DASHBOARD_METRICS_TOKEN`      | Optional read-only bearer credential for dashboard and worker   | None         |
| `HOMELAB_DASHBOARD_WORKER_CONCURRENCY` | Concurrent job handlers per worker, 1–16                        | 3            |
| `HOMELAB_DASHBOARD_JOB_RETENTION_DAYS` | Completed jobs and operational audit retention, 1–365 days      | 30           |
| `HOMELAB_DASHBOARD_WORKER_HOST`        | Private health/metrics bind address                             | `127.0.0.1`  |
| `HOMELAB_DASHBOARD_WORKER_PORT`        | Private health/metrics port                                     | 3112         |

1. Provision the dedicated role/database and scoped configuration separately.
2. Stop old dashboard workers before a schema-changing deployment.
3. Run `homelab-db dashboard init` for a new database. For an existing database, the release host runs `homelab-db dashboard adopt` during the write pause. The command recognizes supported revisions, upgrades them in one transaction and verifies the resulting schema. Set `DATABASE_URL` to the selected database.
4. Start dashboard and worker from the **same pinned dashboard image digest**.
   `deploy/compose.worker.yaml` is the optional overlay for the existing deployment.
5. Verify both `/health/ready` endpoints, then check Jobs for worker heartbeat and runs.

Dashboard revision 2 retires Daytona. Before upgrading, finish any outstanding cloud sandbox cleanup and reconcile uncertain GitHub publications. Local code jobs, published PR history and files shared in messages are retained. The attachment worker purges retired cloud work files following deployment.

Neither process applies migrations automatically. Worker startup and web readiness fail
closed on a schema mismatch. No production service is enabled by checking out this code.
The dashboard image contains `homelab-backend` and `homelab-db`. Start its worker with the `worker` command.

## Queue behavior

Only code-registered, validated job types can execute. Queue admission, claims, schedules
and audit transitions are transactional. Short PostgreSQL transaction locks work through
PgBouncer transaction pooling; no session locks or LISTEN connection are required.

- Workers with two or more slots reserve one existing slot for `light` and `network` control jobs. A three-slot worker has two general slots and one reserved slot; a one-slot worker remains general-purpose. Human-started checks use the same reserved capacity as scheduled checks. Long `interactive` updates cannot consume the reservation. Database admission enforces both total capacity and the non-control ceiling, including concurrent claims. Shared host/resource locks, intentional pauses and genuinely `exclusive` work still apply. A reserved slot can itself be busy with another bounded control job; it is not an immediate-execution guarantee.
- Each run owns resource keys and a fenced 30-second lease renewed every five seconds.
- Different resources can execute concurrently; overlapping resource keys cannot.
- Work size is a code-owned resource class, captured on each run. `exclusive` runs
  alone across the queue; at most one `host-heavy` run executes at a time. `light`,
  `network` and `interactive` jobs share normal worker capacity and resource fences.
- Only explicitly retry-safe work retries automatically. Unknown outcomes for unsafe
  effects require operator investigation; the engine does not promise exactly-once effects.
- Database result commits recheck ownership. External integrations honor cancellation and
  document their downstream guarantees. Docker cannot roll back or guarantee exactly-once writes;
  its lifecycle jobs reject stale selections and never automatically replay unsafe effects.
- Cancellation is cooperative. Handlers must honor the supplied signal and timeout.
- Missed schedule intervals coalesce, and active runs prevent overlapping scheduled copies.
- User request IDs deduplicate while the run is retained, not forever after cleanup.
- Completed history is removed in bounded hourly batches. Active work is never pruned.
- An orderly worker shutdown retires its registration after claims settle. Bounded
  maintenance also removes stopped registrations and registrations silent for a day,
  but never while a running claim still references them. A process whose registration
  expired exits rather than silently accepting more work. Job history is independent.

Monitoring incidents, backup protection and software observations are documented in
[Monitoring operations](monitoring-operations.md). They use separate registered jobs,
permissions and source-freshness states.

- Each worker process has a unique registration, not a permanent host identity. Orderly shutdown removes its registration after all claims settle. The Jobs overview hides registrations after five minutes without a heartbeat, unless they still own running work. Hourly maintenance deletes those abandoned registrations with the same running-job guard. Job and audit history remains independent of these temporary registrations.

## Scheduling and worker control

Jobs supports **daily**, **interval** and **five-field cron** schedules. Daily and cron
use the system clock, including daylight-saving changes; there is no per-job time-zone
setting. Run the dashboard and every worker with the same system time zone. The optional
Compose overlay mounts the host's `/etc/localtime` read-only into both processes.
Intervals retain their anchor when missed rather than drifting with scheduler ticks.

Each job has a description, work size, manual **Run now**, schedule editor and its own
paginated history. The main view shows all queue states (including zero counts), actual
queued/running jobs, recent completed runs and worker heartbeat/capacity/version.
Run details show execution policy, attempts and a bounded event history without payloads.

Disabling a schedule requires a reason. It can be indefinite or resume automatically at
a chosen time. Disable intent survives cadence edits, is audited, and is not a job error.
Disabling does not cancel work already queued/running, and manual runs remain available.
Use a job's Cancel action for cooperative cancellation instead.

**Pause worker** is a durable queue-wide pause, not a process kill. It stops automatic
submissions and new claims; current jobs finish normally. Manual requests can queue while
paused. Heartbeats and health checks continue; resuming combines missed occurrences into
at most one run per job. Version checks prevent stale controls from overwriting changes.

New integrations register a `Definition` (`backend/src/ops/registry.rs`) and add their
handler to the dispatcher in `backend/src/ops/runtime/mod.rs`.
They own their validation, resources and execution policy instead of adding special cases
to the queue. The first integration reads fixed metric aggregates; absence/staleness is
shown explicitly and is not reported as healthy infrastructure. No provider credentials
or full metric labels are returned to browsers.

## Automation access

Mira can use this API from an operator-started chat or task with a dedicated machine account. Morning briefs and daily summaries can read the same granted views. Its discovery tool lists granted reads, granted actions and direct dashboard links for steps requiring a human operator. [Mira dashboard operations and setup](mira-operations.md#dashboard-operations-in-chat)

Settings manages named accounts with explicit capabilities. Administration requires a
live human session and recent MFA through Auth; machine tokens cannot administer access.
Dashboard users are governed by the Auth client's group policy. Account and credential
changes use version checks so stale browser state cannot silently overwrite new grants.

Tokens are shown once and stored as SHA-256 digests, never recoverable plaintext. Each
request checks live grants, account state, token revocation and expiry. Rotation stages a
replacement; revoke the predecessor only after updating the client. Up to five live tokens
per account are supported. The UI shows every live token plus recent retired metadata,
bounded to ten credentials per account. Tokens default to 90 days in the UI; no expiry is
an explicit option. Auth cookies and browser origins are rejected on the machine endpoint.

Machine clients use the MCP endpoint at `/mcp` with `Authorization: Bearer <token>` and no
cookies. It serves the same operation catalog as the dashboard's own `/api/mcp`, and it is not
an OIDC token endpoint. Reading jobs requires `jobs:read`. Running an action (`ops_jobs_run`)
requires `jobs:run` and the action's own grant, for example `infrastructure:refresh` for
`infrastructure.metrics`, and takes the action and a fresh `requestId` UUID. Reuse the request
UUID only when retrying the same intended request. Each account is limited to 120
requests/minute.
Never put bearer tokens in URLs or logs.

`packages/contracts/src/automationGrants.json` lists the permissions used by the Rust service
and the grouped Settings picker. The service checks each requested operation.

| Permission               | Authority                                                 |
| ------------------------ | --------------------------------------------------------- |
| `jobs:read`              | Run lists and run details                                 |
| `jobs:run`               | Submit a job, also requiring that job's action permission |
| `jobs:cancel`            | Cancel queued/running work                                |
| `schedules:read`         | Schedule inventory and next-occurrence preview            |
| `schedules:write`        | Edit cadence, disable with a reason, or enable schedules  |
| `worker:read`            | Worker inventory, queue counts and pause state            |
| `worker:control`         | Pause/resume queue execution                              |
| `infrastructure:read`    | Read saved infrastructure summaries                       |
| `infrastructure:refresh` | Execute the infrastructure metrics job with `jobs:run`    |
| `operations:maintain`    | Execute history cleanup with `jobs:run`                   |

Choosing one permission does not silently grant the others. Future integrations must
register and enforce their permissions together. [Application controls](applications.md) add
separate read/log/start/stop/restart permissions; [notifications](notifications.md) add read and
publish permissions. Machine permissions grant no terminal or filesystem authority; the
[operator terminal](terminal.md) is available only to signed-in operators it lists.
Machine tokens cannot manage other accounts.

## Monitoring and development

Scrape the worker's private `/metrics` with VictoriaMetrics/Prometheus. Suggested checks:
`homelab_worker_ready == 0`, stale/missing scrape, sustained failed-job increase, and
dashboard `/health/ready` failure. Logs contain run ID, action and classified outcome,
not payloads or raw upstream errors. Keep the worker endpoint off the public proxy.

`homelab_worker_paused` distinguishes intentional pauses from failures without suppressing
real process/database faults. `homelab_schedule_enabled{action}` reports schedule intent;
`homelab_schedule_overdue{action}` is zero for disabled schedules and while the worker is
paused. Use these intent gauges to gate schedule-freshness alerts; do not alert merely
because the last successful run grows old while a schedule is deliberately disabled.

`bun run dev` starts the real Auth, Dashboard and worker with a temporary database
and synthetic development account on loopback. Application and integration code
is shared with production; unconfigured integrations remain unavailable. It has
no production control credentials. Stop with Ctrl+C to remove the temporary
container and its development data.

Expired job, audit, incident and notification rows are removed in repeated small
transactions by the hourly retention job. Each batch checks cancellation and live
worker ownership; completed batches remain committed if a later batch is interrupted.
The 30-day default is a rolling age policy, not a database size ceiling: event volume
varies, and PostgreSQL normally reuses deleted-row space instead of shrinking files.
