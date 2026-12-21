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

During an update install or host configuration request, the worker tries to
publish elapsed time every 30 seconds while the same request remains in flight.
Elapsed time measures the wait for a reply. Only the reply and the subsequent
checks establish the result. These optional updates share the job row with
lease renewal. A two-second PostgreSQL statement timeout inside the update
transaction bounds each write. A missed status update does not cause another
host request or change the operation deadline.

Progress updates are fenced by the current live, uncancelled claim. The latest message
is stored on the run; consecutive duplicates are ignored and each run records up to
1,000 progress messages in its event history. Existing history retention applies. Final status and notifications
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
| `HOMELAB_DASHBOARD_JOB_RETENTION_DAYS` | Job, audit and domain event retention, 1–365 days               | 30           |
| `HOMELAB_DASHBOARD_WORKER_HOST`        | Private health/metrics bind address                             | `127.0.0.1`  |
| `HOMELAB_DASHBOARD_WORKER_PORT`        | Private health/metrics port                                     | 3112         |

1. Provision the dedicated role/database and scoped configuration separately.
2. Stop old dashboard workers before a schema-changing deployment.
3. Run `homelab-db dashboard init` for a new database. For an existing database, the release host runs `homelab-db dashboard adopt` during the write pause. The command recognizes supported revisions, upgrades them in one transaction and verifies the resulting schema. Set `DATABASE_URL` to the selected database.
4. Start dashboard and worker from the **same pinned dashboard image digest**.
   `deploy/compose.worker.yaml` is the optional overlay for the existing deployment.
5. Verify both `/health/ready` endpoints, then check Jobs for worker heartbeat and runs.

**Before installation or upgrade**, inspect each database with the tool
from its current release and back up both databases. The 2.0 tool supports
identity revision 1 and dashboard revisions 27, 43 and 44. Homelab 1.18.0 and
1.18.1 use revision 27. Alpha.2 uses revision 43. A fresh dashboard starts at 44.
The [account change](../backend/sql/migrations/dashboard/0044-chatgpt-account.sql)
keeps existing requests as sign-ins. Finish or cancel any device sign-in before
the write pause. Upgrading from 43 runs only this step.

[Maintenance windows](monitoring-operations.md#maintenance-windows)
use the existing calendar. The new fields link windows to job lifetimes
and pin a timed run to its selected automation version. Saved views use one bounded record per operator and list.

Check the old Moltbook and website publication queues before pausing writes.
Cancel or finish queued website publications. Active website or social publishing
and social verification block the upgrade. Review any uncertain outcomes with
the provider. Save any local drafts or delivery details you still need.

Drain browser sessions and pause writes. For the dashboard, the
[upgrade from 1.18](../backend/sql/migrations/dashboard/0043-from-1.18.sql)
runs once in a transaction. It retires the conversation model cache, task run
review table, `reviewed_run_id` and `followup_resolution`. It replaces four
exact system notices about the former review process. Conversation and run
settings, usage, progress, operator messages and agent replies remain.
Existing messages have no new work context. Existing progress notes become
editable only with matching operator and audit evidence. The upgrade also
adds shared browser commands, plan guidance, specialist flows, Git links
and public activity events.

The upgrade drops both retired queues, the social cooldown, their controls,
event subscriptions and read grants. It keeps reports, tool history, source
files, mail and GitHub records. External accounts and sites are unchanged.
If removing these grants leaves an automation account without access, the
upgrade disables it and revokes its credentials. Accounts with other grants
keep them and retain their credentials.

Run `inspect` as the respective application roles. Require dashboard 44
and identity 1 before starting services. Revisions 28–42 were development
snapshots. Two preview builds used 38 with different job indexes. Recreate
disposable previews from the current baseline. Keep a backup of any data
you need and never relabel a schema by hand.
Recovering the retired fields or rolling back to 1.18 requires the matching
pre-upgrade backup.
For earlier revisions or unversioned installations, use the [1.18.0 procedures](https://github.com/rajohan/homelab/blob/v1.18.0/docs/operations.md)
and matching binaries on a restored copy first. Finish any pending legacy sandbox
cleanup and reconcile uncertain publications before retiring that runtime.
Never initialize over an existing database. See [release deployment](release-deployment.md)
for the write pause, rollback and verification requirements.

The dashboard baseline requires pgvector before tables are created. Install
`postgresql-19-pgvector` on the database host. In a new dashboard database,
run the following as `postgres`, substituting the actual dashboard role.

```sql
CREATE SCHEMA vectors;
CREATE EXTENSION vector WITH SCHEMA vectors;
GRANT USAGE ON SCHEMA vectors TO <dashboard role>;
```

For disposable development and CI databases the bootstrap superuser creates the
extension during initialization. Both the supplied Compose image and any local
PostgreSQL selected with `--postgres-bin` must include pgvector.

The dashboard and the worker never change the schema themselves. The release's migration
command does, with `homelab-db dashboard adopt`. Dashboard and worker startup
check the recorded component and revision. Production Auth does the same for
its own database. A matching revision alone cannot detect a changed table or
index. Use `homelab-db <component> inspect` to verify the schema fingerprint.
No production service is enabled by checking out this code.
The dashboard image contains `homelab-backend` and `homelab-db`. Start its worker with the `worker` command.

## Schema migrations

Each database has a [baseline](../backend/sql/baseline/) for new
installations. For upgrades, `homelab-db` follows the ordered revisions in
[signatures.json](../backend/sql/baseline/signatures.json). Each supported
revision after the oldest has one SQL transition from its predecessor.
`init` creates the baseline and applies only later transitions. `adopt`
verifies an existing installation and applies the transitions it lacks.
`inspect` is read-only.

Each transition has a digest of the objects it adds, changes or removes.
The tool checks that digest even for a converted 1.x database with a distinct
recorded schema. Any recorded fingerprint must agree with the current schema.
A known fingerprint for a different revision is never accepted as a converted
schema. Unknown revisions and failed checks abort the transaction. If another
writer changes the revision or recorded fingerprint during an upgrade,
the tool rolls its own work back. Keep writes paused while investigating.

To change a schema during development, write the next SQL file under
`backend/sql/migrations/<component>/`, for example `0038-add-index.sql`.
Register the target in `MIGRATIONS` in
[the database tool](../backend/database/src/main.rs). Use transactional SQL.
Update the component's `revision` and add the target number under both
`fingerprints` and `steps`. Use empty strings for the two new digests
during local measurement. Keep the current `baseline` while developing.
Run `init` on a disposable empty database. The tool rolls back and reports
the computed fingerprint and step. Review the schema changes, record both
digests and run the check again.

Before publishing a new baseline, compare a clean install with an upgrade
from every supported release. Verify the data, roles, grants, recovery path
and refusal of drift. Fold development steps into the new baseline and
retain a verified transition from the previous release. Measure its combined
change digest on a disposable copy of the previous schema.

CI checks fresh initialization and inspection for both databases. An
upgrade that ends at the baseline requires a separate restore rehearsal.
The services read the required revision from the same manifest. A baseline
or upgrade change alters the release schema identity and requires manual
deployment review even when the revision stays the same.

### Restore rehearsal before 2.0

Restore Auth and Dashboard separately into empty, isolated databases with the
target PostgreSQL and extension versions. Keep jobs, agent execution and external
connections disabled. Provision the original owner and grantee roles and database
access first. Restore a trusted logical archive as a recovery administrator with
`pg_restore --single-transaction --exit-on-error --dbname=<empty-database> <archive>`.
Keep ownership and object grants. Older release archives omitted grants. Compare
against the original permissions and reapply missing grants, including Dashboard
usage on the `vectors` schema. Verify database access separately.

As the application role, run `homelab-db <component> inspect` on the restored
revision, then `adopt` on the disposable copy and inspect again. The dashboard
check exercises vector distance with the connected role. An administrator can
mask missing permissions. Compare known rows, linked progress,
counters and the next generated task number. Pair the logical dump with the
Main filesystem snapshot. Record the timestamps of both. For ready,
undeleted, unpurged attachments compare IDs, byte counts and SHA-256 against
regular files directly under `/var/lib/homelab-mira/files`. Exclude
`.thumbnails`. It reuses the same IDs and can contain empty markers after
a failed preview. Investigate missing, changed and extra files before
reconnecting clients. Keep the original backup until the operator accepts
the result.

Before starting 2.0 on a restored copy, check for surviving update tasks
from before [#261](https://github.com/rajohan/homelab/pull/261). Their
version-8 task IDs once doubled as package selection keys.

```sql
SELECT count(*) FROM mira_tasks
WHERE deleted_at IS NULL AND preparation_key IS NULL
  AND substr(id::text, 15, 1) = '8';
```

Expect zero. If the count is positive, keep the workers stopped. Reconcile
those preparations with the prior version before switching, then check
again. Retain deleted records and linked history. A preparation with a key
but no recorded package list cannot authorize a new skill plan. Review
the current versions in Source dependencies.

PostgreSQL 19 can flatten the comparisons generated by `BETWEEN` during a dump
and restore. The fingerprint treats only the two known spellings of
`mira_conversations_depth` as equal. A different bound or an unvalidated
constraint still fails. Investigate any mismatch before starting workers.
Never update the recorded fingerprint to make a restore pass.

#### Restoring a dashboard archive for 1.18.1

The [December restore exercise](2.0.md#selective-pbs-recovery-14-december)
and the [rollback rehearsal](2.0.md#release-and-rollback-rehearsal-14-december)
found that 1.18.1 can reject the restored schema at both 25 and 27.
For a direct upgrade from 27 to 2.0, use the normal 2.0 procedure.
The following applies only when 1.18.1 must read a separate, disposable
PostgreSQL 19 restore. Never run it on a live database.

1. Inspect the copy with the 1.18.1 tool. If it accepts the schema, skip
   the repair. Upgrade 25 to 27 with 1.18.1 if needed.
2. If inspection reports a schema mismatch, keep the original dump.
   In a transaction as the application role, set the local search path
   to public. Lock `public.mira_conversations` and
   `homelab_meta.schema_revision` in access exclusive mode.
   Run the [2.0 fingerprint query](../backend/sql/schema-fingerprint.sql)
   and compare its digest to the dashboard row in
   `homelab_meta.schema_revision`. Stop unless the version is 25 or 27,
   the digest matches exactly and the validated constraint on
   `public.mira_conversations` has the exact flattened definition
   recognized by that query.
3. Only for this match, restore the original expression from the
   [dashboard baseline](../backend/sql/baseline/dashboard.sql) in that
   transaction. Replace `mira_conversations_depth` with the same name
   and `CHECK (depth BETWEEN 0 AND 3 AND (depth = 0) = (parent_run_id IS NULL))`.
   PostgreSQL must validate the replacement. Roll back on any error.
4. Commit the repair on the copy. Require a successful 1.18.1
   `dashboard inspect`. At 25 run the 1.18.1 `dashboard adopt` and inspect
   again at 27. Compare data and grants as above. For rollback to 1.18.1
   stay at 27. Only a forward upgrade uses the 2.0 tool to reach 44.
   Discard the copy and investigate any unexpected result.

### Extension versions

The `vector` extension is installed from the pgvector package on the database host.
A package update replaces the library, and PostgreSQL restarts with it, but the
extension's SQL objects in each database stay at the earlier version until
`ALTER EXTENSION vector UPDATE` runs there. Only the extension's owner, `postgres`,
can run it, so the migrations do not. `homelab-database-extensions.service` on the
database host runs `homelab-host database-extensions` each time PostgreSQL starts:
it updates the extension in every database that has it and leaves a current one
alone.

## Integration checks

In **Settings → Connections → Integration checks**, select one connection
or **Check all**. Verify your session when prompted. The checks are available
only to the signed-in operator. Results describe the last check, become stale
after five minutes and leave the panel when you close it.

| Connection          | Evidence                                                                                                                           |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Mira access         | A current executor binding, a valid API credential and the live grants to read hosts, jobs, incidents, backups and updates.        |
| Models              | The latest provider inspections from the executor. No model call or quota test.                                                    |
| GitHub              | The executor verifies Mira, its repository role, the main reference and a pull request list read. Only the executor has the token. |
| Code host           | A recent heartbeat matching the approved configuration on Main. No guest starts.                                                   |
| AgentMail           | An inbox listing and a Trash listing, limited to one envelope each. Sending and label changes are checked for configuration only.  |
| Metrics and logs    | A recent host sample and a bounded read of at most one host log record.                                                            |
| Incidents and rules | The same Alertmanager and rule readers as the scheduled collectors. An empty incident list is valid.                               |
| PBS                 | The audit reader visits each configured datastore and namespace. No backup, verification or protection action runs.                |

**Limited** means some expected evidence was missing. Check the explanation
before changing any permissions. An intentionally narrow API account can have
this status. A successful read leaves write access and disaster recovery untested.
Paused integrations stay paused. The dashboard accepts only fixed check names
and sends no provider response bodies, token data or log messages to the browser.
GitHub uses the short-lived read queue. A repository check has no PR target,
stores only its success flag and expires under the existing cleanup policy.

## Saved views

Use the bookmark on a list or in its search field to save its search,
filters and sort order. Each account can keep up to 16 per list. A view applies to the
current source or automation. Reports keep the selected calendar dates.
Log and change history ranges move with the clock. Saving a view stores its criteria, including
literal search text, in the dashboard database and its backups. Keep secrets
out of search terms and names.

Select a saved view again or choose **Clear view** to restore the search,
filters and order you had before applying it. Switching between saved views
keeps that starting point while the list is open.

Opening a view reads the current records with the current permissions. A
missing filter prevents the whole view from applying. Select the new filters,
edit the saved view and choose **Use current filters and order**. Renaming
alone preserves the old filters. If another device changes the list during
an edit, reopen the picker and check the latest settings before retrying.
Deleting the last view removes the account's record for that list.

## Index measurements

Dashboard revision 3 adds two indexes for the hourly retention pass:
`operation_audit_created` on `operation_audit (created_at)` and `job_runs_finished` on
`job_runs (finished_at)` for finished states. The other candidates were measured and left
out.

Production, PostgreSQL 19, release 1.1.2, 30 days of retention, measured read-only on
2026-12-06 without the indexes:

| Query                                 | Time     | Buffers | Plan                                            | Table                                              |
| ------------------------------------- | -------- | ------- | ----------------------------------------------- | -------------------------------------------------- |
| `operation_audit` retention           | 638 ms   | 285,421 | Parallel sequential scan                        | 13.4 million rows, 2,230 MB heap, 2,377 MB indexes |
| `job_runs` retention                  | 632 ms   | 235,432 | Sequential scan                                 | 3.3 million rows, 1,839 MB heap, 2,712 MB indexes  |
| `mira_audit` rows for one event       | 0.88 ms  | 178     | Sequential scan                                 | 8,049 rows, 1.4 MB heap                            |
| `mira_runs` active automation or task | 0.011 ms | 1       | Index scan, `mira_runs_one_active_conversation` | 2,065 rows                                         |
| `mira_runs` run behind a reply        | 0.61 ms  | 4       | Index scan, `mira_runs_conversation_history`    | 2,065 rows                                         |

Each retention pass read both tables in full, about 4 GiB of pages every hour, to find a
few thousand expired rows. The pass took 3.9 s at the median and 5.8 s at most over 24
hours, against a 30 s timeout.

The two indexes were then tried on synthetic rows of the production size (13.4 million
`operation_audit` and 3.3 million `job_runs` rows over 30 days, in random physical order,
with the existing indexes) in a disposable PostgreSQL 19 database limited to four cores
and 6 GB:

| Measurement                                   | Without                 | With                   |
| --------------------------------------------- | ----------------------- | ---------------------- |
| `operation_audit` retention select            | 358 ms, 272,909 buffers | 10.8 ms, 1,529 buffers |
| `job_runs` retention select                   | 169 ms, 253,900 buffers | 3.4 ms, 380 buffers    |
| `operation_audit` retention delete, one batch | 1,236 ms                | 130 ms                 |
| `job_runs` retention delete, one batch        | 562 ms                  | 14.6 ms                |
| Insert 200,000 `operation_audit` rows         | 24.2 s                  | 25.6 s                 |
| Insert 50,000 `job_runs` rows                 | 13.7 s                  | 10.3 s                 |
| Finish those 50,000 runs                      | 11.4 s                  | 12.4 s                 |

Building the indexes took 5.0 s and 1.2 s. They occupy 288 MB and 71 MB. The build blocks
writes to its table for that time, inside the release's write pause. The write timings
differ by less than they vary between runs. The trial did not use a copy of the production
data, so the real build time and sizes can differ.

Not added:

- `mira_audit (owner, target, action)`. The scan takes under a millisecond at 8,049 rows.
  Measure again if the table grows past a few hundred thousand rows.
- `mira_runs (owner, automation_id)` and `mira_runs (assistant_message_id)`. Existing
  indexes already serve both queries.

To measure again, run these statements. They only read. Replace the placeholders with
existing values and use the configured retention days in place of 30.

```sql
SET default_transaction_read_only = on;
SET statement_timeout = '5s';

SELECT c.relname, c.reltuples::bigint AS rows, pg_size_pretty(pg_relation_size(c.oid)) AS heap,
       pg_size_pretty(pg_indexes_size(c.oid)) AS indexes
FROM pg_class c
WHERE c.relnamespace = 'public'::regnamespace
  AND c.relname IN ('mira_audit', 'operation_audit', 'job_runs', 'mira_runs');

EXPLAIN (ANALYZE, BUFFERS)
SELECT a.id FROM mira_audit a
WHERE a.owner = '<owner>' AND a.action = 'event.received' AND a.target = '<event id>';

EXPLAIN (ANALYZE, BUFFERS)
SELECT id FROM operation_audit WHERE created_at < now() - make_interval(days => 30) LIMIT 5000;

EXPLAIN (ANALYZE, BUFFERS)
SELECT id FROM job_runs
WHERE state IN ('succeeded', 'failed', 'timed_out', 'cancelled')
  AND finished_at < now() - make_interval(days => 30) LIMIT 1000;

EXPLAIN (ANALYZE, BUFFERS)
SELECT EXISTS (SELECT 1 FROM mira_runs
  WHERE owner = '<owner>' AND (automation_id = '<automation id>' OR task_id = '<task id>')
    AND state IN ('queued', 'running'));

EXPLAIN (ANALYZE, BUFFERS)
SELECT r.id FROM mira_runs r
WHERE r.assistant_message_id = '<message id>' AND r.conversation_id = '<conversation id>'
  AND r.owner = '<owner>';
```

Add a further index as a migration as described above and record the production
measurement in the pull request.

### Job counts and recent activity

Every open dashboard page asks for the signed-in operator's recent job activity every five
seconds, and every second while one of their runs is active. Overview and Jobs ask for the
worker overview, with its counts by state, every five seconds. Production, PostgreSQL 19,
3.3 million runs, measured read-only on 2026-12-10:

| Query                     | Before                                            | After                                                        |
| ------------------------- | ------------------------------------------------- | ------------------------------------------------------------ |
| Recent activity of a user | 220 ms, parallel sequential scan of `job_runs`    | 1.2 ms, 341 buffers, `job_runs_queue` OR `job_runs_finished` |
| Counts by state           | 220 ms, 381,481 buffers, parallel index-only scan | One row per state in `job_run_counts`                        |

The activity filter `state IN ('queued', 'running') OR finished_at >= …` could use no
index. It now names the finished states in its second branch, which lets the partial
`job_runs_finished` index serve it. Revision 17 adds `job_run_counts`.

### Retained job history

The baseline includes two additional B-tree indexes for jobs. Job history checks the distinct combinations
of label, action and requester in `job_runs_search` before reading matching runs.
A search with no matching combination skips the history scan. Common terms can still
use the selected sort index. `job_runs_warnings` covers successful runs with a
warning. A repeatable-read snapshot first probes up to 513 run IDs by indexed
identity. Up to 512 matches use the primary key even for a short final page.
Larger matches use the complete set of matching identities and the normal
cursor. The probe limit never truncates a result. The search term is evaluated
against each distinct identity, never separately against every retained run.

The dashboard and automation API share two concurrent filtered reads per
backend process. Admission also checks recent elapsed read time. Each second
of filtered work charges four seconds against a 12-second horizon, including
failed reads, capped at three seconds of work per request. Already admitted
queries can exceed that horizon. Excess requests return 429. Each statement
has a 1.5 second timeout. A timeout returns an error so a partial page cannot
look like the end of history. Unfiltered queue reads stay independent.

A local PostgreSQL 19 comparison on 2026-12-16 used 3.3 million synthetic rows,
573 distinct combinations and 33 successful runs with warnings. A newest-first
request for 101 IDs with no matching text took 1,906 ms before and 6.4 ms after
the existence check. The warning predicate took 270 ms before and 0.11 ms after.
The two indexes used 23 MB and 16 kB respectively. These are individual query
plan measurements on an 806 MB test relation. Cost varies with the number of
distinct jobs and requesters, the filter, the sort and the state of the cache.

On 2026-12-17, a separate PostgreSQL 19 fixture with 3.3 million rows and 574
distinct identities had one matching older job. The prior chronological scan
discarded 3,299,999 rows in 1,454 ms. The bounded probe and page took 14.78 ms
and 0.18 ms. The absent and common terms took 4.99 ms and 14.65 ms combined
per search. These are individual query plans on synthetic data, without an
end-to-end latency guarantee.

## PgBouncer

The dashboard database may be reached through PgBouncer in **session pooling**
(`pool_mode = session`). Transaction pooling is not supported: the Mira executor, the
browser host and the code host each hold a session advisory lock for as long as they run,
so that a second instance cannot start, and Auth key rotation takes one on the Auth
database. The lock would belong to whichever server connection happened to run the
statement.

In session pooling every connection a process keeps open holds one server connection, and
steady use keeps a pool at the most it has reached. Each process can hold:

| Process           | Pool | Session locks | Most connections |
| ----------------- | ---- | ------------- | ---------------- |
| dashboard         | 10   |               | 10               |
| worker, each      | 10   |               | 10               |
| mira              | 10   | 1             | 11               |
| mira-browser-host | 8    | 2             | 10               |

The browser host also runs Main code execution when that is configured, on the same pool;
its second lock is the code host's. Without Main code it holds 9. Only the worker may run as
several processes: a second Mira, or a second host for the same host identity, is refused by
the lock. The `code-host` command on its own, which no Compose file starts, would hold 11.

`homelab-db` during an update and an operator's own session come on top; allow four for
them. Three limits must agree:

- PgBouncer's `pool_size` for the database: at least 35 + 10 × workers, so 45 with one
  worker and 55 with two. With too few, clients wait for `query_wait_timeout` and the
  services report that a database operation failed.
- The `CONNECTION LIMIT` of the PostgreSQL role the services use: at least `pool_size`, plus
  every connection that role opens without PgBouncer, such as migrations and backups.
- PostgreSQL's `max_connections`: room for that limit beside every other role and database.

Every session sets `lock_timeout` to 60 seconds itself after connecting. From 1.2.1 nothing
is sent in the startup options, so `ignore_startup_parameters` needs no entry for the
dashboard beyond what the driver always sends (`extra_float_digits`).

## Queue behavior

Only code-registered, validated job types can execute. Queue admission, claims, schedules
and audit transitions are transactional, and no LISTEN connection is required.

- Workers with two or more slots reserve one slot for `light` and `network` jobs with a timeout of at most 60 seconds. A three-slot worker has two general slots and one reserved slot; a one-slot worker remains general-purpose. Human-started checks use the same reserved capacity as scheduled checks. Long `interactive` updates cannot consume the reservation. Database admission enforces both total capacity and the non-control ceiling, including concurrent claims. Shared host/resource locks, intentional pauses and genuinely `exclusive` work still apply. A reserved slot can itself be busy with another bounded control job; it is not an immediate-execution guarantee.
- Each run owns resource keys and a fenced 30-second lease renewed every five seconds.
  Starting, renewing, writing progress and settling a job check the database
  clock after locking its row. If the lease expires during a lock wait, the
  next claim pass handles recovery. An earlier transaction start cannot extend
  the lease or authorize a late result.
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
- The Jobs overview's counts by state come from `job_run_counts`, which statement
  triggers on `job_runs` keep. Every change of a run's state, the hourly removal of
  completed runs included, holds the queue lock, and the triggers take it too before they
  change a count, so the counts change one transaction at a time and never drift.
- Each worker process registers separately. [Jobs](../backend/src/ops/worker.rs)
  lists up to 20 workers by most recent heartbeat. A worker that is draining or
  has missed 30 seconds of heartbeats appears offline. After five minutes it
  drops out of the list unless it still owns running work.
- Orderly shutdown removes the registration after claims settle. The hourly
  [cleanup](../backend/src/ops/runtime/retention.rs) checks up to 1,000 draining
  or abandoned registrations using the five-minute cutoff for lost heartbeats.
  It keeps any worker with a running job. Removal includes the worker's saved
  catalog and preserves job and audit history.

Monitoring incidents, backup protection and software observations are documented in
[Monitoring operations](monitoring-operations.md). They use separate registered jobs,
permissions and source-freshness states.

## Scheduling and worker control

Jobs supports **daily**, **interval** and **five-field cron** schedules. Daily and cron
use the system clock, including daylight-saving changes; there is no per-job time-zone
setting. Run the dashboard and every worker with the same system time zone. The optional
Compose overlay mounts the host's `/etc/localtime` read-only into both processes.
Intervals retain their anchor when missed rather than drifting with scheduler ticks.

Each job has a description, work size, manual **Run now**, schedule editor and its own
paginated history. Activity shows active work and recent problems. Open **Details**
in **Workers** for state totals, process start times, heartbeats, capacity and version.
Run details show execution policy, attempts and a bounded event history without payloads.

The worker exports each attempt in `homelab_worker_jobs_total`. The
`HomelabWorkerJobFailed` warning uses `homelab_worker_recent_job_failure`
from the shared queue. It checks the last 15 minutes for runs that ended
as failed or timed out. A successful retry of the same run avoids the
warning. A separate successful run does not erase a failure. The rule
still waits five minutes. Verify the new gauge on the worker before
activating the updated monitoring rule.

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

Open **Settings → Connections → API access** to manage machine accounts.
Search by permission name, group, description or code. **Select matches** and
**Clear matches** affect only the search results. Clear the search and choose
**Selected only** to review all grants before saving. Administration requires a
live human session and recent MFA through Auth. Machine tokens cannot administer access.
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

Two permissions have different effects for an automation account and a signed-in operator.

- With `updates:configure` and `jobs:run`, a machine client can queue the registered
  `updates.automatic` and `homelab.automatic` jobs. These can install or deploy
  eligible versions under existing policies. Only a verified operator can edit
  the policies. Mira's chat job list is narrower.
- A connected account with `maintenance:restart`, `updates:read` and `jobs:run`
  lets Mira request approval for one eligible service in a manual chat. Only
  the verified operator can confirm it. A machine token cannot submit a restart
  directly or through the generic job queue.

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
dashboard `/health/ready` failure. Logs contain job ID, action and classified outcome,
not payloads or raw upstream errors. Keep the worker endpoint off the public proxy.

The dashboard, its worker, the Mira executor and hosts, the terminal host and Auth log to
standard error through the shared `homelab-logging` crate.
Away from a terminal each event is one JSON object with `timestamp`, `level`, `service`
and `message`, plus `request_id` for an HTTP request, `job_id` and `action` for a job,
`run_id` for a Mira run, and `error` or `sqlstate` for a failure. On a terminal the same
events are readable lines. Every HTTP response returns its identifier in `x-request-id`.
Only the services' own events are written, with fixed messages and identifiers. Do not
add secrets, tokens, terminal or message content, request paths or personal data to an
event.

The log agents on Main and Edge reduce each event to its message and keep `request_id`,
`job_id`, `run_id`, `action`, `outcome`, `operation`, `sqlstate`, `method` and `status` as structured
metadata in Loki for the dashboard, its worker and Auth. Other fields, including
`error`, are not forwarded. A new identifier must be added to both agent
configurations before it can be searched.

The other programs use the same events only for diagnostics a collector receives:

- `homelab-host` runs one operation per start, from a systemd timer or over SSH. Its
  failure, the stack pin outcomes and a skipped image cleanup are events on standard
  error under service `host`. The result on standard output is unchanged: the dashboard
  parses it, and an operator reads the image cleanup list.
- `mira-browser` and the browser proxy (`mira-egress`) write one error event when they
  stop with a failure. The browser's replies on standard output and the proxy health
  check keep their format.
- `homelab-workspace`, `homelab-check`, `mira-computer`, `homelab-core-restart`,
  `homelab-release`, `xtask` and the Windows app with its helpers keep plain output. They
  are commands or desktop programs whose output is a protocol another program reads, a
  job result, or text for the person who ran them; none of it is a collected service
  log.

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

The hourly cleanup removes completed jobs, audit records, domain events, finished
restart batches, resolved incidents and notifications. Each table drains in small
transactions. Every batch checks cancellation and worker ownership. An interruption
leaves prior batches committed. Only job deletion takes the queue lock.
The job history reports removal counts for the successful attempt. A retry counts
only its own work. Availability keeps today and the preceding 365 UTC days.

The restart count covers batches. In the same transaction the worker retires
expired Proxmox results for their verified or refused controller steps. The
step, controller ID, actor and outcome must agree. Direct requests keep their
replay evidence. Active, uncertain and chat-linked results stay intact.
Older results whose parent has already expired cannot be attributed safely.

At steady traffic, the 30-day default limits the amount of operational history.
It does not put a byte limit on the database. PostgreSQL normally reuses space
from expired rows. Watch the age of the oldest retained records as well as disk
usage and the compressed size of the backup. Operator content and deployment
evidence have separate lifetimes.
