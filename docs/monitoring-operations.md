# Monitoring, backups and update observations

Overview reuses the same inventory, queue and domain query caches as the detailed
pages. It does not add guest allocations to physical host totals. Alerts and Backups read upstream metadata. Updates separates observations from
[installation authority](update-management.md). Auth and application lifecycle
control work independently of those integrations.

## Incidents

Set `HOMELAB_DASHBOARD_ALERTMANAGER_URL` to a trusted, private Alertmanager API
base. Optional `HOMELAB_DASHBOARD_ALERTMANAGER_TOKEN` supplies a read credential.
`HOMELAB_DASHBOARD_ALERT_EXCLUDED_NAMES` defaults to `["Watchdog"]`.
Give these settings to both web and worker, with network access only from the worker.
If using a proxy, expose only GET `/api/v2/alerts`; this integration never creates
silences, changes routes or acknowledges upstream incidents.

The independent `monitoring.alerts` job polls every minute. Active and suppressed
alerts are included. A fingerprint plus its start time identifies an episode.
Outside [maintenance windows](#maintenance-windows), new episodes and observed
resolution create deduplicated notifications in the incident transaction. Read/dismiss receipts affect
only that person's notification inbox, never the incident.
Resolved history sorts by resolution time, with the incident ID breaking ties.
Cursor timestamps preserve PostgreSQL microseconds, including across retention deletions.

On **Current incidents**, select an hourly bar to inspect openings (amber) or
resolutions (green). The chart covers all recorded incidents, independent of the
list filters. A resolved incident can appear in both lists for the same hour.
The chart keeps the selected time boundaries until you close the panel. Agents
can pass the exact `activity` start and `opened` or `resolved` as `hour.start` and
`hour.kind` to `ops_alerts_list`. The interval includes its start and excludes
the following hour.

A failed, oversized, malformed or cancelled poll does not resolve anything or
advance freshness. Three minutes without a successful observation is stale.
History starts when collection is enabled: alerts that begin and end between
polls cannot be reconstructed. Dashboard history is not a replacement for the
monitoring system's event history. Pausing the worker also pauses observation.
Only allowlisted resource labels are retained; arbitrary annotations, URLs and
raw payloads are discarded. Resolved history follows job retention.

### Meshnet access

Mesh is the primary gateway. Select Sentinel manually for the backup route.
`MeshnetInterfaceMissing` warns per gateway after five minutes without a
`nordlynx` interface in the node exporter's inventory while the exporter
responds and `nordvpnd.service` is active. Separate alerts cover outages of
the exporter and the service. A working tunnel can report an unknown link
state. The interface alone cannot confirm that a client can route traffic.

`MeshnetRecoveryFailed` warns when recovery keeps failing with the interface
present. Check `systemctl status homelab-meshnet-recovery.service` and
`ip link show nordlynx`. Verify the account, device and client permissions
privately with `nordvpn account`, `nordvpn settings` and
`nordvpn meshnet peer list`. Keep login links, tokens and peer details
out of chat and logs. Test private DNS and the dashboard from an authorized
client on mobile data. Keep the other gateway available throughout.

Keep optional usage statistics off on Mesh and Sentinel with
`nordvpn set analytics off`. Verify `User Consent: disabled` in the settings.
The client can still try to reach `applytics.nordvpn.com` for
[essential telemetry](https://github.com/NordSecurity/nordvpn-linux/issues/1035).
An AdGuard Home user rule returns `NXDOMAIN` for that exact name from the
IPv4 and IPv6 addresses of Mesh and Sentinel. A null address sends retries to
the local TLS listener on Sentinel. Keep those four client addresses current
on the primary and verify that the rule reaches the replica.

**Enroll one gateway at a time.** The release installs the service and timer
on Mesh and Sentinel. Activation requires operator approval. Use a distinct
Nord access token per device in `HOMELAB_MESHNET_LOGIN_TOKEN` in Doppler
project `rajohan`. Sentinel uses `hosts_sentinel`. Mesh uses `apps_mesh`
with just that secret and `HOMELAB_LOG_INGEST_PASSWORD` referencing
`${rajohan.prd.HOMELAB_LOG_INGEST_PASSWORD}`. Never put a gateway credential
in `hosts_logging`. The shared reader on Mesh can supply only the log password.

1. Install the matching host tool and manifest first. Keep a private return
   copy of the current reader and encrypted cache. Set the config's read-only
   service token in `/etc/homelab-secrets/doppler.token` (root, 0600).
   Run `systemctl reload homelab-secrets.service`, then
   `/usr/local/libexec/homelab-host secrets offline-check`. Check Alloy
   delivery. If these checks fail, restore the reader and cache and reload.
2. Confirm the intended Nord account and active device, including who may
   route to the LAN. Use NordLynx with firewall and routing on, auto-connect,
   kill switch and post-quantum VPN off. Resolve the client's consent
   question yourself. Check that the local DNS forwarding unit is active
   and, on Sentinel, that `homelab-mesh-forward.service` is active.
3. As root run `/usr/local/libexec/homelab-host meshnet enroll`, then
   `/usr/local/libexec/homelab-host meshnet check`. The private enrollment
   file `/etc/homelab-secrets/meshnet.json` stores fingerprints of this
   machine, account, gateway, grants and token. A match confirms the pinned
   values. Only a real sign-in tests whether Nord accepts the token.
4. Run `systemctl enable --now homelab-meshnet-recovery.timer`. The timer
   checks at two minutes after boot and 90 seconds after each run. With a
   missing interface, recovery requires two explicit signed-out readings
   from both account and peer commands and a disabled Meshnet switch.
   It fetches the credential on demand, checks the enrollment, then uses
   the NordVPN terminal prompt. It checks the account and peer grants
   after login and tries to turn off an unverified connection, even if
   the login command timed out. Only a confirmed login can turn Meshnet on.
   A failed sign-in has a 30-minute retry delay.

**Pause or rotate.** Stop the timer before any deliberate logout, credential
rotation, device replacement or permission change. Run
`systemctl disable --now homelab-meshnet-recovery.timer` and confirm the
service has finished before proceeding. A disabled Meshnet switch on a
signed-in account stays off. Verify approved changes before enrolling again.
The alerts operate independently of the timer.

### Maintenance windows

Open **Automations → Maintenance** or choose **Maintenance** on a new timed
Calendar entry. Both views edit the same owner-scoped appointment. Choose up
to twelve hours and one or more hosts. For each host, keep **All services** or
select specific services. Clearing the last service leaves an incomplete
selection. A window for Mira on Main and PostgreSQL on DB cannot match
PostgreSQL on Main. The list includes the last seven
days, today and twelve weeks ahead. Calendar still shows other dates. The
window links the latest matching incidents, with active ones first. Their
timelines link back to the appointment. A matching interval does not prove
that the work caused the incident.

Schedule the window before work starts. A matching interruption stays in
Incidents without a new Dashboard notification or Homelab Pushover alert.
This also applies to automatic maintenance. Both channels check the host
and chosen services, including systemd unit names and mapped service probes.
An **All services** window also covers the host's application availability.
An outage that recovers entirely within the window stays quiet. A continuing
failure can alert when coverage ends. Disk health, backup failures, power
and Edge Security alerts remain independent. Job results still report the
outcome of the work. See [phone delivery](notifications.md#phone-alerts)
for sender setup and confirmation.

In a planned window, investigations continue by default. To wait for a known
interruption, select one or more rules under **Defer investigation** before
the window starts. Each selected rule applies to the selected host and service
pairs. A host added after selecting a rule needs an explicit service choice.
Investigation deferral matches exact, case-sensitive incident names and host labels.
A service selection matches the incident's service label (or its component
when there is no service label). Only **All services** includes an incident
with neither. A check grouped by a component such as DNS does not establish
a host. Incidents without a host never qualify for investigation deferral.

The picker excludes ignored rule names and known critical rules. The worker
derives a candidate flag from rule configuration without storing raw labels.
The incident severity at dispatch still decides eligibility. Only the owner's
**Incident opened** triggers wait. The incident must start in the half-open interval from
start to end and have warning or informational severity. This leaves critical
incidents, earlier outages, other triggers and queued work alone. The next fresh observation at or after the end must
confirm the incident is still active before the normal delay, cooldown and
access checks can admit work. A recovery during the window needs no late
investigation.

Remove a host, service or rule and save to release that part early. This also
removes the corresponding calendar links. Narrowing **All services** to a list
is allowed. Adding targets or rules to a running window requires a future
start. Changing the order has no effect. Set the end to now to finish early
and retain links to earlier incidents. Deleting a window releases its hold
and removes its links.

### Who can plan maintenance

Saving a maintenance window in Dashboard requires fresh verification because
it can silence alerts. Ordinary appointments, removing the maintenance scope
and deleting a window do not require this check.

A writable chat or assignment can use the calendar to plan an interruption.
For a new agent window, hosts and host-specific services must match the current
infrastructure inventory. All definitions with the chosen rule name must
be healthy, eligible and noncritical. Snapshots expire after three minutes.
An agent can narrow or finish its own window when monitoring is unavailable.
Only the operator can change an operator's window or an automatic window.
External calendar writers can manage ordinary appointments only. Viewing linked incidents requires the operator dashboard.

External calendar readers need `infrastructure:read` for automatic windows,
including their separate `maintenance` event stream. This also applies after
a manual edit. Schedule readers need the same infrastructure access to
see maintenance targets. A reminder explicitly attached by the operator
can still read its own appointment until that reminder expires.

**Automations** supports [maintenance on timed custom runs](mira.md#schedules-and-integrations).
A window cannot authorize a restart, change an update policy or grant a
deployment slot. The dashboard's health checks keep running.

### Automatic maintenance

The Main worker reads the same account ID as Mira from
`HOMELAB_MIRA_DASHBOARD_OWNER`. It does not need Mira's token or a
connected model. A worker without a configured calendar owner skips the
calendar integration. Queuing, reviewing, preparing
or checking a change does not open a window.

Homelab records the expected interruption before dispatch. This includes
operator, agent and automatic requests. A window records a possible outage,
not proof that the host accepted a change. Check the job or host receipt
for the result.

- Service restarts use the exact unit. A host restart covers that host.
  A physical node restart includes running guests on the same Proxmox
  instance and node, using the same parent check as Dependencies and a
  fresh inventory. Sending a guest restart through PVE covers the guest.
- Container stops and restarts include the affected applications. Docker
  upgrades include configured network namespace dependents. Starting stopped
  containers alone opens no window.
- OS package scripts and applying host files can affect multiple services
  on one host. Application updates follow their service or component.
  A batch reuses a window only if its targets still match and there
  is time for the next host call.
  Staging tools, a bootloader or static cards does not restart a service.
- A release uses the services and units of each host at its own submission.
  Waiting for active jobs, a failed preflight or a rejected policy creates
  no deployment window. Stopping an unresponsive Mira uses its own window.

Only a host restart automatically selects rules. The candidates are
`ApplicationHealthReadFailed`, `HostHealthReadFailed`,
`HomeAssistantHostSensorsUnavailable` and `ResourceScrapeUnavailable`.
Without current eligible rules, investigation stays on. Other automatic
operations leave investigation on unless covered by a separate plan.

A matching active calendar plan keeps its original rules and end time.
Homelab closes its own window as work settles, including on failure.
A time limit bounds the window even after a lost connection. Editing a
generated window in the dashboard transfers control to the operator.
Untouched automatic entries expire with operational history. Manual
appointments and edited entries are retained.

### UniFi updates

A confirmed start creates a bounded **Update UniFi** entry in the owner's
maintenance calendar. Gateway and uplink switch windows last 25 minutes.
They cover routed reachability probes, Monitor delivery, the Home Assistant
log canary, Main's browser host and Bitmagnet, and Nextcloud's background job.
A Network application update covers router management probes for ten minutes.
An access point update is recorded for ten minutes with no hold on wired
services. Hosts on Monitor's own subnet keep their exporter alerts during a
gateway update. Shorten a window to release it early or delete it to cancel
the hold.

On the Main worker, set `HOMELAB_UNIFI_API_KEY` to a local Network API key
with read access to the site. Set `HOMELAB_UNIFI_UPDATES` to a JSON object
with `siteId` and a `devices` map from adopted device UUID to `gateway`,
`switch` or `accessPoint`. Use `switch` only for an uplink carrying monitored
traffic. Select up to 32 devices on a site with up to 100 adopted devices.
Keep credentials in the worker's secret store.

The worker reads the [adopted devices](https://developer.ui.com/network/v10.6.102/getadopteddeviceoverviewpage)
from the local HTTPS endpoint on `router.home.rajohan.no`. Only `UPDATING` on
a configured device starts a window. An available update, a missing device,
a failed request, a change of firmware version or a CEF datagram cannot
start one. A failed check appears under **Phone alerts**. Repeated starts for
the same profile within 45 minutes leave the original deadline unchanged.
Polling requires an intervening healthy observation to rearm.

Some consoles stop reporting before they advertise an update. When the
console supports an authenticated **update started** webhook, configure
a separate random 64-character hexadecimal `HOMELAB_UNIFI_UPDATE_SECRET`
on Dashboard and send the same value as the `X-Homelab-Update-Key` header.
Use an HTTPS POST to `dashboard.home.rajohan.no` at
`/api/unifi/gateway-update` for a gateway OS update or
`/api/unifi/network-update` for the Network application. Edge restricts
both routes to the gateway. The receiver ignores the body. Keep the key
out of URLs. Leave these actions disabled if the trigger or header is
unavailable. Without a confirmed start the senders keep alerting normally.
Check the calendar and both sender confirmations during a supervised update
before relying on automatic coverage.

## Backups

The `backups.status` job reuses the existing read-only VictoriaMetrics endpoint
once per minute. It reads `homelab_backup_*`, node-exporter reachability and
health collector timestamps and results,
including PBS guest jobs, host/config jobs, verification and PostgreSQL logical
backups when the corresponding collectors publish them.

On PBS, schedule `pve-weekly-verify` for `pve-backups` at 05:00 daily in
Europe/Oslo, after the nightly backups. Keep the exact job ID so the collector
recognizes the results. Skip verified snapshots and recheck them after 30 days.
Each daily backup and verification becomes overdue 32 hours after its last
successful completion. A failed attempt raises a separate alert.

Success comes from the task's completion result and maximum allowed age, not a
recent scrape. Disabled, running, failed, overdue and unknown remain distinct.
Missing exporter data never carries forward old healthy measurements. Backup
identity survives an exporter outage or a failed source check. A collector file
180 seconds old or more than 60 seconds ahead also makes the current state
unknown, even when node exporter keeps serving it. PVE guest history, PBS
task history and each host's backup service are checked independently.

The Backups page combines this feed with the PBS catalog. Only an exact
datastore, root namespace and group in the host collector's target list can
link a snapshot group to a task. Other groups and tasks remain visible on
their own. A current guest name is only a display label. It never selects
a backup. Task state expires after three minutes and the catalog after
fifteen minutes. Stale results cannot contribute a healthy or verified count.

The counters filter the same target list. Verification is a result per
snapshot, independent of task success and protection. The latest verified
copy is dated by its creation time. Verification does not prove a restore.
The catalog does not list backup contents, download archives or restore data.

### Retention and capacity

The PBS policy keeps the latest three snapshots, one weekly and one monthly
per group, with no extra daily or yearly tiers. Protected snapshots have
a separate lifecycle. Use a prune preview before changing policy. Retained
VM blocks can change even with a fixed number of snapshots. Compare actual
free space and garbage collection results after pruning. A local database
dump still needs a matching PBS backup. For a new baseline, see
[protected recovery points](releases.md#protected-recovery-points-after-the-20-rollout).

### Recovery readiness

Select **Recovery** on Backups to inspect the twelve expected groups in the
Homelab profile, including groups with missing observations. The same checks
appear in a linked backup's details. The read-only `ops_backups_recovery`
operation requires `backups:read`. The newest copy has its own verification
result. An older verified snapshot cannot cover a newer failed copy.

- `infrastructure:read` adds current guest matches from the stored inventory.
  A missing, ambiguous or unavailable guest leaves the name and host-specific
  evidence unknown. A guest number alone cannot transfer a drill to a new host.
- `updates:read` adds configuration checks from the last two hours. A failed
  check invalidates its previous positive result. A current report must match
  the installed release catalog before it can show the configuration in sync.
- On a host with this release, the existing inventory checks the presence of
  the recovery plan's external paths. It checks runtime file types, nonzero
  lengths, ownership and modes against the local manifest. Only aggregate
  results are added to the report. The check never opens a runtime secret,
  contacts Doppler or copies keys. Keep independent access to credentials,
  including [SSH for recovery](host-recovery.md#ssh-access-during-recovery).
  A present file does not prove that a replacement can retrieve or use it.
- Record each [restore check](host-recovery.md#verify-a-restored-host)
  against its host, backup group, date and scope. Keep the exact exercise
  reference with the result. Confirm enrollment separately before marking a
  replacement as tested.

### Manual backup controls

The default deployment is read-only. The optional worker action is limited
to the root of `pve-backups` on `https://pbs.home.rajohan.no:8007`. Keep
the audit token unchanged. The worker uses the existing pinned SSH
connections for PBS, PVE and Sentinel. The dashboard never receives the
worker SSH keys or a PBS write credential.

1. During a separately approved rollout, install the matching host binary
   on PBS, PVE and Sentinel. Check the PVE storage `pbs-pve`, the guest
   preparation hook, both host services and the PBS local API client.
   Review and install the guarded `/etc/sudoers.d/homelab-backup-control`
   on just those three hosts. Ordinary host updates skip guarded files.
2. Set `HOMELAB_DASHBOARD_PBS_CONTROLS=true` on the worker only after the
   hosts are ready. A connected worker advertises the action. The browser
   requires current catalog data, confirmation and recent security verification.
   Only the verified operator can queue these jobs. A Chat proposal from
   Mira or an authorized specialist uses this same queue and verification.
   See [PBS requests in Chat](mira-operations.md#pbs-requests-in-chat).
3. For a rollout check, use an agreed test guest, follow the job in Worker
   activity and compare the exact new timestamp, verification result and lock
   against PBS. Remove protection only on a disposable copy. The next cleanup
   can delete an unprotected snapshot. To disable controls, remove the option
   after active work finishes, restart the worker and remove the guarded grants.

Choose **Back up now** on a monitored group to create one backup. PVE uses
snapshot mode, the existing Nextcloud hook and no local pruning. A transient
`homelab-vzdump.service` keeps the guest backup and its cleanup independent
of the SSH connection. Nextcloud can be unavailable while its backup runs.
Protection for guests is requested at creation. PVE and Sentinel run their
existing host services. For a protected
host backup the worker waits for the service and protects only a single new
copy whose group and timestamp it can confirm. If that second step fails,
check for an unprotected copy before starting another backup.

The menu for each existing copy offers **Verify snapshot** and either
**Protect snapshot** or **Remove protection**. These operations are also
available for retained groups without a current backup job. A verification
asks PBS to check the selected snapshot even if a previous check passed.
The worker follows the PBS task and reads the catalog again. It never changes
the retention policy or offers delete, prune, download or restore.

Only one manual operation can be active at a time. A queued action may be
cancelled and must start within five minutes of confirmation. A running
operation may continue on the host after the worker loses contact. Check
Proxmox task history and the refreshed catalog before resubmitting an
unconfirmed action. The queue never retries a started backup automatically.

## Software inventory

Each source has its own automation account with only `updates:publish`. Configure
the same source registry in web and worker:

```json
[
    {
        "id": "example-host",
        "label": "Example host",
        "publisher": "11111111-1111-4111-8111-111111111111"
    }
]
```

The value goes in `HOMELAB_DASHBOARD_UPDATE_SOURCES`. IDs and publisher accounts
must be unique. The authenticated publisher determines the source; the submitted
body cannot select another host. Human sessions cannot publish reports. A Home Assistant
source is registered from its configured Supervisor update targets. The worker reads
that source directly. It needs no publisher account and accepts no pushed reports.

The host sends reports through the scoped `ops_updates_publish` tool at `/mcp`. The
publisher and receiver both enforce a 950,000-byte report limit. Only this tool with
the publisher grant can exceed the usual 128 KiB MCP request limit. The dashboard
checks the token's source binding, item count and report structure before storing it.

The installed `/usr/local/libexec/homelab-host inventory` command reads its host's entry in
[`host-inventory.json`](../apps/dashboard/config/host-inventory.json), which is built into the
tool, and the installed runtimes from `/etc/homelab-updates/inventory.json` where that file
exists. It observes APT versions, those runtimes, the listed native applications
and allowlisted Docker projects.
For Debian/Ubuntu/PVE/PBS use the host's normal repository refresh mechanism.
Reports older than 26 hours, incomplete reports and APT indexes older than 48 hours
are stale. Candidate versions reflect configured repositories, including package
holds; they are not a promise that upgrading has been tested.

Update sources also shows host reboot requirements. Each minute, the maintenance host
check records its reboot flag for Restarts and Updates together. A missing flag or an
observation older than three minutes is shown as unknown.

Run the collector daily using the host's existing scoped Doppler delivery:

```sh
doppler run --no-fallback -- /usr/local/libexec/homelab-host publish
```

Its environment needs `HOMELAB_DASHBOARD_ORIGIN` and that source's own
`HOMELAB_DASHBOARD_UPDATE_TOKEN`. Do not store the token in the JSON, arguments,
repository or a plaintext backup. A host's entry in `host-inventory.json` contains
nonsecret paths only:

```json
{
    "apt": true,
    "dockerProjects": ["example"],
    "imageTrackingTags": { "example-web-1": "stable" },
    "nativeApplications": [
        { "provider": "adguard-home", "path": "/opt/AdGuardHome/AdGuardHome" },
        { "provider": "node-exporter", "path": "/usr/local/bin/node_exporter" }
    ]
}
```

A host with runtimes keeps `{"executables": {"bun": "/srv/runtimes/bun/VERSION/bun"}}` in
`/etc/homelab-updates/inventory.json` (root-owned, not writable by others); a runtime
update rewrites it. Executable names are `bun`, `node`, `github-cli`. Docker inventory requires
local daemon access, which is security-sensitive even for read-only commands.
Do not grant it merely to enable this collector; qualify host access separately.
Non-APT appliances require a publisher implementing the same validated report
contract. Unsupported sources remain absent/unknown, not falsely current.
Install the native binary from the reviewed release on each publisher host. Native entries use explicit nonsecret installation
paths and fixed provider-owned version arguments, not arbitrary command arrays.
The [collector](../backend/host/src/inventory.rs) checks AdGuard Home and Sync,
Node, SMART and Blackbox exporters, Alertmanager, VictoriaMetrics, Prometheus,
Alloy, Loki, Traefik, CrowdSec with cscli and NUT. Give VictoriaMetrics tools such as vmalert and
vmbackup distinct IDs and names. The collector reads code-server's package
metadata without starting it. It reads Python distribution metadata for pgAdmin
and the PVE exporter environment, and Nextcloud's version from `version.php`.
Raspberry Pi bootloader candidates come from the installed package.
Nextcloud app updates depend on the app store response. A failed app listing
marks the report incomplete and may leave out the apps. A failed version check
for an individual registered binary retains an unknown row.
APT observations already include PostgreSQL, PgBouncer, Valkey and other installed
packages when APT owns them. The default attention filter hides current packages;
select **All software** to see them. A successful report only asserts
coverage of its configured sources, not discovery of every possible private binary,
appliance, Python environment or application extension.
The native publisher reports success only after the API explicitly accepts the observation.
Rejected out-of-order timestamps and malformed receipts fail delivery rather than reporting success.

The hourly `updates.releases` job compares runtimes and registered native applications
against fixed official GitHub, npm and PyPI release feeds. Feed lookups are shared
across hosts within a worker run to avoid repeated anonymous API requests.
Stable latest releases are used, not project
dependency RC channels. Public Docker Hub/GHCR tag checks compare the correct
platform's image configuration digest with the locally observed image ID.
No images are pulled. Private and unsupported registries remain explicitly unchecked.
Digest pins are checked, not treated as package holds. A digest-only image follows
its repository's implicit `latest` tag; `imageTrackingTags` can explicitly select
another channel. A stable full version tag without a channel override checks newer
stable tags with the same version prefix and supported distro flavor. Prereleases
and unrelated flavors are excluded. Enumeration uses fixed origins and bounded
pages rather than following server-supplied URLs; incomplete catalogs with no verified
result fail visibly. Returned manifest digests are retained in candidate references.
Tracking-tag updates without comparable semantic versions cannot be classified as
patch/minor. Fixed-origin image-config lookups also check OCI version labels; missing
or inaccessible metadata leaves installation manual. Availability
is independent of permission to install. This collector and comparison job do not
install anything or enable automatic updates.
Lookups have bounded concurrency, response sizes and deadlines. Least-recently
checked sources are processed first; unavailable feeds remain unknown.

Source summaries exclude package arrays. Software lists fetch at most 100 items
per request with automatic cursor continuation and shared virtual scrolling.
Permissions separate read, publish and manually triggering collection jobs.
See [Update management](update-management.md) for separately authorized installers,
per-target patch/minor automatic policies and production qualification requirements.

## Deployment and acceptance

Use the [dashboard baseline and upgrade procedure](operations.md#schema-migrations).
Run web and worker from the same release digest.

The [development launcher](../xtask/src/dev/mod.rs) registers five sample sources.
The [fixtures](../xtask/src/dev/fixture.rs) include four software reports and
leave Preview E without a report. A stale host and probe exercise the unavailable
monitoring path. No live incident feed or backup metrics are supplied.

Production qualification still needs scoped source accounts/tokens, collector
timers, a read-only Alertmanager route and verified log selectors. Existing
Pushover senders use [a shared delivery policy](notifications.md#delivery-setup).

# Snapshot catalog and rule inventory

Snapshot metadata and loaded alerting rules are independent read-only integrations;
neither is inferred from firing incidents or backup task history.

- `HOMELAB_DASHBOARD_RULES_URL` is the deployment-owned vmalert/Prometheus-compatible
  base URL. `HOMELAB_DASHBOARD_RULES_TOKEN` is optional bearer authentication.
  The worker reads only `GET /api/v1/rules`, every minute. All loaded alerting rules,
  including inactive and heartbeat rules, are listed. Recording rules are excluded.
  The built-in `Watchdog` in `homelab-alerting-heartbeat` should always fire.
  The dashboard shows a healthy evaluation of that signal as **Heartbeat** and
  excludes it from **Firing** and **Needs attention**. An inactive evaluation
  shows **No heartbeat** under **Needs attention**. This describes the rule
  evaluation only. Healthchecks monitors delivery separately.
  The infrastructure summary counts firing alerts in VictoriaMetrics excluding
  `Watchdog`. If no other alerts fire, a fresh Homelab `Watchdog` sample
  confirms zero. Without that evidence the count stays unknown. A missing
  heartbeat never hides a positive count.
  Three-minute-old snapshots or missed evaluations become unknown, never normal.
  Unloaded/disabled rules cannot be inferred from this API. Raw expressions,
  annotations, labels and provider error messages are not stored or displayed.
- `HOMELAB_DASHBOARD_PBS_URL` is a trusted HTTPS PBS origin.
  `HOMELAB_DASHBOARD_PBS_TOKEN` contains `user@realm!token:secret` from Doppler,
  sent as `Authorization: PBSAPIToken=user@realm!token:secret` following the
  [PBS API token format](https://pbs.proxmox.com/docs/user-management.html#api-tokens).
  Use a dedicated audit-only account/token, scoped to the selected datastores;
  do not grant backup, prune, modify or restore permissions.
  `HOMELAB_DASHBOARD_PBS_STORES` explicitly lists the datastores and namespaces,
  e.g. `[{"datastore":"backups","namespace":""}]`. Namespaces are not recursively
  discovered. The scheduled catalog job reads snapshot-list metadata every five minutes.
  Group counts and latest logical sizes accompany cursor-paginated snapshot details,
  recorded verification status and protection state. Logical size is not physical
  datastore usage: PBS deduplication/compression makes these different quantities.
  File lists, owner names, comments and backup content are never retained.
  Catalogs older than fifteen minutes remain visibly stale. Stale or unconfigured
  catalogs and failed detail queries show unknown verification and protection state.
  Removed rule configuration also makes retained rule health unavailable. Failed/partial reads do
  not replace a previously complete catalog. Maximum 5,000 snapshots and 2 MB per
  upstream response; exceeding a bound fails visibly rather than truncating counts.

These scopes require separate deployment provisioning. The development launcher supplies
neither a PBS catalog nor a rule service. Qualify both separately. See the official
[vmalert API](https://docs.victoriametrics.com/victoriametrics/url-examples/) and
[PBS access-control reference](https://pbs.proxmox.com/docs/user-management.html).
