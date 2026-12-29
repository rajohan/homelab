# Application operations

Use Applications to manage **existing** Docker containers and Compose-labelled projects. Start, stop
and restart never pull images, rebuild, recreate, prune, delete data or execute arbitrary commands.
Project operations use Docker's API with Compose dependency labels; this is not a replacement
for `docker compose up`. Missing/unsupported dependencies and cycles fail before writes.
Readiness conditions are respected when starting dependents: `service_healthy` requires a running,
healthy container, while `service_completed_successfully` waits for exit code zero independently
of transient health-check failures. Final checks likewise require declared one-shot dependencies
to complete. Failures can leave a project partly changed. Such operations are never automatically retried.

## Boundaries

- Browser: safe metadata and explicit intents only. No endpoint, shell command, credentials or LogQL.
- Dashboard web: live capability checks, recent human MFA, stable revision and idempotent queue admission.
- Worker: exact allowlisted target, identity/revision revalidation, bounded queue age (two minutes),
  job cancellation/deadline, dependency ordering and bounded Docker API calls.
- Auth: no Docker or host-administration access.

Start/stop/restart require `jobs:run` plus their respective `applications:start`,
`applications:stop` or `applications:restart` capability. Reading requires `applications:read`;
logs require `applications:logs`. Machine tokens must explicitly receive these capabilities.
The generic jobs endpoint cannot bypass application confirmation. Accepted jobs expire before
execution after two minutes, measured against the database clock; cancelling/revoking credentials does not roll back already accepted
external effects. Docker offers no transactional rollback or exactly-once operations; ambiguous
failures must be inspected before a new request is made.

Inventory is refreshed every 60 seconds and after successful actions. The UI reads it every five
seconds while foregrounded. Snapshots older than two minutes and unavailable hosts disable control.
Snapshot persistence and freshness checks use the database clock, including rejection of future
timestamps from older writers. The web API exposes that freshness decision to the browser;
worker, web-server and browser clock differences cannot extend the control window.
The API re-filters snapshots against current configuration, preventing removed projects from
remaining readable. Environment variables and arbitrary labels never reach the browser.
Hosts are discovered concurrently with separate 20-second budgets and at most four concurrent
inspections per host. One unavailable host retains its previous identities without preventing
fresh snapshots for reachable hosts. Whole-job cancellation still aborts collection. Confirmation
revisions include health status, so health-only changes also invalidate stale lifecycle intents.
The worker inspects all allowlisted projects on the host before the operation
to detect namespace consumers, including those outside the selected project.
Discovery, planning and final verification each allow four concurrent reads.
Mutations remain sequential.
Each container is revalidated again immediately before its first mutation, after any dependency
waits or earlier operations. The project's exact membership is re-listed before every mutation,
including the start phase of a restart, and before reporting completion. Added, removed or replaced
members fail closed; listing order does not matter. Docker has no conditional compare-and-mutate
API, so this narrows the race window but cannot make external mutations atomic.
After all readiness waits, every selected container is inspected again with at most four concurrent
requests before success is reported. A service that regressed while a later service initialized
fails this final check; declared one-shot dependencies must still have exited successfully.
These are fresh observations, not an atomic snapshot or a guarantee of future availability.

Container actions include transitive same-project network, PID and IPC namespace
consumers. The confirmation names these related services and its revision covers the
whole group. Stop proceeds consumer-first; start proceeds provider-first and waits
for readiness. Restart keeps previously stopped consumers stopped. Missing immutable
provider IDs are rejected before stopping a running consumer: lifecycle actions do
not silently recreate containers or repair their configuration. Cross-project
namespace groups fail closed.

Application host IDs default to the corresponding update reporting source IDs.
If their names differ, set the application's explicit `updateSources` list to the
reporting source IDs for that same physical host. With lifecycle control configured,
every Docker updater source must have such a binding; startup rejects unbound sources.
Update-only deployments with no lifecycle targets remain supported, and unrelated
APT/native-only hosts do not require Docker lifecycle access.
Configuration binds the Docker endpoint and those sources' SSH host addresses to the
same job resource leases, even when Docker uses a bridge IP and SSH uses a LAN IP.
Lifecycle admission acquires all these keys; execution checks that the saved job
still holds the current keys. Unrelated hosts can execute concurrently.
For a container action, membership checks cover its confirmed namespace group, not
unrelated containers on the host. Newly discovered namespace consumers still invalidate
the confirmation, including cross-project consumers. Whole-project actions continue to
require exact project membership throughout execution.

Discovery accepts at most 20 hosts and 200 containers per host. Each inspect response is
limited to 512 KiB, with at most 32 networks, 128 exposed ports, eight bindings per port and
64 mounts. Selected browser metadata is limited to 32 KiB per container, 1 MiB per host and
8 MiB per complete snapshot. A host exceeding these limits is marked unavailable as a whole,
never exposed as a partially actionable project. Retained snapshots follow the same limits;
oversized retained metadata is discarded. The database read also rejects oversized stored snapshots.

## Opt-in production configuration

`HOMELAB_DASHBOARD_APPLICATION_TARGETS` is JSON containing host IDs, labels, exact HTTPS origins,
explicit project allowlists and **secret names**, not secret values. Example:

```json
[
    {
        "id": "apps",
        "label": "Application host",
        "endpoint": "https://docker.example.internal:2376",
        "projects": ["media"],
        "tls": {
            "ca": "HOMELAB_DASHBOARD_DOCKER_APPS_CA",
            "certificate": "HOMELAB_DASHBOARD_DOCKER_APPS_CERT",
            "key": "HOMELAB_DASHBOARD_DOCKER_APPS_KEY"
        },
        "logs": {
            "labels": { "host": "apps" },
            "serviceLabel": "service",
            "servicePrefix": ""
        }
    }
]
```

Give the configuration to both web and worker, but give the referenced TLS credentials **only
to the worker** through its scoped secret delivery. HTTPS hostname verification stays enabled;
redirects are forbidden. HTTP is accepted only for explicit loopback development/test fixtures.
The Docker API version is v1.47; validate host compatibility before enabling it.

**Docker client certificates normally grant daemon-wide, root-equivalent authority.** Application
allowlists restrict this software's behavior, not a stolen certificate. Production provisioning
therefore needs explicit approval, host/network restriction and suitable daemon-side authorization
where available. This branch provisions no listeners, certificates or access grants. Do not include
the dashboard/worker, identity, database or other control-plane projects in an ordinary application
allowlist: stopping them would interrupt the control path and its audit delivery.

## Logs

`HOMELAB_DASHBOARD_LOGS_URL` selects the existing read-only Loki endpoint. An optional
`HOMELAB_DASHBOARD_LOGS_TOKEN` supplies bearer authentication. The web process needs this read
access; it does not need Docker keys. Loki itself does not enforce authorization, so restrict its
listener/proxy accordingly. Only expose a reviewed, redacted stream: the dashboard escapes log
text but cannot reliably remove secrets from arbitrary raw application output.

Each host supplies exact fixed labels plus a label mapped to the **Docker container name**
by default. Set `serviceValue: "service"` to select the Compose service name instead,
for example `serviceLabel: "service"` and `servicePrefix: "app-"`. This includes
retained service history from older container instances and service replicas.
Service-name selectors covering multiple configured projects require `projectLabel`,
even when only one matching service is currently running: retained streams outlive
containers. A single-project scope without that label requires deployment verification
that its fixed labels and service prefix cannot match another project's retained streams.
Never infer historical uniqueness from the live inventory. Verify the actual ingestion
labels before changing configuration. Host selection stays exact and server-owned.
Searches are escaped literal text, with a maximum seven-day range (one day by default),
two-megabyte response budget and timestamp-safe cursor pages. Large timestamp
groups fail explicitly rather than silently dropping records. Retention remains Loki's policy.
Monitor runs a single Loki instance with two query slots. It leaves the time range
intact to avoid cancelling older searches when a page fills. For unfiltered pages,
the dashboard first checks the hour before the cursor. If that yields fewer than
201 entries it reads the full range. Filters always search the full requested range.
Loki log ranges include `start` and exclude `end`. A complete same-timestamp group is read with
`[timestamp, timestamp + 1 ns)`; the next page ends at that timestamp so it cannot repeat the group.

Live updates poll the newest page every five seconds. In the **Logs** workspace,
scrolling down holds the visible records and their cursor while Live keeps
fetching new records. **New records** means newer entries are waiting.
Scroll to the top, press Home with the list focused or choose **Back to top**
to see the newest page. A manual pause stays in effect. In **Application logs**,
the list scrolls with the inspector. Loading older history there turns off
**Live updates**. Turn it on to refresh the newest page. A refresh
error appears with the filters above the previous results. An error while
loading older rows stays at the end of the list. Retry preserves the Live
switch in both log views. Only an open log view queries
Loki. Browser HTTP responses remain private and non-cacheable through the existing API boundary.
An empty range is not itself an ingestion failure: quiet applications may have no
retained events. Widen the range to distinguish this from a wrong selector, failed
collector or a logging driver whose output is not being shipped. Keep existing
redaction and retention; do not bypass them by exposing raw Docker output.

### Disposable preview

Follow the [local sign-in instructions](../README.md) and the
[dashboard walkthrough](../README.md#local-walkthrough). The development launcher
starts Auth, Dashboard and the worker with temporary databases and sample
records. It supplies no Docker targets or Loki endpoint. An unconfigured
view is expected. Live lifecycle operations and log delivery need a separate
isolated environment.

### Application log configuration

Use identical `HOMELAB_DASHBOARD_APPLICATION_TARGETS` on Dashboard and the
worker. Supply `labels` and `serviceLabel`. Set `servicePrefix`, `serviceValue`
and `projectLabel` to match the log producer. Unknown properties invalidate
the target list. When changing a mapping, check inventory and compare results
for the same container, search and time range, including the oldest interval
still available.

### Logs page

The Logs page reads the same endpoint for every host and service, under the `logs:read`
grant. `ops_logs_sources` lists the hosts and services that sent a line in the last seven
days. `ops_logs_query` reads lines by host, service, level, literal text and one event
identifier (`request_id`, `job_id`, `run_id`, `action`, `outcome`, `operation` or
`sqlstate`). The browser sends names only: the server validates them and builds the query,
and both tools use `query_range`, the one path the log proxy exposes. Pages, time windows
and limits are those of application logs. A failed request also shows its method and status,
which are displayed but cannot be filtered on. A job run links to its own lines. Routine
events are sampled by the log agents, so a successful run often has none.

## Job activity

Accepted actions close the confirmation dialog without opening run details automatically.
A worker icon beside the notification bell opens a shared activity panel, showing the
signed-in operator's queued and running jobs and up to five recent completions
from the last 15 minutes. It includes jobs linked to manual Mira and specialist
requests through an eligible tool receipt. The [query](../backend/src/ops/agent_jobs.sql)
checks the owner, conversation, run, job and account. Scheduled jobs and other
operators' jobs stay out of the panel. Activity follows the operator across
routes and refreshes.
Active jobs poll every second while the page is visible, with a five-second idle discovery poll.
The icon animates while a reported job is running, honoring reduced-motion preferences. The
panel opens when this browser successfully submits a manual job, but never from background
polling or scheduled work. Closing it never cancels work or stops status polling.
Job entries open the run inspector and show the latest worker-reported progress.
With `updates:read`, the panel also shows controller restarts and restart
batches. These open restart details. A batch includes its child steps so the
same restart does not appear twice.
Completed entries can be dismissed for the current dashboard session without deleting history.
The panel is not application-specific: manually requested jobs of any registered type appear.
Recent completions are selected by database completion time before applying the five-run limit,
so an older-created long-running job still appears when it finishes.

Application run titles snapshot the confirmed container/project name, for example `Restart web`.
Replays keep the original title even after inventory changes. The run summary shows the final
outcome. Run events show each attempt's own recorded explanation. Cancelling
a queued retry ends it immediately and leaves the previous attempt's reason
in its event. A running job keeps its progress and records the cancellation
request until the worker or recovery reports the outcome.
