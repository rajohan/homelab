# Update management

Reporting does not grant installation access. `updates.releases` remains read-only.
The worker registers installers only for explicit `HOMELAB_DASHBOARD_UPDATE_TARGETS`
or `HOMELAB_DASHBOARD_UPDATE_TARGETS_FILE` configuration.
All automatic policies default to **off**, including Docker and digest-pinned images.

**Source dependencies** reads the installed pins from the deployed manifest.
The worker queues a check at startup when compatible observations are missing or
stale, and checks again after a partial result or failed run with a five-minute
backoff. The worker respects queue pauses and the source-check schedule's enabled
setting. Pending and unavailable upstream versions are shown individually.

The CrowdSec HTTP Generic BF pin comes from the bundled Hub index and must match
the SHA-256 of the packaged rule. Source dependencies checks the official Hub
index for releases. The inventory shows a zero patch component for two-part Hub
versions. Reviewed releases distribute the rule and index together.

Overview and Updates share the same source observations. Overview keeps software
and source dependency counts separate. Follow the source link to inspect each
pin. Preparing changes requires confirmation and starts a task, optionally with a
specialist and model. It can lead to a pull request. An automation using the
Update report template only requests a summary and does not prepare changes.

The two managed Homelab Compose stacks publish verified image pin changes
through [the host-side publication queue](stack-publication.md).

## Home Assistant

The worker asks Supervisor for installed and available versions of Core, Supervisor,
Home Assistant OS and installed apps. **Check updates** also discovers newly
installed apps. Core supports a version-specific installation and an optional
automatic patch/minor policy. To update Supervisor or an app, a verified operator
selects **Install latest** for that component. The production Supervisor API
selects the release at execution time, which may include a newly published major.
The dashboard reports the installed version and excludes these updates from group
installations and automatic policies.

The full Home Assistant check allows up to 75 seconds for Supervisor and another
75 seconds for the local components. A retry of the component list reuses a
successful store refresh. If the local phase runs out of time, the report is
incomplete. A pre-release tool rollout checks Supervisor health and reads
each selected program directly before and after installation. These reads
never refresh the store or replace the full inventory.

Bubble Card appears under Home Assistant when Lovelace registers the local module
`/local/hjem/vendor/card-loader.js?card=bubble-card`. Install the loader from
`deploy/home-assistant/cardLoader.js` as `/config/www/hjem/vendor/card-loader.js`. It reads the
active filename from the same directory's `manifest.json` on each dashboard reload.
The worker verifies the installed file and GitHub's official SHA-256 release digest
before offering or installing a specific version. Its separate automatic policy
covers minor and patch releases. Activating a card swaps the manifest atomically
and retains the previous file for pages that are still loading. Reload Home
Assistant in the browser to use the new version. Card updates require no Core restart.

The certificate receiver and the Core restart observer are the two programs from the
host tool's release archive that run inside Home Assistant:
`/share/homelab-certificates/homelab-certificate-receive` and
`/config/homelab/homelab-core-restart`. Each has its own entry under Home Assistant and
follows the host tool on the hypervisor. That host downloads the archive of its own
release once, verifies it against GitHub's published digest and keeps the checksums it
lists in `/var/cache/homelab-host/archives.json`. A program is current when its SHA-256
is the one listed for that release. Otherwise the entry offers the hypervisor's
release, and installing it has the guest download the same archive, verify the archive
and the program against those checksums, run the new file once with a call that
changes nothing, and replace the installed file with one rename only when it answers
as expected. A file
from a release the hypervisor has not seen shows as `build` and the start of its
checksum and needs a manual installation. The automatic policy covers minor and patch
releases. Install each program by hand once; a missing file shows as unknown.

**Homelab Alloy Logs** is the Home Assistant app that sends selected HAOS journal logs
to Loki. Its files are in `deploy/home-assistant/alloy-app`, and Dependabot updates the
pinned `grafana/alloy` image in its Dockerfile. The host tool on the hypervisor:

- adds `version`, the Alloy release the Dockerfile names, to `config.yaml`;
- writes a `build.yaml` that passes the SHA-256 of the files to the image as the
  `homelab.revision` label.

The app's entry under Home Assistant is current when the image Supervisor built for the
app's version carries this release's revision, and a started app's container runs that
image. Otherwise it offers this release's Alloy version, followed by the
start of the revision. Installing it:

1. writes the files into `/mnt/data/supervisor/apps/local/homelab_alloy`, each checked
   against its SHA-256 in a staging directory first;
2. requests one store reload and allows up to three minutes for Supervisor to
   offer the selected version. The CLI can time out before the store finishes.
   A new offer can confirm a version change after that timeout. A same-version
   rebuild requires an acknowledged reload. If an earlier attempt already staged
   the exact files and the store offers the update, neither step is repeated;
3. has Supervisor update the app when the Alloy release changes, or rebuild it when
   only the files do;
4. waits for a new image with that revision and the app's earlier state. A started app
   must also run a container from that image; Supervisor leaves a stopped app without one.

Immediately before the single build request the tool rechecks the installed app,
its image, state and all five file hashes. An unconfirmed store refresh stops
before the build. Local apps are excluded from generic add-on updates because a
new version needs matching local files. The ingestion password stays in the app
options. The automatic policy covers eligible minor and patch releases.

Install an OS update from its individual software entry and confirm **Update and
restart VM**. The worker verifies the active OS boot slot and checks Supervisor
and Core after the VM returns. Group updates and automation do not authorize
an OS restart. Restarts and Overview use the guest's reported restart requests.

When Core serves HTTPS, set `tlsServerName` on its Home Assistant targets to the
DNS name on its certificate. The health check connects to loopback inside the
guest and verifies the certificate for that name using the guest's trust store.

Core can request its own restart after an integration or configuration change.
Use `homelab-core-restart` from the [Linux release archive](host-recovery.md#installing-the-host-tool) for the Core VM's architecture. To build the observer from the checked-out release for the x86-64 VM:

```sh
docker buildx build --platform linux/amd64 --target native-ha-observer --file deploy/Dockerfile --output type=local,dest=dist/ha .
```

Install the extracted or built observer as `/config/homelab/homelab-core-restart` with mode
0755 before enabling or reloading the `deploy/home-assistant/core-restart.yaml` package.
The same target supports `linux/arm64` for an ARM64 Core installation. The package samples Core's built-in
restart condition at startup, when a restart is requested and once per minute.
It replaces one local receipt in the Core container's `/run` directory.
The worker checks freshness and container identity. An unavailable measurement
leaves Core's own restart requirement unknown.

## Authority and lifecycle

- `updates:read` reads inventory and policies. `updates:publish` can publish only the
  account's configured source; it cannot enable a policy or authorize an install.
- `updates:apply` plus `jobs:run` queues a confirmed candidate. Human requests also
  require recent step-up verification. Automation accounts require explicit scopes.
- `updates:configure` changes automatic policy and requires a recently verified human.
  Confirm the policy version and target revision shown during review, including
  for single targets and first consent. Refresh and review changes before retrying.
- Every request binds the source observation, versions, target and recipe to a digest.
  Native targets own their required `release` provider. Docker targets own their
  optional `trackingTag`; when omitted, only the installed image's own tag/flavor
  may be followed. A publisher's different provider or tracking override cannot
  authorize a manual or automatic install, even after a successful release lookup.
  The worker rechecks it immediately before execution. Individual queued authority expires after
  five minutes; a confirmed bulk host job has one hour of queue-wait time, excluding
  successful execution on the same host from the same confirmation. Expired work must be confirmed again. Changing a target invalidates its
  previous automatic consent. Disabling a policy stops queued automatic work, not an
  installation already executing on the host.
- Automatic admission accepts verified stable patch/minor versions and newer IANA
  data releases of the APT `tzdata` package (for example `2026e` to `2026f`).
  For APT packages with dotted numeric upstream versions, the first component is
  the major version. With the same epoch, an increase in a later component can be
  installed automatically, including `1.2.15.3-1` to `1.2.15.4-1`. Ubuntu's native
  packages have no Debian revision and append Ubuntu's own after the upstream version;
  they follow the same rule, so `3.2.1ubuntu0.1` to `3.2.2ubuntu0.1` (apt and
  libapt-pkg) is a patch and `3.2.1ubuntu1` to `4.0ubuntu1` a major upgrade. This applies
  to every package in the proposed transaction. APT also accepts a higher numeric
  package revision within the same packaging series when the upstream version is
  unchanged, including date-versioned firmware rebuilt for the same backport and
  `2.4.13ubuntu0.1` to `2.4.13ubuntu0.2`. Only the number that ends the Debian revision
  may change there, but the upstream version may take any form, so Debian's security
  rebuild `2:2.11.0+samba4.22.11+dfsg-0+deb13u1` to `-0+deb13u2` is a patch too. A
  version with Ubuntu's suffix compared with
  one without it, or with another vendor's, cannot be compared and needs review.
  The host checks its full APT transaction, including dependency versions and holds.
  Major upgrades, prereleases, downgrades and stale observations require review.
  The admission job reports available, queued and skipped counts and sample reasons.
- **Allow unversioned images** is a separate, per-service exception for Docker's
  `latest` channel. Both installed and candidate images must have successfully
  inspected, absent version labels. The registry and the target host independently
  verify this. An unreadable label, a failed lookup or a known major upgrade does
  not qualify. This consent starts off, is cleared when automatic updates are
  disabled or the recipe changes, and cannot be granted by a fleet or host switch.
- Installers use the existing queue, resource leases, audit trail, progress events,
  notifications and worker-activity UI. An installer has **one attempt**, not retries.
  A failed/expired automatic candidate is not silently requeued while its run remains
  in retained history. The exception is a Nextcloud version that its update server
  stopped offering before installation: nothing was changed, and the version is
  admitted again once the server offers it (see Nextcloud under Native software).
  Hosts are never rebooted automatically.

## Current package observations

The **Check updates** action in Update sources runs the registered read-only
checker across configured sources with current inventory. It joins an existing
full check when one is queued or running. Operators need `updates:refresh` and
`jobs:run`. The button follows the worker through completion before refreshing
the displayed counts. On SSH-managed hosts using the standard package inventory publisher, the
worker reads the installed applications, runtimes and containers again before comparing
upstream versions. It uses the publisher's local configuration without installing
software or refreshing APT repositories. Push-only sources use their latest report.

One scheduled check reads up to four sources concurrently. All sources share
the same cache for that run and at most four external release lookups. Bulk
and automatic checks collect APT observations last, up to eight at a time,
so those observations are fresh when the worker selects updates.

Single-package confirmations recheck the selected target on its own source.
For a uniquely matched application or container the worker verifies the live
candidate against the last complete report. Local Home Assistant items with
checksums use the Supervisor health check and their own provider. APT reads
the host's packages and holds together. These partial checks never advance the
source-wide freshness timestamp. Changed application candidates, incomplete
reports, missing capabilities and ambiguous selections use a full source check.

Per-host and global bulk confirmations run the scoped, read-only worker check
before showing versions. It reads installed APT packages,
current local candidates and holds through each configured SSH target, then resolves
application/image releases. It does not run `apt-get update` or install software.
The source's publisher timestamp remains unchanged; only the worker can record
`aptObservedAt`, and publisher-supplied values are discarded. All APT admission paths,
including direct API calls and automatic policy admission, require an observation
within five minutes. Automatic admission invokes the same checker before selecting
candidates. The target still verifies exact versions and holds immediately before
installation. A repository change after confirmation requires a new plan, never an
implicit upgrade to a different version.

When several APT updates are pending on one host, automatic installation runs one
at a time. After a successful install, the worker checks that host again and queues
the next eligible package under the same policy. A failed or cancelled install
still refreshes inventory. Pausing the automatic schedule or changing the host's
policy stops the continuation.

Successful automatic jobs and internal confirmation checks remain in Jobs history
without creating notifications. Failures and timeouts still notify the operator.

The dashboard groups current security updates first, then incomplete checks, other
updates and current sources. An unknown package status makes a source incomplete even
when the report is fresh. Overview and Updates use the same counts. Restart status
has its own observation time and is shown in the selected inventory.

## Bulk updates

**Review all hosts** and the review control on a source open the same confirmation
plan with different scopes. The selection covers the whole scope regardless of the
current page or search. The install button shows how many updates are included. The plan lists included and excluded software with exact versions and
reasons. Major upgrades require a separate individual confirmation; held, stale,
unverified and unconfigured targets are not silently installed.

Admission checks the complete plan revision in a transaction and queues one nonretryable
job per host/source. Work on different hosts may run concurrently; packages and
applications on each host run in sequence. A shared host lease prevents overlap with
individual installers, including targets using different source IDs for the same SSH
hostname. Configure one canonical hostname per physical host, shared by SSH update
targets and Docker control endpoints. Lifecycle admission adds only the selected
target's host key, which is rechecked against the worker's configuration before execution;
read-only inventory refreshes do not block installations. A failure stops the
remaining entries on that host, while other host jobs are independent. Every entry
rechecks its observation and target before execution. A package already installed at
the approved version by an earlier package dependency is verified without reinstalling.

Source aliases sharing a host do not expire merely because an earlier job in the same
confirmed plan ran for more than an hour. Only successful execution intervals from the
same actor, request, scope and plan revision count against queue-wait time; overlapping
intervals count once and idle gaps or unrelated jobs do not renew consent. A failed,
cancelled or timed-out sibling prevents the remaining same-host aliases from starting.

Each installation retains its 25-minute deadline. A host job gets that budget plus
30 seconds of coordination per entry and one minute of batch overhead, rather than
one fixed hour for the entire list. At most 395 entries per host fit the seven-day
absolute integration-job ceiling; larger confirmations are rejected before admission.
The seven-day ceiling applies only to code-owned, one-attempt, integration-only jobs;
ordinary jobs retain their one-hour maximum. Cancellation, lease loss, stale or changed
observations can still stop a batch; extra time does not extend update consent.
Use the [supported schema and upgrade path](operations.md#configuration-and-rollout)
for the batch deadline constraint.

## Deployment-owned targets

The versioned [target registry](../apps/dashboard/config/update-targets.json) is a
normal nonsecret JSON configuration file. It contains this installation's reviewed
hosts, paths, service owners, fixed recipes and secret-reference names. The [Dockerfile](../deploy/Dockerfile)
copies the registry directly into the dashboard/worker image at
`/app/config/update-targets.json`. Auth does not include it, and
the dashboard does not serve it as a browser asset or HTTP configuration endpoint.

Select it explicitly with
`HOMELAB_DASHBOARD_UPDATE_TARGETS_FILE=/app/config/update-targets.json` for **both**
Dashboard and worker. Unset `HOMELAB_DASHBOARD_UPDATE_TARGETS` when using
the file. Even an empty second setting fails startup. Other installations can
use an absolute, read-only mounted JSON file or inline JSON for APT and Home
Assistant. Docker and native targets must match the registry compiled into
the host tool. Missing files, symlinks, nonregular files, invalid UTF-8,
files over 1 MiB and invalid schemas fail closed.

Shipping the file does not activate targets implicitly, provision access, enable
automatic policies or execute updates. Register a publisher for each pushed source.
The worker registers its Home Assistant source from the selected targets and reads
the installed components and apps from Supervisor on each inventory refresh.
SSH keys, tokens and secret values remain separately delivered to the worker only.
The environment-loader commands are fixed source code; their outputs are never part
of this file or image. They run on the target only when an approved update executes.

The host tool has the registry of its release built in and reads the Docker and native
targets of its own host from it, so no per-host copy is generated or installed. Update
the host tool on a host to the release that changed one of its targets before running
that target.

Changes to this registry follow the normal PR, release and image-deployment process.
Dashboard and worker must use the same artifact/configuration. File and inline loading
share schema defaults and target fingerprints, so switching formats alone does not
change consent; changing any effective target still invalidates previous consent.
Never copy a development checkout's file into production to bypass that release.
Qualify native ownership, updater capabilities and health checks before activation,
including a current tested PBS backup for Nextcloud. Existing automatic policies
remain off unless separately enabled by the operator.

Use a JSON object with one `connections` entry per shared endpoint. Assign a
unique ID and reference it in each target's `connection`. Port defaults to
22 and sudo to false. Every connection must be referenced. Changing an endpoint
affects the revisions of all its targets. The worker and host resolve profiles
before hashing.

For Docker, specify `directory`, `file` and optional `environment` once per
Compose project under the connection's `projects`.
The driver's `project` must name that entry on that connection. Keep `imageFile`,
service identity, tracking tag, dependents and checks on the driver. Stop and
review any disagreement between services before sharing a loader. Unused,
duplicate and unknown projects and per-service overrides are rejected.

In this example the paths refer to separately provisioned, read-only
worker mounts. Do not put private key contents in this JSON or repository.

```json
{
    "connections": [
        {
            "id": "example-host",
            "host": "example-host.internal",
            "user": "update-operator",
            "port": 22,
            "identityFile": "/run/secrets/update-identity",
            "knownHostsFile": "/run/secrets/update-known-hosts",
            "sudo": false,
            "projects": [
                {
                    "name": "example",
                    "directory": "/srv/example",
                    "file": "/srv/example/compose.yml"
                }
            ]
        }
    ],
    "targets": [
        {
            "id": "example-web",
            "label": "Example web",
            "source": "example-host",
            "connection": "example-host",
            "driver": {
                "kind": "docker",
                "name": "example-web-1",
                "project": "example",
                "service": "web",
                "imageFile": "/srv/example/web/compose.yml"
            }
        }
    ]
}
```

An APT target uses `"driver": {"kind":"apt"}` and owns the source's APT packages.
For native software, register the exact inventory item or the Nextcloud app
group, a matching release provider, a built-in [recipe](#native-software)
and a fixed health check. Arbitrary `inspect` and `install` commands are not
accepted. A custom installer requires a reviewed host implementation.

An update replaces a program that is already installed. A host that does not have one
of its registered programs yet gets it with `sudo /usr/local/libexec/homelab-host
program-install NAME VERSION`, for example `program-install node-exporter 1.11.1`. NAME
is the recipe's `component`, or its `release` when it has none, and the recipe must
name a `binary`: the programs that are one released file. The tool downloads that
release for the host's architecture, verifies it against the published digest, checks
that the program reports VERSION and installs it at the recipe's path as root's file
with mode 0755; a path the units name through a version link gets that link. It
refuses a path that already exists and starts nothing: the unit and configuration are
host files, and the service is started by hand once its data is in place. Nextcloud,
the PVE exporter and the Bun, Node.js and GitHub CLI runtimes are still installed by
hand the first time.

SSH uses explicit user/port/key/trust files, strict host-key verification, no agent,
no inherited SSH configuration and no forwarding. The Rust worker coordinates the job; the remote
side is the installed `/usr/local/libexec/homelab-host`, which the worker runs with one
operation name and reads the request from on standard input. Nothing is sent to the
host to be executed, and no daemon, cron entry or backup directory is left there. APT
work goes through `apt-get` and `apt-cache`.

**Privilege boundary:** these are operator-owned recipes, not a restricted SSH shell.
Docker control and `sudo /usr/local/libexec/homelab-host` are effectively host-administrator access.
Application allowlists are not a sandbox if the worker or its key is compromised.
Provisioning that access requires a separate explicit approval and deployment review.
Do not reuse read-only reporting credentials or mount keys into the dashboard web
process. Auth has no dependency on update access. The dashboard runtime image includes
OpenSSH for the worker; the auth image does not.

## Adapter guarantees and limits

### Docker Compose

The worker independently resolves a fixed public registry candidate. Classic Docker
config IDs, containerd image-index IDs and platform-manifest IDs are normalized to the
selected platform's content before comparing them. Metadata or other-platform changes
alone are not software updates. Unresolvable installed identities become unknown.
Blob reads follow at most four redirects to exact Docker/GitHub CDN origins. Registry
bearer tokens are never forwarded to storage origins. Manifest and token redirects
remain disabled; unavailable optional version labels cannot fabricate availability.
The raw local store identity remains the execution fence and post-pull verification
uses that store's identity representation: config, image index and platform manifest
remain distinct, including when a manifest was reached through a multi-platform index. The host verifies
the exact container, installed image identity, repository and Compose project/service.
It pulls the approved immutable digest, verifies the platform image ID, then changes
one unambiguous literal `image:` line in the configured source. Symlinked sources,
interpolated/ambiguous image declarations and concurrent source edits fail closed.
Resolved Compose configuration must differ only in that one service's image.

The selected service is recreated with `--no-deps --no-build --pull never`. A stopped
container stays stopped; a running service is awaited as running/healthy using
[Compose's lifecycle options](https://docs.docker.com/reference/cli/docker/compose/up/).
Volumes are retained. Automatic execution rechecks actual installed/pulled versions.
For LinuxServer images the worker understands package revisions such as
`v0.25.34-ls46`. When a versioned tag resolves to the exact same manifest as
`latest`, the Compose edit records a version and digest. Otherwise it can retain
the channel and digest. An explicit `latest` discovery channel continues to find
new releases even after a versioned pin has been written.

Replacing a network/PID/IPC namespace provider also requires rebinding its existing
consumers. The driver's explicit `namespaceDependents` must exactly match the
transitive Compose dependency set. A bounded metadata-only host scan rejects other
containers referencing the selected namespaces. Missing providers, unexpected
consumers, unsupported states and changed images/mounts fail before stopping anything.
After the pull, the full observed dependency plan is checked again before mutation.
Running consumers stop in reverse dependency order and are recreated provider-first
with their existing images and data; previously stopped consumers remain stopped.
Final checks cover image identity, mounts, state, health and current namespace IDs.
Optional deployment-owned `healthChecks` run before a running service is changed and
again after recovery, without exposing their output. They can verify paths such as
internal DNS and proxy connectivity that Docker's own health check does not cover.

Within a confirmed host batch, eligible consumers update before their provider.
Across separate requests, a queued or running provider blocks new updates to
its namespace consumers. For example, wait for Gluetun to finish before
confirming a separate GOST update. Automatic checks defer those consumers
without spending an installation attempt. A missing inventory ID at dispatch
stops the job before it contacts the host. Refresh Software and review the new
observation instead of reusing approval for the old container.
Verified recreation receipts remap retained inventory IDs without losing those
consumers' installed versions. A failed dependency recovery or functional probe does
not report success, and remaining items on that host are not started. There is no
automatic rollback of application data or promise that partial failure leaves all
services running; the run records the stage requiring inspection.

The installer persists the pin in the configured Compose file. For the two
managed projects on Main, the [publication queue](stack-publication.md)
publishes verified pins separately. For other projects, carry the updated
pin into configuration management before the next deployment.
Inspect a failed run before deciding on recovery. The application may have
migrated persistent data. PBS remains the backup system.

Projects with runtime secret delivery may configure the Compose project's optional
`environment` with a deployment-owned `command` argument array and an explicit
`variables` name allowlist. The absolute command runs once on the target, under
the target's execution identity, and must return a JSON object. It may call the
project's existing secret-delivery entry point; Homelab does not install a helper
or depend on a particular secret manager. Its recipe is part of the target
fingerprint, so changing it invalidates automatic policy consent.

Only the named string values are passed to the Compose subprocesses, not image
pull/inspect commands. Values stay in target process memory: no `.env` file,
worker response, log or database copy is created. JSON is bounded to 64 KiB, each
value to 16 KiB, with a 30-second delivery deadline. Missing or malformed values
fail before pulling an image or editing Compose. Process/CLI control variables
such as `PATH`, `DOCKER_HOST`, `COMPOSE_FILE` and `LD_PRELOAD` cannot be selected.
When this source is configured, implicit `.env` loading is disabled; supply all
required interpolation inputs through the explicit source. Without this option,
the existing Compose environment behavior is unchanged.

### APT

For PostgreSQL, inventory also checks the versioned server packages in the host's
configured APT repositories. A cluster with a newer stable major gets a separate
manual migration entry. This entry has no install action. A stopped cluster
retained with manual startup after a migration is excluded.

Installed and repository candidate versions are checked again on the target. APT
resolves dependencies; removals, downgrades and changes to held packages are refused.
A plan that would replace a package whose installed version contains `+local` is
refused as well, because the replacement would drop the local patch. Sentinel's NUT
packages are such a build: `deploy/nut/` holds the recipe, an APT pin on Sentinel
keeps them above every repository version, and the `nut` native application entry in
Sentinel's inventory shows when networkupstools/nut publishes a newer release. That
entry has no install action; a new release is built and installed by hand. A newer
Debian revision of the same release, which the pin hides from APT, is listed per
package as a "manual rebuild" entry without an install action.
A package that only dpkg knows, installed from a file that no APT source lists, is left
out of the APT list: APT never offers it a newer version, so it would show as current
forever. Such a program is followed as a native application instead, as Code Server is
on Main.
Each APT host refreshes its package lists on every run of `apt-daily.timer`, which runs
every four hours: the host tool installs `/etc/apt/apt.conf.d/52homelab-package-lists`
and a drop-in for the timer. The hourly check therefore sees a published package within
about four hours instead of up to a day later.
Ubuntu rolls some updates out in phases, to a growing share of the machines. APT names
such a version as the candidate everywhere and installs it only where the rollout has
arrived, so the inventory lists it as an update only once APT's own upgrade plan for
the host includes it.
A refresh that cannot fetch every index fails and leaves the record of the last
successful refresh as it was, so lists that stay old are reported as stale.
The same file turns the distribution's unattended upgrades off. The dashboard is the
only installer, so a package that waits for review is not installed behind it.
Automatic plans require review for new dependencies, unknown version changes and
major upgrades. An installed Proxmox kernel series can pull its next signed image
from the same trusted Proxmox repository when the metapackage depends on that
exact image and the previous signed image is installed. Proxmox names the unsigned
image of the same ABI as the one alternative to the signed image; APT takes the signed
one, so that dependency counts as exact, and any other alternative still needs review. APT keeps the new image
marked as a dependency. Raspberry Pi kernel updates can replace installed
versioned base, image, header and build packages within the same kernel major.
Each replacement must match its installed predecessor's architecture and come
from the same Linux build in the trusted Raspberry Pi archive. A Debian kernel
metapackage can pull the signed image of its next ABI in the same series when it
depends on that exact image and the image it named before is installed. Ubuntu's
generic metapackages can pull the image, modules and headers of the next ABI of
the same upstream version when each replaces the installed package of the previous
ABI. Both must come from the distribution's own trusted indexes. The planner and
installer both exclude optional recommendations. Later date-based package releases,
also across a new year, and numeric packaging revisions of a stable release can update
automatically. A change of distribution series requires review.
An automatic APT plan that discovers an unapproved dependency before installation
is cancelled with a manual-review reason. Software inventory marks that candidate
for review, and remaining candidates can proceed. The same candidate is not retried
on every scan; it gets one more attempt only when a release changes the planner so that
it may admit more. Because the host tool plans each APT transaction, an automatic pass
queues the host tool's own update first, and a host's packages wait while that update
is queued or running. Its completion starts another pass soon, so the packages are
planned by the new tool. Failures after installation starts are still reported as failures.
Exact planned versions are passed to APT, existing
conffiles are retained and no autoremove,
distribution upgrade or reboot is performed. PVE and PBS have a separate
[opt-in kernel cleanup timer](maintenance.md#proxmox-kernels).
A reboot-required flag produces a
notification, not a host restart. Docker/native updates retain the host's observed
restart flag but do not emit an OS-restart notification for an unrelated application
update. Package scripts may restart their own services.
For this APT invocation, `NEEDRESTART_MODE=l` keeps the installation and service
restart phases separate. After a verified APT or native update, the worker compares
the Linux reports collected before and after installation on the same boot. It
records newly affected service instances in the update receipt and processes
them when the parent job finishes. Restart authority, live identity and health are
checked for each affected service. Whole hosts require a separate operator action.
The repository metadata refresh remains the host's existing APT responsibility.

Docker's package restarts Docker when it is upgraded. On Main the dashboard, its
worker and Mira restart with Docker, which ended the worker's own installation job.
`/usr/sbin/policy-rc.d` on Main refuses that one restart during an upgrade. Docker
keeps running, the next restart check reports it, and the restart runs from Proxmox
like any other restart of Main's runtime, after the worker has finished its jobs.

### Native software

On the Homelab profile, software updates on either DNS node reserve both
nodes' update and host keys. This includes host batches, individual installs
and automatic work. Before replacing an active AdGuard Home binary, the host
runs its locally registered peer DNS probe before the download and again
before switching the file. Both probes must use the same policy commands and
the local service invocation must match. Install the local service policy on
both resolvers. Before replacement, the job distinguishes a missing or invalid
policy, a failed peer check, and a change to the local service or its checks.
If the local instance changed, inspect its restart history and the policy
before retrying. After activation the resolver must pass the DNS probe and
the existing web health check. A failed check can leave the new file installed.
Keep the working resolver online until the other one is healthy.

An automatic Node Exporter install checks the listener and invocation before
and after download. Missing evidence, a changed invocation or an active
client stops replacement. Explicit installations retain their own approval.
Package scripts and updates that directly activate other applications can
still interrupt those applications. An idle check for a maintenance follow-up
does not cover the installer itself.

Native binary recipes allow up to 1 GiB for both installed and downloaded
executables across all providers, 512 MiB for compressed archives, and 4 GiB for
tar archive traversal. These bounds leave growth margin above Alloy's amd64
binary, which already exceeds 512 MiB. Oversized executables are rejected before
replacement with an actionable progress message; digest, ownership and exact-version
checks remain mandatory.

A recipe's `binary` is either a regular file, which an update replaces in place, or a
stable path that links to the installed version beside it, such as
`/usr/local/libexec/homelab-logging/alloy` -> `alloy-1.22.0`. Alloy, Loki, Traefik on
edge and the smartctl exporter use a stable path, and their units and validators name
only that path. For these the installer writes the new version next to the old one as
`<name>-<version>`, switches the link in one step and restarts the service. If the new
version does not report the expected version or the service does not come back, the
link is switched back, the service is restarted on the old version and the new file is
removed. After a successful update the replaced version stays in the directory and
older ones are removed, leaving two versions. To roll back, verify the retained
binary's reported version and checksum, switch the stable link back to it,
restart that service and check its health. A filename alone does not prove
which version the binary contains.

CrowdSec and its command line tool `cscli` on edge come from one release and share one
database, so an update of either installs both. Each gets its new versioned file and its
link, CrowdSec is restarted once, and `cscli` must then sign in to it. If a link cannot
be switched, the service does not come back, a program does not report the new version
or `cscli` cannot sign in, both links are switched back, the new files are removed and
CrowdSec is restarted on the pair it had. A program that is still a regular file, as
after an installation by hand, first becomes a link to a versioned name of that same
file, so that it has a version to return to. A downgrade, a prerelease and a request for
the version already installed are refused, and so is an update that would take the other
program of the pair back to an older release.

While the pair is being switched, the file `.homelab-update-unfinished` beside the
programs names the version each had. It is removed when `cscli` has signed in, or when
both programs are back and CrowdSec was restarted on them. An update that is cut short in
between, for example by a restart of edge, leaves it there. The next update of either program, and the setup under
**Incidents → Security**, then first return both programs to the versions it names and
restart CrowdSec if it runs. Until then the setup list on that page shows the update as
cut short.

A native driver supplies `kind: "native"`, `item`, `release`, `recipe` and an
absolute `health` command. The host tool verifies the version before and
after installation. Qualify each installer, service owner and health check
before enabling manual, bulk or opt-in automatic work. Use a supported
adapter for appliance firmware, HAOS and application extensions.

```json
{
    "kind": "native",
    "item": "application:adguard-home",
    "release": "adguard-home",
    "recipe": {
        "application": "adguard-home",
        "binary": "/opt/AdGuardHome/AdGuardHome",
        "service": "AdGuardHome.service"
    },
    "health": [
        "/usr/bin/curl",
        "--fail",
        "--silent",
        "--max-time",
        "10",
        "http://127.0.0.1:3000/"
    ]
}
```

- **AdGuard Home:** downloads the exact official amd64/arm64 archive and its SHA-256
  checksum. It extracts no archive paths, stages and checks one binary, then replaces
  only the existing executable with ownership/mode preserved. Special mode bits and
  extended attributes (including capabilities, ACLs and security labels) are rejected
  before replacement, including metadata changes during preparation. Such installations
  need a separately qualified recipe; required metadata is never silently discarded. Configuration and data
  stay untouched. Temporary staging is removed even on failure. Only a previously
  running service is restarted; an inactive service remains inactive. The worker allows up to
  60 seconds each for local DNS and the web health check after a restart.
  Retrying a probe does not repeat the installation.
- **Nextcloud:** `recipe` contains `application: "nextcloud"`, installation `directory`,
  absolute `php` executable and service `user`.
  Nextcloud publishes a release on GitHub and then rolls it out gradually: its update
  server offers the release to more servers over time. Only what that server offers
  this installation can be installed. The host asks it on every software inventory
  exactly as an update does, with the installed version and build from `version.php`
  and the PHP version of the recipe's `php`, and reports the answer. That offered
  version is the available update. The release checker still names the newest
  published release, preferring the installed major's latest stable point release
  before proposing the next major; its cache is specific to the installed version, and
  missing release series in the bounded official catalog are unknown, never a guessed
  jump. A newer published release that the server does not offer this server yet shows
  as **Waiting for Nextcloud's rollout** with that version; it is not counted as
  available, cannot be installed from the dashboard and is not admitted automatically,
  and it becomes available on the first inventory after the server offers it. When the
  host cannot ask the server, or the server's answer has no updater release, official
  archive or signature, a newer published release stays **Not checked** instead of
  available, and the update action names the reason. The host tool that asks has to be
  updated to this release first; until then the entry is **Not checked** as well.
  Backup preparation and both installers lock the same Nextcloud directory.
  The lock covers installation through the final health check. During a
  snapshot the saved pause blocks both installers even after preparation
  exits. Wait for the backup to finish and verify recovery before retrying.
  See [isolated recovery](host-recovery.md#recovering-nextcloud-in-isolation).
  Before mutation the core installer checks that the updater's help advertises `--url`,
  `--signature`, `--no-backup` and `--no-interaction`, as well as status, core
  integrity and absence of unfinished updater state. The official stable update feed
  must offer the exact approved version for this installation/PHP combination, with
  its signature and canonical release archive. It invokes the installed updater with
  that pinned URL/signature, never `--no-verify` or `--ignore-state`. Unsupported
  candidate hops, missing updater options and modified core files fail before installation.
  Each refusal names its reason in the job: the server does not offer the version yet,
  its answer could not be verified, Nextcloud needs recovery (maintenance mode, a
  pending database upgrade or unfinished updater state), modified core files, an
  updater without the exact-release options, a changed or unreadable installed version,
  or a version that needs review. A refusal because the server does not offer the
  version yet changes nothing and does not use up the automatic attempt: the version is
  admitted again once the server offers it, at most 24 further times. Every other
  failure ends the automatic attempt for that version and notifies the operator. Nextcloud's own
  updater preserves installed third-party apps and configuration and performs its database upgrade;
  Homelab verifies both resulting version and completed maintenance/database state.
  The invocation uses `--no-backup`: a current, tested PBS backup is a prerequisite to
  activation, not a second unmanaged local backup. No automatic rollback of migrated
  application data is attempted. Vendor updater logs/recovery state are not deleted.
  Its writable-tree check also covers custom `config/*.config.php` files. Keep
  protected deployment configuration outside the replaceable application tree;
  small PHP loaders in that tree may include those root-owned files without copying
  their secrets or making the originals writable. This is an explicitly reviewed
  host preparation, not an installer action: preserve ownership, permissions and
  contents, verify unchanged effective configuration and health, and do not bypass
  the vendor's checks or automatically chmod configuration files.
- **Nextcloud apps:** one target, item `application:nextcloud-app:*` with release
  `nextcloud-app`, covers every enabled app that Nextcloud does not ship, such as Notes,
  Nextcloud Office and OpenID Connect. Its `recipe` is Nextcloud's, with
  `application: "nextcloud-app"`. Nextcloud's app store offers each app the release
  that suits this installation, and Nextcloud checks the app's signature when it
  installs one. The Nextcloud console cannot run as `www-data` inside the software
  inventory's sandbox, so `homelab-nextcloud-apps.timer` runs
  `homelab-host nextcloud-apps` as `www-data` every hour. That check runs
  `occ app:list --shipped=false` and `occ app:update --showonly` and writes the answer to
  `/var/lib/homelab-nextcloud-apps/apps.json`. The inventory reports each app from that
  file as an item of its own, `application:nextcloud-app:<app>`, named as the app names
  itself. An answer older than three hours is not reported, and the inventory counts as
  incomplete. The app store's offer stands the way APT's candidate does, so the worker
  does not look the release up elsewhere. Installing checks that the app still has the
  approved installed version and that the app store still offers exactly the approved
  release, runs `occ app:update <app>` as the recipe's `user`, verifies the new version
  and runs the hourly check again. Automatic updates stay within the app's major
  version. The Nextcloud backup stops the timer while it runs, as it does Nextcloud's
  own background jobs.

For stopped services, successful installation means the on-disk version was verified;
online health is checked only for running services. A failed restart or health check
is a failed job, never a successful receipt. Third-party updater recovery state may
remain after a failed operation and requires operator inspection.

Additional qualified recipes cover AdGuard Home Sync, Node/SMART/Blackbox exporters,
Alertmanager, Loki, Alloy, Traefik, CrowdSec with cscli and the VictoriaMetrics
server/vmalert/vmbackup binaries. Official release metadata must identify the exact stable asset and its
SHA-256 digest; supported checksum-file fallbacks are provider-owned. Archives are
bounded and only the selected executable is read. Service state, ownership and mode
are preserved, with concurrent version/metadata changes rejected before replacement.
The VMBackup recipe verifies the CLI binary without starting a backup.

PVE Exporter's virtual environment follows `deploy/monitoring/pve-exporter/requirements.txt`.
pip-compile writes it from `requirements.in`, pinning the exporter, every package it
needs and pip itself, each with its hashes. Dependabot keeps the lock current. The
entry's version is the exporter's version, followed after `+` by the start of a SHA-256
over every package in the environment, so a dependency update shows as an update of
the same exporter release.

The worker reads the lock from its own release, and the host tool installs the lock from
its own. Installing:

1. refuses when the host tool's lock is not the one offered, so update the host tool on
   monitor first;
2. has pip install every pinned package, checking each file against the lock's hashes;
3. removes packages the lock no longer has;
4. runs `pip check` and restarts a running exporter.

The recipe does not change application credentials or identity.

Code Server on Main comes from its vendor's Debian package, which no APT repository
publishes. Its inventory entry reads the version from
`/usr/lib/code-server/package.json`, because running `code-server --version` writes a
default configuration into the caller's home. The recipe (`application` and `package`
`code-server`, `service: "code-server.service"`) downloads
`code-server_VERSION_ARCH.deb` from coder/code-server's GitHub release, checks it
against the SHA-256 GitHub records for that asset and against its own package, version
and architecture fields, and installs it with APT, which removes nothing. Only a
running service is restarted, and the update then waits for `/healthz`.

Sentinel, a Raspberry Pi 4, keeps its bootloader in an EEPROM on the board. The
`rpi-eeprom` APT package ships newer images. Its boot-time service runs
`rpi-eeprom-update -s -a`, which skips the default release's images, so the bootloader
has its own entry, **Bootloader EEPROM**, named by the day each image was built:

- The host reads the installed and newest images from `rpi-eeprom-update -j`. The newest
  image comes from the host's APT package, so the worker takes the host's candidate the
  way it takes APT updates.
- Installing runs `rpi-eeprom-update -A bootloader`, which stages the image in the boot
  partition. The recipe checks that the staged image is the offered one, then requests a
  restart through `/var/run/reboot-required`. The board flashes the image at that
  restart.
- The entry counts a staged image as installed while the restart is pending, the way APT
  counts a new kernel. After the restart it reads the flashed bootloader again.
- The entry is installed only by hand, since it needs a restart of Sentinel.

### Separate toolchains

Bun, Node.js and GitHub CLI appear under the host selector's **Host · Toolchains**
option, reusing the software table and policy list with their own manual actions and
opt-in patch/minor policies. Ordinary bulk update plans exclude runtime entries.
New policies remain off until the operator confirms them.

Runtime recipes install a verified official version beside existing versions, then
change only explicitly configured shared entrypoints and the inventory's runtime
path. Node's complete distribution preserves npm/npx. GitHub CLI preserves the
existing credential-loading wrapper and replaces only its exact runtime reference.
Existing project paths, lockfiles, engine pins, editor processes and preview services
remain unchanged. Old version directories are deliberately retained because pinned
projects may still use them; package archives, staging and caches are temporary.
An unrelated pre-existing destination or changed shared entrypoint fails closed.
Failed activation restores only references still owned by that attempt; it does not
remove a version that another project may already have selected.

### Restart observations and completion freshness

Every minute the configured host maintenance check also records the restart
requirement for its Updates source. A source with an update target and no host
maintenance recipe gets one `updates.restart.<source>` check on its existing
SSH connection. A source with only a publisher receives its restart observation
with the publisher's inventory. Linux probes read `/var/run/reboot-required`.
An unreadable flag, failed connection, ambiguous source-to-host mapping or
observation older than three minutes displays **Restart unknown**. A present
flag gives **Restart required**. An absent flag gives **No restart required**.
This reflects the reporting mechanism on that host. Distributions without a
reliable reboot flag need their own qualified detector.

Successful installers immediately persist the exact installed version and restart
observation. The receipt also advances a publication watermark so a report collected
before installation cannot restore the old available-update row when delivered late.
Release resolution compares the complete captured report before publishing its result.
The shared worker activity refreshes update queries on terminal update jobs, including
when the operator has navigated away from the update page.

Compose replacements preserve the existing POSIX access ACL, owner and mode rather
than rejecting normal workspace ACLs or silently dropping them. Special modes and
other security attributes remain unqualified and are rejected; concurrent metadata
or content changes fail before replacement.

Vendor references: [AdGuard Home updates](https://github.com/AdguardTeam/AdGuardHome/wiki/Getting-Started#update) and
[Nextcloud signed updater](https://docs.nextcloud.com/server/latest/admin_manual/maintenance/update.html).

## Host configuration

The Configuration section of the Updates page shows how each host's scripts, units and
configuration differ from the release its host tool was built from. The worker job
`configuration.inspect` runs `homelab-host host-files` on every host that has an APT
connection, hourly and from the Check button, and keeps the answer per host. A host that
does not answer keeps its last report and shows the failed check beside it.
Overview counts the hosts that need attention, with the same statuses, and links here. While
a host's check has failed or never run, Overview reports configuration status as incomplete
instead of clear.

| Status                   | Meaning                                                                        | Action                                                                                  |
| ------------------------ | ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- |
| Configuration outdated   | Files differ from the release, retired files remain, or a unit is not enabled. | Apply                                                                                   |
| Configuration missing    | A file of the release does not exist on the host yet.                          | Apply, or approve it if it is guarded                                                   |
| Manual approval required | A guarded file (firewall, SSH, sudo, database access) differs.                 | Approve and install, one file at a time; Restore previous puts the earlier content back |
| Service restart required | A unit still runs with the files of an earlier release.                        | Restart                                                                                 |
| Retired account          | An account no release uses still exists.                                       | Remove account, which also removes its home directory                                   |

Upgrade the host tool before enabling configuration changes and refresh the
report. The dashboard shows the reporting tool version and the number of
managed files. The catalog digest binds that version, host, file paths, modes, groups, contents, rollout
rules and retired file paths. The dashboard builds its expected digests
from the same repository inventory without embedding the files themselves. It does not cover all machine settings or
prove that a service is healthy. A different dashboard version is visible
even when the tool reports no local differences.

Confirmation includes the exact check timestamp. A replacement report requires
a new review. The worker checks the catalog again before dispatch and the host
refuses a different catalog. A missing digest blocks changes until a fresh
report from a compatible host tool arrives.

Every action is `ops_updates_configurationRequest`. It is available only to a browser
session with recent step-up verification, never to automation or Mira. It accepts only
what the host's last successful report from the last two hours lists, queues the
integration job `configuration.apply.<source>` and is recorded as
`configuration.requested`. The worker runs `homelab-host host-files-action` with the
action on standard input, refuses a confirmation that waited more than five minutes in
the queue, and reads the host's configuration again afterwards. A failure the host can
explain is shown as the job's message.

A host whose restart plan names lock connections, as the two DNS servers do, shares a
critical service. Its change job holds the queue locks of those hosts too, so two such
hosts never change at the same time and never while the other one restarts or installs
an update. The other host must also have a successful configuration check from the last
two hours before the change is accepted, and must answer a new check immediately before
the change runs; otherwise nothing is changed.

A unit that has a restart plan on the host, such as AdGuard Home, is restarted the way
that plan says: systemd first reads the changed files, then the host runs the plan's
check before the restart (for AdGuard Home, that the other DNS server answers) and its
health check afterwards, and the restart is recorded as one made under Maintenance. A
unit the worker depends on and that Proxmox restarts, such as PgBouncer or PostgreSQL,
goes the same way as a confirmation under Restarts once systemd has read the files: jobs
pause, and Proxmox restarts the unit and checks its health once running jobs have
finished. Worker activity shows the result. The hourly check applies the
[automatic restart rules](maintenance.md#explicit-restart-authority) once per
waiting instance. Only the dashboard worker can take this Proxmox path without
operator confirmation. Database services stay pending for review. A unit whose plan has
neither the worker nor Proxmox restart it stays listed and is never restarted from here:
the request is refused with the plan's reason. sudo matches the arguments of a command
exactly, so `homelab-host host-files` in the rules allows only the report without
arguments.

The updater account needs `homelab-host host-files` and `homelab-host host-files-action`
in `/etc/sudoers.d/homelab-updater-rust`. That file is guarded, so after the host tool
that contains this change is installed, apply it once on each host as root:
`homelab-host host-files --apply-guarded /etc/sudoers.d/homelab-updater-rust`. Until
then the host shows a failed check.

## Acceptance before activation

Use `bun run dev` to review five synthetic sources. A is current, B is unknown,
C offers a normal update, D offers a security update and E has no report.
The preview supplies observations only. It has no configured installation
targets. Qualify installation and failure recovery separately on a
disposable host.

Production qualification is separate: inventory every enabled source, verify retained
Loki aliases, review each update recipe, check strict SSH trust and actual Compose
layout, test an explicitly approved low-risk target and verify its health/receipt. Keep
automatic policies off until that succeeds and the operator opts in per target. This
branch does not provision keys, activate production update policies or update hosts.

Preparation waits for the worker's terminal job status rather than applying a separate browser timeout; closing the dialog cancels that wait. A failed APT observation invalidates only that host's resolved report, records an error notification without private SSH output, and leaves healthy hosts eligible. Cancellation still stops the entire check.

For large inventories, public release lookups finish before live APT observations begin. Up to eight read-only host observations run concurrently, keeping the maximum 100 configured APT targets within the five-minute admission freshness window. The worker deadline includes the source lookup and bounded host-observation budgets.

Preparation accepts either `updates:refresh` or `updates:apply`, together with `jobs:run`, preserving the existing minimally scoped automation contract. If a source report changes before its fenced result is committed, preparation fails explicitly and retains the follow-up check; the dialog cannot treat that superseded result as a completed plan. Automatic admission reloads policies after checking and locks/revalidates each policy when enqueuing, so a concurrent disable cannot create new installers from stale consent.

### Authenticated release checks and bounded native downloads

The worker optionally reads `HOMELAB_DASHBOARD_GITHUB_TOKEN_FILE` from a protected,
read-only secret file. Deliver it from the existing secrets manager to worker-only
RAM, preserve delivery at boot, and do not put a token in Compose, Git, logs or the
web service. A public-release read credential is sufficient. The shared checker
sends it only to GitHub's HTTPS release API and rejects redirects. Successful JSON
responses are cached for ten minutes across jobs; provider reset/retry headers cause
bounded backoff instead of repeated failed calls. GitHub credentials never authenticate other providers.

Every native installation path receives the optional credential over SSH stdin;
it is never included in process arguments, receipts or host files. Native download
code uses it only for the official GitHub API and refuses authenticated redirects.
Large binary archives and selected executables are streamed through private staging
files on the installation filesystem, including atomic replacement. Archive, digest,
size, ELF, version, ownership and concurrent-change checks remain mandatory. All
staging files are removed on ordinary success or failure.

Deployment image references should retain both version and immutable digest, for
example `ghcr.io/example/app:1.2.3@sha256:...`. A digest-only reference without an
explicit tracking channel defaults to `latest`; repositories publishing only version
tags have no such channel and therefore cannot be checked that way.

GitHub Container Registry checks read up to 20 pages of 1,000 tags each,
including per-commit builds. The worker needs the last page before choosing
the highest matching version. An incomplete listing fails the check. Keep
the installed digest and investigate the registry response in that case.

Docker Hub checks optionally read `HOMELAB_DASHBOARD_DOCKER_HUB_CREDENTIAL_FILE`, a
worker-only JSON file with `username` and `token`. Existing Doppler values can feed
this file without creating another account or credential. The token authenticates
only HTTPS GET requests to `auth.docker.io/token` with the fixed registry service
and an exact repository `pull` scope; redirects are forbidden. Registry bearer tokens
continue to be scoped per repository and never follow blob redirects. Successful
public registry and tag metadata is cached for ten minutes, bounded by 128 entries
and 8 MB per worker; pull-token caching respects its shorter expiry. HTTP 429 pauses
that provider according to Retry-After (bounded to six hours). Authentication raises
applicable account quotas; it does not remove Docker's limits or abuse protection.

## Maintenance progress and release reporting

Run details show elapsed time, the latest code-owned progress message and its timestamp,
separately from live worker ownership. No progress percentage or stuck diagnosis is
inferred from quiet native installers. Verified per-item receipts remain visible after
a partially failed batch; unverified changes are not reported as completed. Receipts
distinguish checked health, skipped health probes, previously stopped applications and
remaining host restart requirements.

The Updates page also exposes explicitly reviewed host/service restart controls and
read-only Homelab release evidence. See [maintenance operations](maintenance.md) for
configuration, authority, migration and rollout qualification.
