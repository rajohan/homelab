# Infrastructure visibility

Infrastructure reads monitoring data without a Proxmox administrator credential.
The monitoring integration is read-only. [Application controls](applications.md)
and [host maintenance](maintenance.md) use separate permissions and worker jobs.

## Inspecting the inventory

Hosts and guests can be filtered by type, name, node or guest ID. The three
meters compare CPU, memory and the system volume against the limits reported
for that machine. Sorts apply within the physical host and guest groups.
The device selectors sit beside the network and disk history charts.

Storage keeps logical pools separate from SMART devices. Remaining capacity
is the difference between the reported size and used bytes for one pool.
Pools can share underlying storage, so there is no aggregate free-space total.
Select a pool or a disk to see its own availability history.

Applications distinguishes native workloads and worker-managed containers.
The attention filter includes fresh monitoring states other than healthy and
current container problems. The directory and inspector both highlight a
container failure even when the last monitoring check passed. Project operations
still cover the entire Compose project, including rows hidden by a filter.

The Service checks view opens on end-to-end probes when present. Switch to native
services, metrics exporters or all checks to see the other health signals.
A failed probe means the check ran and failed. A failed scrape or a missing
result leaves the target visible with unknown health. The same inventory query
includes probe duration, HTTP response code and the earliest certificate expiry
when reported. The directory highlights certificates with less than 14 days
remaining, in line with the `CertificateExpiresSoon` threshold. These observations
do not change the result of a probe or the health of its application.

## Capacity forecasts

Open **Forecast** in Storage for all four sources or in Backups for PBS and
logical database backups. A pool's inspector shares its history with the
forecast. Expand a row to compare the estimate with the observations or ask
Mira to investigate. No cleanup, pruning or resize is triggered.

- For PBS use the pool reported by Proxmox. Summing logical snapshot sizes
  double-counts data. A change to retention or garbage collection can change
  the growth rate after the observation.
- For filesystems the estimate starts with available bytes, excluding
  reserved space. A mount with a device error or a read-only mount has no
  estimate. SMART drives and filesystems are separate inventories.
- Database sizes show growth without inventing a per-database limit. Check
  the filesystem hosting PostgreSQL for shared space.
- Logical backups have both a per-file cap and a complete-set cap. A failed
  or overdue job invalidates the reading. The 80% warning threshold is
  independent of the estimated time remaining.

The read-only `ops_infrastructure_capacity` tool accepts `group` set to
`pools`, `filesystems`, `databases` or `dumps`. It requires `infrastructure:read`.
The last group also requires `backups:read`, including on cache hits. One
fixed VictoriaMetrics query per group samples the previous 28 days at the
same time of day, using only the preceding three minutes for each point.
The result is shared for one minute. The five-second inventory is unchanged.

An estimate needs a current reading, seven observations and at least five
of the latest seven days. A new limit or two consecutive missing days start
a new series for estimation. The rate is the median of pairwise slopes using
elapsed days. The recent week's rate must agree in direction and be between
half and twice the longer rate. Days to the limit are rounded up and shown
only for positive growth with at most a year remaining. Missing readings
stay visible as gaps. A trend cannot establish whether retention is working.

## Restart impact

Open **Dependencies** on a host, monitored application or restart target. Follow
a linked resource in the same inspector. A restart confirmation reads the
specific plan revision again. Batch members load independently when expanded.
The read-only `ops_infrastructure_impact` operation needs `infrastructure:read`
and, for a restart plan, `updates:read`. A missing, future or older-than-three-
minutes inventory cannot establish current impact.

- A node includes only guests on the same Proxmox instance and node. A host
  name without a unique inventory match is insufficient to attach applications.
  A service restart does not imply a reboot of its host.
- The Homelab maintenance profile also uses native unit ownership, container
  services, shared network namespaces, database route names and DNS peers.
  A configured route suggests a possible dependency. It does not prove a
  connection. A reachable DNS peer still needs an end-to-end DNS check.
- Job activity covers running leases that hold an update lock on the selected
  hosts. Agent activity covers the caller's own running leases. Both require
  their corresponding read grant. For affected dashboard paths, the operator
  can also see a count of distinct accounts polling this process within the last
  minute. Background notifications count, multiple tabs for an account count
  once, and a process restart clears this in-memory observation.

This advisory view cannot certify service inactivity, predict downtime or grant
a restart. Keep the [maintenance checks](maintenance.md) and verify recovery.

## Collection and history

The existing `infrastructure.metrics` job runs every minute. It writes the compact
overview and the detailed inventory atomically to `operation_snapshots`. The job's
lease fence prevents a superseded worker from publishing its result.

The browser polls current inventory every five seconds while visible. The server
shares in-flight collection and caches each attempt for five seconds per process;
it does not persist every poll or create background jobs while the page is closed.
Collection failures remain errors rather than passing old values off as fresh.
When the API succeeds but a known exporter is down, the last successful inventory
retains that source's resource identities with unknown health and null measurements.
PVE identity retention does not suppress a healthy guest exporter: fresh OS CPU,
memory, load, swap and uptime remain available. PVE-owned status and allocations
remain unknown, and LXC CPU never falls back to potentially host-wide OS counters.
Fresh sources continue to update and remain authoritative for actual deletions.
Live reads retain their successful baseline in memory; restarted dashboard processes
and workers seed it from the saved snapshot. No historical measurements are copied
forward and polling still performs no database writes.
Without configured monitoring, the API can still read the saved worker snapshot.
The three Overview meters open directories in place. A segment opens its
resource. Use the arrow keys to move between segments and Escape to return to
the meter. Physical hosts share both chart axes, ending at the most recent history
capture. Missing intervals stay blank. A host without samples has its own
empty state even if a different host is reporting. Overview
requests one history per physical host every minute. The host inspector reuses
the same query for a matching range and device selection. Opening an application
requests its own history every minute.
Focus and reconnect also refresh the view. Supported windows are 1 hour, 6 hours, 24 hours and 7 days. History stays in
the monitoring system, not a second dashboard time-series database.

Historical source selection uses configured exporter identity, not its current
health. A node-exporter outage keeps OS history and the selected interface/block
device, with gaps where samples are missing; it does not relabel aggregate PVE
traffic as device traffic. Agentless guests still use hypervisor history, and LXC
CPU remains sourced from PVE. Current-value fallback is independent of history.

Both processes use `HOMELAB_DASHBOARD_METRICS_URL` and, where required,
`HOMELAB_DASHBOARD_METRICS_TOKEN`. The worker needs these for collection; the web
process needs them for historical queries. A scoped read-only monitoring proxy
need only allow GET requests to `/api/v1/query`; bounded PromQL subqueries provide
history through that existing route. Do not expose write, administrative or
arbitrary proxy endpoints. Tokens are server-only.

`infrastructure:read` protects both inventory and history. History accepts saved
host and UPS IDs, saved interface/disk selections, and a fixed time-window enum, never a
URL or arbitrary PromQL. Queries have deadlines, response-size limits, result
limits and point limits. Upstream error bodies are not exposed to the browser.

## Availability history

Infrastructure → Availability and the resource inspectors show one timeline with
a choice of 1 hour, 24 hours, 7 days, 30 days or 1 year. The percentage above
the timeline divides healthy minutes by scheduled minutes since tracking began.
Time before the resource's first tracked minute appears as “No data” and stays
outside the calculation. After that, both failed and missed checks count as downtime.
Inspect an interval to see how many minutes were up, failed or missing. If a
history query fails, unresolved gaps remain unknown and the dashboard withholds
an incomplete percentage. The 30-day view groups checks by day and the 365-day
view groups them into five-day intervals. Any downtime marks the interval.

Choose Compare to view a second resource over the same period. Each resource
shows its own last checkpoint because histories are cached independently for
five minutes. For periods up to seven days the interruption list groups adjacent
failed or missing minutes and links to the last affected chart interval.
On narrow screens, expand either resource’s list beneath its graph. Longer
periods show only the affected 24-hour or five-day totals. They cannot establish
when an interruption began within a group.

The read-only VictoriaMetrics integration uses the existing instant-query endpoint
for timestamp discovery and bounded MetricsQL rollups. Each checkpoint requires
a sample in its preceding minute. Availability follows Proxmox power/pool state,
application readiness, probe success, service activity, exporter reachability,
SMART, interface link state or filesystem telemetry as appropriate. Collector
failure, stale application data, ambiguous series and absent observations leave
gaps. A host with only node-exporter monitoring measures exporter reachability.
Disk I/O or remaining capacity alone does not establish a healthy state.

The existing minute worker collects the health families in three bounded batch
queries shared by all resources. Its lease-fenced transaction stores two daily
bitmaps per resource in PostgreSQL (observed and healthy minutes). Repeated runs
only count a minute once. The raw bitmaps preserve the distinction between failed
and missed checks. The dashboard reads the most recent
365 days. Hourly retention removes fully expired UTC days and obsolete recovery
cursors. The boundary day remains available until its last minute expires.
The resource cursor retains its first tracked minute as older bitmaps expire.
In the same minute job, a separate bounded recovery pass reconciles up to 12
resource-days, three at a time under a shared five-second deadline. It starts
at each resource's earliest retained sample within the one-year window, fills
recoverable gaps from worker outages,
and advances a per-resource cursor atomically with the merged observed minutes.
Retries never overwrite an already observed minute. Once caught up it only reads
completed UTC days. Background reads rotate among resources; each requested
detail also merges still-retained samples with any incomplete day on demand.
The dashboard cannot recover history the monitor had already discarded. The
two known Compose project and system service renames use their verified label
cutovers, so a rename neither duplicates nor severs a resource's history.
Detail reads are cached for five minutes and limited to four concurrent resources.
If the historical monitor is unavailable, saved daily observations remain readable.

## Metric sources

- Proxmox exporter: node, guest and storage inventory; CPU allocation, CPU usage,
  memory allocation and resident memory; uptime, disk allocation and guest I/O.
- Node exporter: actual OS memory, CPU, swap, load, filesystems, interface traffic,
  errors/drops, block-device throughput/IOPS/busy time and native systemd services.
- Home Assistant System Monitor: paired disk-use/free sensors provide filesystem
  usage when no native filesystem metrics exist. Both sensors and their exporter
  must be available; reported capacity is the sum of their rounded used/free values.
- SMART exporter: physical disk health, temperature and reported endurance used.
  On PVE a rise in the HDD command timeout attribute over an hour raises
  a warning after five minutes. The raw value combines several counters.
  Check `storage-kernel` for failed ATA reads, writes, flushes and link
  resets. A recovered timeout can leave both SMART health and ZFS green.
- UPS collector: the host tool on the UPS host reads NUT and exports line state,
  battery charge and runtime, load, input and battery voltage, and the limits the UPS
  reports itself (rated power, low-battery thresholds, transfer voltages). Infrastructure
  → Power shows them with charge, runtime, load and voltage history. Estimated draw is
  load multiplied by rated power. The history uses separate scales for input and
  battery voltage. Estimated runtime and the UPS low thresholds do not specify
  when a host will shut down.
- Application collector: expected/present/running/ready state, restart count,
  start time and healthcheck presence, guarded by collector freshness.
- Docker resources: the existing host collector reads one-shot stats over its local
  Unix socket for approved inventory containers only. It exports numeric
  `homelab_container_*` counters/gauges labelled by project and service; node exporter
  adds the host. The dashboard never receives Docker socket access or credentials.
  Collection is bounded independently of application health; failures produce
  unknown resource values, not zero usage. No additional exporter container is needed.
- Blackbox exporter: end-to-end checks, shown separately from exporter reachability.
- Native application resources: a small allowlisted collector reads systemd and
  cgroup v2 counters as node-exporter, without administrator rights, network access
  or Linux capabilities. Only its own `/var/lib/homelab-native-resources` directory
  is writable. A single `native-resources.prom` symlink in the existing textfile
  directory exposes that numeric output without granting write access to other
  monitoring files. It exports
  `homelab_native_*` numeric metrics through the same node-exporter textfile endpoint.
  The Rust collector runs as `homelab-host native-metrics`. Its configuration is in `deploy/monitoring` and its systemd units are among the [host files](host-recovery.md#host-files).
  No process command lines, environments, application credentials or log content
  are read. Network and I/O accounting are enabled only on the selected units;
  resource limits and firewall policy are unchanged.
- Host checks: four more `homelab-host` verbs write node-exporter textfiles from
  their own systemd units, which are among the [host files](host-recovery.md#host-files).
  `host-health` runs as root on PVE, PBS and Sentinel and reports backup results and
  timers, the ZFS pools on PVE, the UPS on Sentinel and whether PVE and PBS reach the
  Auth sign-in over IPv4 and IPv6. `storage-detail` reports the age of the disk
  self-tests, ZFS scrub and error counts and recent kernel storage errors on PVE and
  Sentinel. `log-delivery` asks the local Loki on Monitor for the log canary of every
  host. On Linux, `homelab-log-canary.timer` starts a short-lived service every
  five minutes. It writes a fixed message to the journal under a dynamic user.
  Home Assistant's Alloy app emits the same canary every five minutes. It sends
  directly to Monitor at `10.77.20.3:443` with TLS server name and certificate
  verification for `monitor.home.rajohan.no`. A cached negative DNS answer on
  Home Assistant does not delay reconnection. Change the endpoint in
  `deploy/home-assistant/alloy-app/config.alloy` if Monitor moves.
  A live sender retries a transient failure up to 90 times, with at most 30
  seconds between retries. The backlog is not a durable copy.
  Check delivery by the `log-canary` service label and host in Loki.
  `sentinel-watch` checks PVE and the monitoring services from Sentinel every
  minute, sends the incident and recovery notifications and its own heartbeat.
  `host-health --stdout` and `storage-detail --stdout` print the metrics without
  writing, `sentinel-watch --dry-run` runs only the checks and
  `sentinel-watch --self-test` runs offline.

The fixed metric names live in the metrics integration's catalog, not in UI code.
The integration uses `host` and `job` labels for guest telemetry and
`instance`/`id` for Proxmox resources. Guest-name joins are allowed only when unique
across the Proxmox inventory. Duplicate names do not silently merge two machines.
Additional node-exporter hosts remain visible outside the Proxmox guest list.
Templates are excluded; stopped guests remain listed.

The [exporter lockfile](../deploy/monitoring/pve-exporter/requirements.txt)
pins the collector. Checked against `pve_exporter/collector/cluster.py` in
[prometheus-pve-exporter 3.12.0](https://pypi.org/project/prometheus-pve-exporter/3.12.0/),
`pve_node_info` identifies nodes with `name`, and
`pve_storage_info` describes backends with `plugintype`.
Agentless guest history uses the counters `pve_network_receive_bytes_total`,
`pve_network_transmit_bytes_total`, `pve_disk_read_bytes_total` and
`pve_disk_written_bytes_total`. The older gauge aliases are deprecated.

## Interpretation

- **Memory** uses total minus available when the guest supplies both.
  **Assigned memory** shows the PVE allocation when it differs from the
  reported total. Hypervisor resident memory includes guest cache and is labelled as
  such when guest measurements are unavailable. LXC CPU uses PVE measurements
  because guest `/proc` CPU counters may describe the host.
- **Filesystem usage**, **hypervisor disk allocation**, **pool capacity**, and
  **block I/O** are different measurements. They are not substituted for each other.
- Pools, datasets and bind mounts can share capacity. They are never summed into
  a misleading homelab-wide free-space total.
- Host rows show each filesystem's used/total bar, not allocated virtual-disk size.
  Boot partitions remain in the detail view, but are omitted from the compact overview.
  Hypervisor rows show only the root filesystem;
  their storage pools have their own overview. All datasets and mounts remain in
  the host's Filesystems detail view. Nothing is removed from collection.
- Interface rows and charts are independent. Bridges, virtual interfaces and
  physical ports can count the same traffic. Virtual interfaces are initially
  hidden in the detailed table but remain available explicitly.
- Current CPU, network and I/O values use the latest counter pair within a one-minute
  lookback. Historical rate charts retain five-minute averages. Wider chart windows sample fewer points and can
  miss short peaks. Counter resets are handled by the monitoring query engine.
- Null means **not reported**, not zero. Unknown exporters or stale application
  collectors never become healthy by default. A failed refresh keeps the last
  snapshot and marks its age; it does not replace every resource with an empty list.
- Container restart counts describe the current container instance and may reset
  when it is replaced. Readiness without an application healthcheck is explicitly
  distinguished from a configured healthcheck.
- Application CPU follows Linux `docker stats`: 100% means one fully used logical
  CPU, 200% means two. Both Docker and native applications use CPU seconds per
  elapsed second multiplied by 100, without dividing by host cores or CPU quotas.
  Values may exceed 100%; charts do not clip them. Hosts and guests retain
  utilization relative to their total CPU capacity. Current app values use the
  latest counter pair; chart values retain five-minute averages.
  Memory is the working set (usage minus inactive file cache), compared with the
  smaller of a positive configured cgroup limit and the host's total OS memory.
  A zero configured limit falls back to host RAM; an unknown limit stays unknown.
  Capacity is shared, not a reservation or the host's currently free memory.
  Memory charts for applications and hosts include a capacity series measured at
  each historical sample, never a retrospective copy of today's allocation.
  The memory axis ends at the highest capacity in the selected window without
  rounding it upward; any genuinely higher usage sample remains visible.
- Container network counters describe its network namespace. Shared VPN/host
  namespaces can overlap; do not sum them. Docker block-I/O totals may count stacked
  devices more than once and do not represent physical throughput or disk capacity.
  PIDs include threads.
- Native applications use their own cgroup working set and tasks. Their
  memory limits include ancestor ceilings and the displayed capacity is capped by
  the VM's total OS memory, using the same rules as Docker applications.
  Nextcloud groups its dedicated nginx/PHP-FPM services and active background
  job units; its Valkey service remains a separate application. Gateway, pgAdmin
  and Samba each use their own service cgroup. Overlapping unit groups are rejected.
  CPU/network/I/O counters remain per unit: monitoring calculates rates **before**
  summing, so restarting one unit cannot reset another unit's counter. Inactive
  optional job units are excluded; short jobs entirely between samples can be missed.
  IP accounting measures IPv4/IPv6 socket traffic, not Unix sockets. Internal
  exchanges between grouped units can appear on both sides of their counters;
  these are application activity, not deduplicated external bandwidth. Unavailable
  accounting remains unknown rather than reporting partial totals as complete.
- Container history begins when collection is enabled. Missing counters, failed
  collection, stopped containers and samples older than three minutes are gaps.
  Rate charts need multiple samples after collection starts.

## Automatic refresh

`queryRefresh` in shared UI defines polling, focus and reconnect behavior.
Job history, workers, schedules and infrastructure refresh every five seconds.
Worker Activity polls every second while it has unfinished work and every five
seconds otherwise. Job details poll every second until the run finishes.
Session identity refreshes every 15 seconds. Account settings,
automation access and activity refresh every 30 seconds. Chart history
refreshes every 60 seconds. Overview reads each source independently.
The dashboard version returned by `system_status` does not measure health.
Polling pauses in background tabs and resumes when focused or reconnected.
Mutations still invalidate affected queries immediately. Open forms retain their
unsaved values during refresh. Interactive verification challenges are not polled.

These are browser refresh intervals, not guarantees of end-to-end latency. Current
inventory queries use VictoriaMetrics' one-second ingestion allowance instead of
its default thirty-second query offset. Historical queries keep the default.

The monitoring deployment collects CPU, RAM, network and disk-I/O counters every
five seconds. Dedicated filtered scrapes preserve existing metric labels and do not
duplicate series. Filesystem capacity, PVE inventory/storage and Home Assistant
filesystem sensors are scraped every sixty seconds; unrelated monitoring remains
unchanged. Source-side caching (including PVE's own statistics) still limits how
often an underlying value can change.

`homelab-host app-health` publishes application health every minute on Main, Edge,
DB, NAS and Nextcloud. Main and Edge also run `app-health --resources-only` every
five seconds with `homelab-container-resources.timer`. The two jobs atomically replace
separate node_exporter textfiles. The worker's minute snapshots feed background summaries.

The [host files](host-recovery.md#host-files) supply root-owned
`/etc/homelab/app-health.json` for
[Main](../backend/host/files/main/etc/homelab/app-health.json),
[Edge](../backend/host/files/edge/etc/homelab/app-health.json) and
[DB](../backend/host/files/db/etc/homelab/app-health.json).
Keep the Compose project order, services, namespace dependencies and pgAdmin
probe address in those inventories. NAS and Nextcloud use their native
service profiles directly. Before switching, run the new executable as the service user
with `app-health --stdout` and compare the metric names, labels and health values with
the installed collector. Repeat with `--resources-only --stdout` on Main and Edge.

The health and resource units are [host files](host-recovery.md#host-files) and start the
Rust collector directly. After a change, check both the timer result and the timestamps
in node_exporter.

`homelab-native-resources.timer` collects the native allowlist every five seconds.
The existing fast scrape includes these metrics and the slower scrape excludes
them to avoid duplicate series. `metrics_success` and sample freshness guard both
current values and history; an accounting failure never changes app health.
Native history begins at deployment, without copying host history into app graphs.

DB, NAS, Nextcloud, PVE and Sentinel share the [native resource inventory](../backend/host/files/all/etc/homelab-native-resources.json).
The collector reads only the section for its own hostname. On PVE and Sentinel
it also supplies application inventory and readiness.
The native resource service and timer, and on these two hosts only the drop-in
`homelab-native-resources.service.d/health.conf`, are [host files](host-recovery.md#host-files):
install them and `/etc/homelab-native-resources.json` with
`homelab-host host-files --apply` as root. Then enable and start the timer. Expose
`/var/lib/homelab-native-resources/native-resources.prom` via a symlink of the same
filename in the node exporter's textfile directory. Check both the local exporter
and VictoriaMetrics for `homelab_app_expected` and `homelab_native_app_info`.
Each application groups its required daemons. Readiness means every daemon is running;
DNS, HTTPS and UPS probes continue to measure their respective functions separately.

## Local development

`bun run dev` uses the real applications with a temporary database and synthetic
account. Unconfigured monitoring integrations remain unavailable. Use
`bun run dev:services` with explicit development configuration when read-only
telemetry is needed. Never use production identity/database credentials. Stop the
temporary development command with Ctrl+C to remove its database.
