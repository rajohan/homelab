# Maintenance operations

The Rust worker executes jobs. With concurrency 3, one existing slot
is reserved for light/network control jobs and two slots accept general work.
Scheduled and human-started checks have identical access to the reservation.
Only light/network jobs with a deadline of at most sixty seconds qualify. Broad
release scans and update preparation with longer budgets use the general slots,
so a slow inventory lookup cannot occupy the reserved lane for several minutes.
Installation and restart jobs keep their physical-host leases. The reservation does
not bypass a pause, a shared resource lock, or deliberately exclusive work.
Among eligible jobs at the same priority, operator requests and post-update service
restarts go before routine checks. Jobs waiting at least two minutes take precedence
in arrival order so background checks continue to run. Queued jobs identify a conflicting host job,
a maintenance pause, an unavailable worker, or the slot they are waiting for.

Jobs → Schedules groups restart checks under **Check restart status**. Expand a
host to inspect its services, or search directly. The menu opens the host's run
history. Each service retains its own manual run, history, schedule and pause.
When the host and service both use the enabled one-minute interval and the same
Linux endpoint, source and SSH credentials, the host job reads the service state
alongside the host report. The worker records a separate observation per service.
Missing or transitioning units remain unknown and appear in the job warnings.
Changing either interval or pausing either schedule separates the checks. They
share a run again when both return to the enabled one-minute interval. Home
Assistant keeps its separate guest probe. Restart actions and approvals do not
change.

If a scheduled host or service check was queued before the worker started and
runs in its first minute, a failure or timeout leaves one minute for the guest
to start before the existing retry. The worker releases the slot and host locks
while it waits. A second failure still alerts. Manual checks keep their normal
retry delay.

Run details distinguish elapsed time, last progress and worker responsiveness.
Quiet package managers are not classified as stuck. Update jobs retain bounded,
verified per-item receipts even if a later item fails. Missing health probes remain
explicitly unchecked; existing stopped services remain stopped. Native application
advisories are not cleared by these receipts.

The Activity section in Jobs links to failed and timed-out runs that finished in
the last 24 hours. Open **Details** in **Workers** for totals across all retained
runs. Job history filters both lists on the server before sorting and paging.
The date on a job row is when it entered the queue. Open the run for the
completion time, last message, events and full requester identifier.

## Explicit restart authority

`HOMELAB_DASHBOARD_MAINTENANCE_TARGETS` is deployment-owned JSON, supplied identically
to dashboard and worker. It defaults to `[]`; existing update consent never grants
restart authority. The reviewed `apps/dashboard/config/maintenance-targets.homelab.json`
catalog supplies this installation's hosts and native services. Main sets
`HOMELAB_DASHBOARD_MAINTENANCE_PROFILE=homelab` on both dashboard and worker
and lists the approved IDs in `deploy/sites/main/compose.yaml`. Both expand the
same unique, known IDs. Adding a proxy or health probe to the catalog gives
it no restart grant. The separate Home Assistant rule below still applies.

Main explicitly includes browser proxies A through F and the terminal host.
Restarting a proxy interrupts requests in that slot. Restarting the terminal
host disconnects dashboard terminals even when the shell is on another
machine. Neither operation qualifies for an automatic post-update restart.

Use the same reviewed ID list on Dashboard and the worker. For custom recipes,
leave the profile unset and supply complete objects. Include the controller,
physical-host, reported-service and system-bus settings explicitly. Check the
PgBouncer probe against the configured pool port (6432 at this site).
Compare the generated host authorities before switching. Each target refers to
an existing update connection by ID. No SSH key, new login, shell command
from the browser, daemon, persistent helper or network route is provisioned
by this feature.

The existing `deploy/compose.worker.yaml` overlay forwards both maintenance and
release-reporting settings to dashboard and worker. Supply the nonsecret recipe
through the normal deployment environment; do not mount the worker's credentials
into the web app.

The Homelab profile also enables maintenance on the Home Assistant OS guest when
the `ha-os` update connection is configured. The worker checks the guest's VMID,
configured name and boot ID through Proxmox. The **Restarts** page lists Core,
Supervisor and each installed app under **Home Assistant**. A separate status
check reads HAOS's staged version and Supervisor's reboot repair. A disabled
reboot check can leave the reboot requirement unknown. Component rows show
restart requests published by Supervisor. For Core, the local observer also
reports integration restart requests. Its heartbeat must be at most 150 seconds
old and match the live boot and Core container process. An unavailable or stale
heartbeat leaves the Core requirement unknown unless Supervisor requests a restart.

Service batches and post-update jobs act only on explicit service restart requests.
A host reboot requires an operator action. The worker verifies a new boot ID or
service instance, Supervisor status and, for guest and Core restarts, Core's HTTP
readiness. Overview uses these same readings to show pending maintenance.

```json
[
    {
        "id": "example-web",
        "connection": "example-host-updates",
        "label": "Example web service",
        "impact": "Example web will be unavailable briefly; other applications remain available.",
        "kind": "service",
        "service": "example-web.service",
        "health": [
            "/usr/bin/curl",
            "--fail",
            "--silent",
            "--max-time",
            "5",
            "http://127.0.0.1:8080/health/ready"
        ],
        "workerIndependent": true
    }
]
```

A host restart uses `"kind": "host"` and omits `service`; its health command runs
after reconnection. It must explicitly describe all affected services in `impact`.
`workerIndependent: true` is a deployment attestation, not automatic dependency
detection. Review the worker host, database, hypervisor, SSH/DNS/secret-delivery and
other dependencies before granting this flag. Targets that can stop the observing worker or its database use
`workerIndependent: false` with an external procedure. A reviewed optional
`proxmox` connection and VM ID enable independent execution for that guest.
The queue drains before PVE checks the approved guest boot and service identity.
When a release deployment target declares Mira, the worker also waits for Mira to
acknowledge this specific restart. Without release targets, the worker requires
that acknowledgement by default. On a worker-only installation, set
`HOMELAB_DASHBOARD_MIRA_DEPLOYED=false` in the worker environment to declare Mira
absent. A live executor still has to acknowledge the restart, and active browser
or local code jobs must finish in either configuration.
A transient unit on PVE performs one restart and records a receipt in
`/var/lib/homelab-dashboard/maintenance-v1`. Success requires a changed identity and a
passing health check. Lost acknowledgements are reconciled from that receipt.
The physical PVE host has its own manually confirmed reboot. Its on-node receipt
records which guests were running before submission. The controller checks for active
PVE tasks, guest locks and persistent guest startup. After reconnecting, it verifies
the new boot, PVE services, expected running guests and configured health before
reporting success. A lost acknowledgement is reconciled without sending a second reboot.

`lockConnections` optionally names additional existing update connections. A restart
holds their source and host leases along with its own, so maintenance of redundant
DNS nodes cannot overlap each other or an update on either peer. A fixed optional
`preflight` command runs on the host under the controller lock after
inspection and before dispatch. Failed checks refuse the operation. Physical
PVE uses the coordinator's fleet-wide drain. Its Homelab recipe checks
Sentinel directly because the primary resolver runs on PVE. Each DNS recipe
asks the other node for the expected database address. Sentinel host restart
also requires UPS mains power without a critical flag. PBS host and API
restarts require no active tasks.

Install the matching host runner before replacing registered authorities.
Regenerate the [controller and local policy files](host-recovery.md) on PVE
and each affected target. Keep maintenance paused until the worker and hosts
agree. Each `homelab-host maintenance-check NAME` has a fixed endpoint and
a bounded timeout.

The catalog covers 11 hosts plus explicitly configured service recipes. Main and DB,
their critical services and the physical PVE node have independently verified restart
paths. A host measurement also lists every service reported by Linux. Setting
`restartReportedServices` on the host allows the worker to restart reported, active
services with a verifiable identity. An existing service recipe retains its specific
health check and execution path. Entries that require manual attention remain visible.
Mira executor, browser host, all six browser network slots and mail tunnel have explicit service recipes. Docker applications keep their existing confirmed controls in
Applications. CLI tools, one-shot backup binaries and package managers have no
long-running service to restart. Shared runtimes are covered by their consumers.

Read-only checks observe the OS reboot flag, selected service state and, when
available, the distribution's `needrestart -b -r l` service list. On physical hosts
and VMs, a reported kernel ABI or version change or obsolete microcode also marks
the host as needing a reboot. Containers use their own reboot flag because they
share the parent kernel. A unit with `KillMode=process` keeps its other processes
through a restart, as containerd keeps the shims of running containers. `needrestart`
lists such a unit until those end, so it counts as needing a restart only while its
main process runs replaced files. The shims are replaced when their containers are.
Missing inspection
remains unknown. Plans expire after two minutes; an accepted queue request has a
five-minute admission budget. Before mutation, the worker rechecks configuration,
boot identity, service state and the systemd invocation ID. Each service activation
has a different invocation ID, so an earlier confirmed plan cannot restart the
same service again after another queued or external restart. The remote command
checks the identity again immediately before mutation. Missing invocation evidence
requires a fresh inspection; a stopped service is never implicitly started.
The database clock controls admission age, including a second check after inspection,
and timestamps restart observations consistently across update and restart workers.
Status probes share the host lock with restarts and updates. A source spanning more
than one host retains an unknown source-level restart requirement; each receipt
still reports the individually verified host.

Only a human with `maintenance:restart`, `jobs:run` and recent MFA may confirm an
individual restart or a batch. **Restart services** takes a snapshot of required,
dashboard-actionable services. Each service is rechecked and executed individually.
Whole hosts always require their own manual confirmation. After a verified APT or
native installation, a separate system-owned follow-up processes newly affected service
instances once the update job has left the queue. It uses the same host permissions,
identity checks, health probes and independent controllers. A cleared requirement is
skipped. A failed verification stops further work on that host for the batch and
generates an operator notification. An unavailable Linux measurement remains unknown.
System-owned batches require a specific rule before dispatch. For Node Exporter
the worker requires the configured unit and its reviewed metrics probe. The host
checks that its main PID owns the only listener on
port 9100. The packaged exporter can use either an IPv4 or a dual-stack
wildcard. The accept queue must be empty with no connections in use across
either address family.
A closed TIME-WAIT connection is harmless. Missing `ss`, unexpected output or
activity leaves the restart for review. The measurement is a point-in-time
sample. It cannot exclude a new connection after the sample. Upgrade host tools
before enabling this worker. Older tools refuse the new idle-only request.

On Monitor only, a verified host tool update can restart the active UniFi
receiver instance whose executable it replaced. The host checks its own
version, the installed unit, the process and its empty UDP receive queue.
Afterwards the new process must own the socket and use the installed executable.
A datagram arriving during the switch can be lost. A stopped receiver stays off.

Main has one additional rule for an update's affected service instances.
Only `dbus.service`, `networkd-dispatcher.service`, `polkit.service` and
`unattended-upgrades.service` can use its Ubuntu system bus profile. The worker
waits for a current qualifying report and for active agent runs to finish.
It handles D-Bus first and reads the new host report before considering any
remaining client. The host repeats the session, dependency, inhibitor, package
lock, network and Docker checks. A client restarted separately must reconnect.
The shutdown helper must regain its inhibitor. Neither a routine status check
nor an old completed batch authorizes a restart.

Transient blockers are rechecked at 30-second intervals for up to 15 minutes.
A deferred child must have a recorded refusal before dispatch. An uncertain
result never authorizes another attempt. Unknown units, changed service
identities and unsupported policies stay with the operator.
The dashboard worker keeps its separate Proxmox drain and health checks.
Auth, databases, network management, agent services and other targets without
a specific rule need operator review. An explicit operator request retains
the existing confirmation, dependency, queue and health checks.

Host file rollout rearms timers and reloads supported configurations in place.
It leaves service restarts for review, including after a credentials refresh.
See [host file handling](host-recovery.md). The final dispatch checks the
confirmation deadline again after the receipt is saved and after any further
bus or guest identity checks. An idle observation is a snapshot. It cannot
reserve a socket against a client that arrives after the check.

The scheduled hourly host configuration check applies these rules to units that
Proxmox restarts and that run with an earlier release's unit files, which Linux does not
report. A check started by hand or by a machine account reports these units but restarts
nothing, because starting a check needs no permission to restart. Only the
dashboard worker qualifies for automatic dispatch through this path. Other
dependencies, including PgBouncer, still need an operator decision. A run is
considered once without the Linux requirement, and only while its invocation
matches the host report. The last 256 runs tried are kept apart from batch history, so a run is
not tried again after its batch expires.
Independent hosts can progress concurrently within general worker capacity. A batch
admits one service per host and respects shared resource locks. Controller and
connectivity restarts run alone within the batch. After a successful service restart,
the worker publishes its verified host report before admitting further work.

The classic Debian 13 system bus has a separate recovery path for systemd 257 and
dbus-daemon 1.16. When Linux reports a pending restart, the host checks active
clients, login sessions, inhibitors and systemd's stop dependencies. A headless host
with only PID 1, logind and the dashboard SSH account's systemd user manager can
qualify. Other clients or dependencies are shown with the reason manual maintenance
is required. The host repeats these checks immediately before the restart.
A transient systemd service journals the operation and reconnects the original
managers if needed. The worker opens a fresh SSH connection and verifies the new
bus ID, service invocation, original user manager and working login interface.
Individual and operator-confirmed batch restarts use the same checks.

The Homelab profile also selects a classic D-Bus 1.16 recipe for Main on Ubuntu
26.04 with systemd 259. Before touching the bus it records the routed uplink,
checks the gateway and an uncached DNS lookup for the dashboard, and identifies
the connected services and their normal sleep or shutdown inhibitors. Unknown
clients, active package installations, interactive sessions and unreviewed stop
dependencies prevent admission. Headless SSH sessions without an allocated
terminal may remain connected on Main. So may PackageKit, which APT starts after an
installation and which quits on its own after five idle minutes. It is not
recovered, since the bus starts it again on demand. A held package lock or an
inhibitor of its own still prevents admission. The preflight identifies their systemd
user managers by unit, executable and PID and checks each manager after recovery.
The host reconnects its managers and recovers
the previously active client services as needed. It verifies the original uplink,
gateway, DNS, login interface, inhibitors, and Docker daemon identity and API.
The worker then checks dashboard readiness from a fresh SSH login and requires
Linux to clear the pending restart. Docker and the guest stay running.

Sentinel's Debian 13 profile restores NetworkManager locally when its binding
to the system bus stops it. Admission requires a working DNS peer, an answering
local resolver, a reachable gateway and a live APC UPS on mains. The runner
recovers previously connected clients and checks the original management address,
route, DNS service, UPS monitor connections and sleep inhibitors. The worker
checks local DNS and the cleared Linux report over a new SSH connection.

DB, Monitor and Nextcloud use a Debian 13 profile for guests that run systemd's own
network, resolver and clock services and the unattended-upgrades shutdown helper.
Those four may be connected to the bus; any other client keeps the restart manual.
Admission requires a routable uplink, a reachable gateway, an uncached DNS lookup for
the dashboard, free package locks and no stop dependencies beyond the network
service's own wait-online and storage units. The runner restarts a client that does
not reconnect on its own and checks the uplink, gateway, DNS, login interface and the
shutdown inhibitor afterwards.

Edge and Mesh use that profile with one more client each. On Edge the Docker daemon
may be connected. It runs without live restore, so the runner never restarts it and
requires the same daemon, outside a swarm, before and after. On Mesh the NordVPN
daemon may be connected, with no stop dependency beyond its own socket. The runner
restarts the daemon when it does not reconnect on its own, which interrupts the VPN
until it is back. NAS has a further client (Samba) and stays manual.

Each host picks its recipe from its own name, so a release carries a new or changed
recipe to the host with `homelab-host`. The profile a recipe names is not part of
what the host compares with its registered recipes.
All restart paths retain the shared Sentinel and Adguard maintenance locks.

Automation tokens are refused even if assigned that capability. Each restart has
one attempt, an audit history and ordinary job notifications. A host request may
disconnect SSH; the worker only polls afterward and never resends the reboot.
Success requires a new boot identity and the configured health check. Cancelling
after the OS accepts a reboot cannot undo that reboot. Failure, cancellation or
worker loss can leave an unknown external outcome requiring inspection.

## Host shutdown time

Docker on Main keeps containers running when it stops, and systemd does not stop their
scopes during a shutdown. They would meet the last SIGTERM of the shutdown, and the VM
would wait 90 seconds for those that ignore it. `homelab-container-shutdown.service`
stops every container before Docker stops, each with its own grace period and all at
once. Its stop does this only while the host is shutting down; at any other time it
stops nothing.

Alloy has five seconds to stop. It sends what it holds within a second when Loki
answers. In a shutdown of the whole node Loki is already down, and Alloy would wait 15
seconds on every guest before dropping the same lines.

The guests' start order is in their Proxmox configuration (`startup`), not in a host
file. Proxmox starts one guest at a time and waits a guest's `up` seconds before the
next, and it shuts the orders down in reverse, one order at a time. Only two guests
have a wait: AdGuard (order 0, 5 seconds) for DNS and DB (order 1, 10 seconds) for
PostgreSQL. Mesh and Edge share order 1. Main, Monitor, NAS and Nextcloud are order 2.
PBS and Home Assistant are order 3. Place a new guest according to its dependencies.
Check the guest shutdown sequence, shared DNS and [host recovery](host-recovery.md#verify-a-restored-host)
before changing the order.

## Restart navigation

Open **Updates → Restarts** or follow the link from Overview. **Hosts** lists
every configured host, including Main and PVE, even when no reboot is due.
**Services** lists configured services and any additional units reported by
the host. **Required** shows the last reported needs. Pending work comes
first. Expand **Services** under a host to reveal the remaining services.

Search by host, service or unit. Requirement and location filters are
independent. Changing a filter returns to the top. Polling preserves the
selection. Groups use the execution lease's host identity and the reviewed
label or inventory source. SSH addresses and trust paths stay on the server.

Use the host refresh to check pending restarts. If a configured service
lacks a current process identity, use the refresh next to that service.
A stopped service stays stopped. Choose **Reboot** or **Restart** to check
the target and its impact. Proxmox can handle a request even when the worker
runs on the affected host. **Outside dashboard** means there is no supported
route for the current observation. Automatic restart eligibility is separate.

**Restart services** covers the eligible fleet when at least one eligible
service is visible. Its confirmation lists the services by host and counts
matches hidden by filters. A changed plan requires a new review.

Worker activity groups restarts by batch and shows the current service and queue
reason. **Needs review** means a remaining restart did not start. **Failed**
takes priority if an attempted restart failed or could not be verified.
The detail distinguishes completed services, failed attempts and work
that never started. A follow-up notification opens the affected batch directly.
When a host check expires or fails, the list distinguishes earlier readings
from current measurements. Only fresh measurements authorize batch actions.

## Releases

Set `HOMELAB_DASHBOARD_RELEASE_REPOSITORY=owner/repository` identically on both
dashboard and worker to enable the read-only `homelab.release` job. The existing
optional GitHub read credential is used only on `api.github.com`. Asset redirects
are limited to official release storage and never carry that credential.

The published manifest must contain both immutable Auth and dashboard images for
the exact version and tag commit. The matching release-triggered Publish release packages
workflow must have completed successfully before publication is labelled verified.
The exact manifest bytes must also match the SHA-256 digest of the unarchived
`release-manifest-<attempt>.json` Actions artifact from that successful workflow run
and attempt. A changed release asset cannot reuse evidence for different image
digests. The release workflow retains this evidence for ninety days; older releases,
expired evidence and builds without this artifact remain explicitly unverified.
For a private repository, the optional credential also needs Actions read access.
Failed refreshes and observations older than twenty minutes are shown as stale.
The panel separately reports the serving dashboard version, live worker versions
and Auth versions from authorized inventory publishers. The UI uses concise
verification and stale-status badges without collection timestamps or build internals.
An available or verified release is not evidence of deployment.

Schedules for removed targets retain their saved policy but are excluded before
scheduler and UI pagination. They cannot block currently configured jobs, and a
temporarily removed target can recover its existing schedule when reintroduced.

## Release qualification and rollout

1. Run the repository's Rust and frontend checks, database baseline checks and application
   builds. Manually verify the affected behavior in the development applications.
2. Follow the [database prerequisites](operations.md#configuration-and-rollout)
   and verify both schema fingerprints before cutover. Check existing job
   receipts and worker reservations on a restored copy.
3. Build and publish through the normal reviewed release workflow. Record the
   previous image digests and a verified dashboard database backup.
4. Pause admission, let active work finish, stop dashboard and worker, explicitly
   run `homelab-db dashboard adopt`, and start both from the same released
   digest. Qualify Auth separately when its release or configuration changes.
5. Verify readiness, one reserved slot at concurrency 3, and a human-started check
   alongside two busy general slots in the development environment. Resume
   the previous worker pause state after production readiness checks.
6. Review and enable specific restart recipes separately. Qualify a noncritical
   service restart and a worker-independent host restart in an agreed maintenance
   window, confirming retained data, new boot identity and actual application health.

Startup checks the component and revision. Use `homelab-db dashboard inspect`
to verify the schema itself. Prefer a forward repair release. A full rollback needs
the matching prior database backup and image pair under a separate recovery plan;
restoring it can discard newer operational history. Keep the normal external deploy
procedure for Auth/dashboard/worker and their infrastructure dependencies.

## Build cache retention

Main uses the `homelab-build-cache-cleanup.service` and `.timer` [host files](host-recovery.md#host-files) to prune unused records in Docker's default builder at 04:30, with
up to fifteen minutes of random delay. Persistent scheduling catches up after a
missed run. `docker buildx prune --max-used-space 4GB --all --force` reduces the
cache toward 4 GB when eligible records are available; actively used records can
keep usage above that target. This is not a filesystem quota.

Write both units with `homelab-host host-files --apply` as root, then run
`systemctl enable --now homelab-build-cache-cleanup.timer`. Inspect the next run
with `systemctl list-timers homelab-build-cache-cleanup.timer` and the last outcome
with `systemctl status homelab-build-cache-cleanup.service`. This requires the
existing Docker Buildx plugin. It does not restart Docker or prune application
images, containers, volumes, databases or release recovery backups.

Development worktrees, preview processes and test images belong to their current
qualification only. Remove them after their receipts have been preserved and no
process or container references them. Keep production checkouts and explicitly
identified recovery backups. Do not replace this with a broad age-based purge of
`/srv` or `/var/tmp`; those locations also hold runtime state and recovery evidence.

## Docker image retention

Main and Edge use `homelab-host retain-docker-images` for their digest-pinned Compose projects. The default invocation lists eligible registry digests. It takes the same project directory locks as deployment and image updates. A busy lock skips the run.

An image is eligible only when its repository is pinned in Compose and has a running container. Both its build and last tag must be at least seven days old. The cleaner keeps tagged images, container bindings including stopped containers, the immediate predecessor of the oldest running build, Compose and environment pins, and Mira's runtime, browser and code image bindings. It also protects the last successful deployment's rollback pins and journals with an unresolved outcome. Changed or unfamiliar configuration can stop cleanup. Docker removes selected images by ID without force or parent pruning.

On Main, the short-lived code guest has no running container between jobs.
Treat the exact local image ID in Mira's `code.json` as active only when
it identifies a single `code-check` digest alongside the Compose-pinned
dashboard in the same GHCR repository. Apply the same age, predecessor,
container and recovery protections. Stop if the configured ID changes.

Install the native host executable and run `sudo /usr/local/libexec/homelab-host retain-docker-images main` or use `edge` on the Auth host. After reviewing its output, write the `homelab-docker-image-cleanup.service` and `.timer` [host files](host-recovery.md#host-files) with `homelab-host host-files --apply` as root, then run `systemctl enable --now homelab-docker-image-cleanup.timer`. The timer uses the hostname to select the project directories and runs at 05:15 with up to fifteen minutes of jitter. Check its counts and the Docker removal outcome with `journalctl -u homelab-docker-image-cleanup.service`.

For Debian and Ubuntu hosts using APT periodic maintenance, `APT::Periodic::CleanInterval "7";` expires downloaded package archives weekly. On the Main development host, use `bun pm cache rm` to clear a regenerable package cache when needed.

## Local cleanup

[Host files](host-recovery.md#host-files) install each timer disabled on a new
host. Preview the scope on that host before enabling it. Replace USER with the
owner of the selected trash on Main. Never run the trash job as root.

| Scope       | Read-only preview                                               | Timer                              | Local time |
| ----------- | --------------------------------------------------------------- | ---------------------------------- | ---------- |
| Linux hosts | `sudo /usr/local/libexec/homelab-host cleanup rollbacks`        | `homelab-rollback-cleanup.timer`   | 05:45      |
| Main        | `sudo -H -u USER /usr/local/libexec/homelab-host cleanup trash` | `homelab-trash-cleanup@USER.timer` | 05:45      |
| PVE and PBS | `sudo /usr/local/libexec/homelab-host cleanup kernels`          | `homelab-kernel-cleanup.timer`     | 06:40      |

After approval, use `sudo systemctl enable --now TIMER` separately for each
reviewed scope. Daily timers add up to 15 minutes of jitter and can catch up
immediately after downtime. Each service rechecks eligibility before it applies
the plan. Inspect the next run with `systemctl list-timers TIMER` and the outcome
with `journalctl -u SERVICE` using the matching `.service` name. Pause future
runs with `sudo systemctl disable --now TIMER`. This leaves a running job alone.

### Manual rollback copies

Use a private root-owned directory named `/var/backups/homelab-rollback-ID`.
Finish the rollout, check recovery and confirm that its copy can expire.
Run `sudo /usr/local/libexec/homelab-host cleanup complete-rollback NAME` with
the directory name only. Review the preview again. Registration records a
fingerprint in the adjacent `.NAME.completed` file. Only registered copies
qualify. The same review applies to existing cutover and prerelease copies.

Expiry is 30 days after the newest modification or metadata change in the
tree. Registering an older copy preserves its age. A `.keep` file at the root
protects a copy. A changed tree, nested mount, link or unexpected ownership
prevents removal. A registered copy marked `review` needs inspection. To
withdraw registration, remove only its receipt. Check the entire copy again
before registering it again. Database rotation, host-file recovery, deployment
journals and PBS snapshots have separate policies.

### Main trash

The timer runs as the named user and can write only inside that user's
`~/.local/share/Trash`. It pairs each item with its `.trashinfo` and requires
a valid local deletion date. The deletion date and both entries must be at
least 30 days old. Missing or malformed records stay in place. The cleaner
never follows the original path in a trash record or a trashed symlink.

### Proxmox kernels

Only signed Proxmox images that APT considers unused qualify. Keep the running
kernel, the closest installed older image, every newer image, held and manually
installed packages and all Proxmox boot selections. A pinned or saved boot
target suspends cleanup. Check GRUB entries, kernel files, initrds and configured
EFI partitions for both retained boot targets before and after removal. APT
simulates the specific removals and checks the exact transaction again under
its package lock. Any additional action stops the transaction. The timer
never runs a general autoremove or reboots the host.

## UPS shutdown order

Restore the private NUT monitor configurations on PVE and Sentinel and
the server users on Sentinel separately. The recovery plan checks only
that these paths exist. Never put the credential files in Git.

On PVE, use the [Debian 13 build of NUT 2.8.5](../deploy/nut/README.md).
The 2.8.1 client can stay alive but fall off the server's login list
after 60 seconds of inactivity. Version 2.8.5 polls while waiting.
Pair `SHUTDOWNEXIT no` in `/etc/nut/upsmon.conf` with the guarded
[`nut-monitor.service` drop-in](../backend/host/files/pve/etc/systemd/system/nut-monitor.service.d/20-pve-guests.conf).
The client stays logged in after requesting shutdown. The unit starts
before `pve-guests.service` so systemd stops it after the guests.
With packaged notify mode the monitor signals STOPPING early, then
waits for a signal itself. Use exec mode on PVE only. This changes
readiness to successful execution. Verify the actual login separately.
Leave the PVE server, driver and scheduler examples to the packages.
The custom notification command and UPS power flag belong on Sentinel.

Apply only on stable mains with Sentinel healthy. Reload systemd and
restart the PVE monitor to pick up the new executable and unit type.
Check `Type=exec`, `NotifyAccess=none`, the loaded order, inactive
local server, online UPS and both monitor connections on Sentinel.
On failure restore the previous packages, unit and private configuration
together and repeat the connection checks. Defer any physical test.

Keep Sentinel's UPS server retries ten seconds apart so an IPv6 address
that becomes available late in boot can still bind. The 30-second
on-battery timer starts the shutdown sequence. It is independent of
the time until output actually stops. Automatic power-on after AC return
depends on actual loss and restoration of power to the equipment. After a
separately authorized test, check both monitor clients, DNS, Auth and
Dashboard. A completed shutdown alone cannot confirm automatic power-on.

Sentinel's [HOSTSYNC](https://networkupstools.org/historic/v2.8.5/docs/man/upsmon.conf.html)
limits the wait for secondary logout to 300 seconds. A lost connection,
a failed guest stop or a slow shutdown can still leave guests running.
Check guest stop results and the time of actual output loss separately.
Preserve the [APC driver patch](../deploy/nut/README.md). A forced
shutdown on mains cannot establish automatic recovery after power loss.

## APT network readiness

On DB, Main, Mesh, Monitor, NAS and Nextcloud, the spare adapter can
remain in the configuring state without a link. Both daily APT services
wait up to 30 seconds for the routable Homelab LAN on `ens19`. A timeout
still allows APT to run. This does not change the network or the timers.
The shared drop-in replaces the vendor's single `apt-helper wait-online`
preparation step. Recheck the interface name and vendor pre-start commands
before adopting a new guest image or changing network assignments.

## Service restart detection

For measured service restart requirements, install the Debian or Ubuntu
`needrestart` package on each monitored systemd host. The dashboard invokes
`needrestart -b -r l` in list-only mode. Set `$nrconf{restart} = 'l';` in a local
needrestart configuration drop-in when package installations should only report
affected services. A missing or failed probe has a distinct status.
