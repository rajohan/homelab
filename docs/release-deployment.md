# Release deployment

The release panel defaults to the latest stable release. A recently verified human with `updates:apply` and `jobs:run` confirms the exact prepared version. Preparation is a read-only job. Deployment is a separate durable operation so replacement never consumes a job lane or depends on the worker staying alive.

This is opt-in. Initial installation must deploy the new schema and deployment-capable worker and Mira together. Leave `HOMELAB_DASHBOARD_DEPLOYMENT_TARGETS` unset until the host recipe has been qualified. Automatic deployment is not enabled by this setting. Authentication remains an independent service and can optionally join the same release operation through its own host recipe.

## Manually testing a pre-release

For the **first 1.x to 2.0 switch**, follow the coordinated installation and database
procedure below even if the first build is a release candidate. The old dashboard
and host tools cannot select or validate a preview. Stage the matching
[Linux host tools](rust-backend.md#installing-the-host-tool) on the deployment hosts first. Never
point an older application at a database that a preview has migrated.

1. In **Updates → Releases**, refresh the stable release. The version picker
   appears when the ten most recent GitHub releases include a published
   [preview](releases.md#choosing-a-preview) newer than stable.
2. Choose an exact tag. The worker loads the tagged release and verifies the
   same manifests and build evidence used for stable. This replaces one shared
   preview observation. If another tab checks a different preview, refresh
   the original selection before proceeding. **Download app** uses only the
   selected version's verified Windows installer.
3. For a configured target, open **Deploy pre-release**. Check the exact
   version, deployment target, Linux host names and Home Assistant programs.
   The same confirmation covers only the listed tools. If no tools are listed,
   the confirmation covers services alone. The Windows installer is separate.
   Preparation and the last check before submission use the exact tag, build
   attempt, service manifests and both archive hashes. A missing or changed
   package blocks a deployment that needs it.
4. Follow **Tools queued** or **Installing tools** in Releases. **View tools
   job** opens the individual steps. After the configured services are
   verified, one worker checks all destinations, installs the Linux tools
   first and uses the updated hypervisor to install the two guest programs.
   A tool already at the confirmed version is checked and skipped. Check
   **Updates → Configuration** for guarded files and pending restarts.
5. To return to stable, select **Stable** and deploy a verified version newer
   than the installed preview. The final `2.0.0` follows every `2.0.0-rc.N`.
   An older stable build requires the recovery procedure, including database
   recovery if migration started.

Selection lasts only for the open release panel. It does not change the
deployment policy, paired computer feed or host update channel. Automatic
deployment requires both the installed and proposed versions to be stable.

### First upgrade from alpha.3

Alpha.3 cannot confirm a combined installation. Before the next service
deployment, follow the [host tool procedure](rust-backend.md#installing-the-host-tool)
on Main and Edge to install the verified build with the
[history correction](https://github.com/rajohan/homelab/pull/872). Keep the
existing journals in place. Complete the manual upgrade of the remaining
Linux hosts and the two guest programs, then verify the installed versions.
Use the combined confirmation on a subsequent preview once the dashboard,
worker and destination tools all support it. A previous service confirmation
never creates a tools job.

### Incomplete pre-release installation

The tools job must start within 15 minutes of verified service completion and
within three hours of the original confirmation. It uses one attempt. A full
queue, expired confirmation or changed target may leave all tools untouched.
An interrupted job may have updated some targets. The **Incomplete** status
keeps the successful service result visible.

Read the last job result, check the actual installed versions, catalog and
pending file application on the affected hosts, then complete outstanding
work manually against the same verified archives. If a host reply was lost,
verify its state before issuing any command. Follow the ordinary recovery
procedure if the service deployment itself has no final receipt.

## Configuration

Pass the same nonsecret JSON array as `HOMELAB_DASHBOARD_DEPLOYMENT_TARGETS` to dashboard and worker. Each entry has:

```json
{
    "id": "main",
    "label": "Dashboard and Mira",
    "connection": "main",
    "project": "homelab",
    "directory": "/etc/homelab",
    "composeFile": "/etc/homelab/compose.yaml",
    "stateDirectory": "/var/lib/homelab-releases",
    "composeCommand": ["/etc/homelab/compose.sh"],
    "backupCommand": [
        "/etc/homelab/with-secrets.sh",
        "{runner}",
        "release-backup",
        "dashboard"
    ],
    "migrateCommand": ["/etc/homelab/migrate.sh", "{image}"],
    "mira": true,
    "services": [
        { "name": "dashboard", "app": "dashboard" },
        { "name": "worker", "app": "dashboard" },
        { "name": "mira", "app": "mira" }
    ],
    "units": [
        "homelab-dashboard.service",
        "homelab-worker.service",
        "homelab-mira.service"
    ]
}
```

Paths and commands are existing operator-owned deployment configuration, never shell text supplied by a browser or model. The example paths are placeholders, not installed helpers. Use the host's current secrets/Compose/migration entrypoints. The Compose command must accept `--project-name <project> config --format json`, resolve its own environment during preparation, and use exactly `composeFile`. The migration command must run the confirmed dashboard image with `--entrypoint homelab-db` and `dashboard adopt` against the same database, return nonzero on failure, and remove its one-off container. The host substitutes complete argument tokens. `{runner}` resolves to `/usr/local/libexec/homelab-host`. `{image}` and `{authImage}` select the confirmed dashboard and Auth images. The backup wrapper must expose `HOMELAB_DASHBOARD_DATABASE_URL` to `{runner} release-backup dashboard`; the helper translates its connection fields into separate libpq environment variables, never argv or the receipt. The host’s `pg_dump`/`pg_restore` must support the deployed PostgreSQL version. Standard TLS URL options are supported; unknown or repeated URL options are refused. The backup wrapper may supply `PGSSLROOTCERT` as a CA fallback when the URL does not specify `sslrootcert`; an explicit URL setting always wins. For PostgreSQL client 17 or newer and a certificate trusted by the host, set `PGSSLROOTCERT=system` in the operator-owned backup command while retaining `sslmode=verify-full` in the database URL. This uses the [system trust store](https://www.postgresql.org/docs/18/libpq-connect.html#LIBPQ-CONNECT-SSLROOTCERT) and still verifies the server hostname. It does not enable a TLS downgrade. Other ambient libpq/OpenSSL variables and provider credentials are not forwarded to `pg_dump`.

An optional private `environmentFile` is loaded by systemd for the runner, and may supply `DOPPLER_TOKEN` or `DOCKER_CONFIG`. It does not configure the preparation SSH process. An optional `browserConfigFile` identifies the existing browser-service JSON; configure its proxy service as `mira-browser-proxy` in `services`. Both browser images must have matching release-workflow evidence. The runtime image is updated by immutable Docker image ID after pull and OCI-label verification.

For a browser configuration containing public-network slots, also set `browserProxyUnits` to the existing units that own **only** the selected proxy containers (at most seven: six browser slots and optional local code). These units must be a proper subset of `units`; keep the browser host, dashboard and executor in the remaining units. For example, add `"browserProxyUnits": ["homelab-browser-proxies.service"]` and include that unit in `units`. Each configured slot must match one selected proxy service by its current immutable container and image IDs. Missing or ambiguous mappings are refused during preparation. Preparation allows active browser sessions; admission then waits for their cleanup. Submission and execution require unchanged isolated IPv4 network identities and the proxy as each slot's sole remaining peer.

For Main, `bun run check` compares the site with the browser overlays, release
services, startup units, health inventory and maintenance catalog. Capacity
changes require provisioning the matching networks and identities before a
normal release. The runner compares the resolved candidate attachments and
modes with the installed setup before stopping any service. A mismatch fails
as `browser_proxy_mapping`. This check cannot establish which peers are live.
Keep the independent Docker inspections at submission and activation.

After migration the runner starts and verifies only the proxy units, rewrites the saved `proxyId` and `proxyImageId` values using the verified replacements, and then starts the other units. It preserves the browser-host UUID, socket, network identities and other configuration. The proxy units must not start other selected services, and starting the remaining units must not recreate those proxies. Final verification checks the same IDs again. A failure after migration retains the deployment hold for operator recovery; it never reports successful browser activation with stale proxy IDs. Offline browser configurations without network slots need no proxy startup units.

Before switching to 2.0, finish or cancel pending deployments, drain restart
batches and verify rollback with the matching previous binaries. Earlier
dashboards may translate the code role for a 1.0.1 host. Do not send those
plans to the new host tool. Use a coordinated manual cutover, refresh the
publication and prepare a new plan with the 2.0 dashboard. Only the
`code-check` role, image manifest and matching workflow evidence are accepted.
Keep the previous artifacts for rollback. A stored restart step without the
original SSH port requires a fresh inspection. Remove the expired
[application log mappings](applications.md#application-log-configuration-before-20)
from both consumers before switching. Verify application inventory on the
previous version with the updated configuration first.

For Main code execution, add `localCodeConfigFile` alongside `browserConfigFile`, pointing at the same nonsecret JSON mounted through `HOMELAB_MIRA_LOCAL_CODE_FILE` in dashboard, Mira and the trusted host. Include its dedicated proxy as another `mira-browser-proxy` service and in the proxy-only units. The release's `code-check-image.json` must match the successful Publish release packages workflow's `code-check-manifest-<attempt>.json` artifact. Preparation refuses missing or changed evidence, reused browser/code slots and conflicting host identities. The host pulls the code image and checks its OCI labels before writing its immutable local image ID.

Both runtime files are backed up before changes. New local jobs wait while a deployment is pending; active jobs and pending cleanup must finish before replacement. Proxy identities are refreshed in both files before their consumers start. Pre-migration recovery restores both original configurations with verified replacement proxy IDs; later recovery verifies both backups. The release records the exact previous Main binding in `releasePreviousBinding`. The trusted code host carries forward only a matching existing control for the same owner, host and isolated network. Enabled and paused states are preserved; control versions advance, and existing queued approvals cannot authorize a different image. A different owner, host or network still requires explicit provisioning and consent. Browser-only and non-Mira deployments do not require a code image or configuration file.

For older installations, follow the [database prerequisites](operations.md#configuration-and-rollout) before moving to the current baseline. The last 1.x conversion must finish and both schema revisions must verify before deploying this image.

This recipe manages one complete dashboard/worker/Mira deployment sharing one database. Include every service and systemd unit that owns those containers, including `terminal-host` with `app: "dashboard"` when the [operator terminal](terminal.md) is deployed. Units must recreate their containers from the configured Compose file when started, and must not regenerate that file or apply database migrations implicitly. Without `composeSource`, the deployment updates image pins and changed environment names in that file. The dashboard image carries the repository's `deploy/compose*.yaml`. A name that the new release passes through from the environment (`NAME:` without a value) and the running release did not is added to the same service as `NAME: null`; a name the running release passed through and the new one does not is removed when the file also holds it without a value. Names with a value of their own, names the operator left out earlier, and everything else in the file stay as they are. Values still come from the secret store, so a new name does nothing until its value exists there. A running release from before the image carried these files gives no changes. A service whose sources have no `environment` mapping passes nothing through, and a mapping header may carry a comment. If either image cannot be read, the preparation fails before the image pins change and can be tried again. The resolved configuration must afterwards equal the expected one apart from exactly these names, and recovery restores the original file. Every selected service requires a Docker healthcheck. The source must use literal immutable image pins; aliases, interpolated images and local source overrides require separate qualification.

### A Compose file that follows the release

Set the optional `composeSource` to a site name to let each release carry the whole Compose file. The dashboard image holds `deploy/sites/<site>/compose.yaml`; Main's is `deploy/sites/main/compose.yaml` with `"composeSource": "main"`. The runner reads that file from the release's pulled dashboard image, puts the release's image reference in place of every `"{{image:ROLE}}"` entry (`dashboard`, `mira`, `mira-browser-proxy`), and installs the result as `composeFile`. Nothing of the installed file is kept, so a new service, network or environment name arrives with the release and a change made on the host is lost at the next deployment: change the file in the repository.

Before anything stops, the runner saves the filled-in file beside the journal and resolves it with the Compose command, which must read the file named in `HOMELAB_COMPOSE_CANDIDATE` in place of `composeFile` for `config` and refuse it for anything else (`homelab-host stack dashboard compose` does). Every service of the recipe must run the release's image there. A file that cannot be read, has an image entry the release lacks, or does not resolve with this host's environment fails the deployment as `compose_source` with everything still running. After the file is installed, its resolved configuration must equal the one resolved beforehand, and recovery restores the previous file.

Values that identify an account stay out of the repository: the file takes them from the environment, for example `${HOMELAB_MIRA_BROWSER_NETWORK_OWNER:?...}`, and the host supplies them from its secret store or from a root-only `.env` beside the Compose file. The environment names of a sourced file are those written in it; the name carry-over above applies only to recipes without `composeSource`. A name that the release newly passes through to a service in `deploy/compose*.yaml` must therefore be in the site's file for the same service as well. If it is not, the deployment fails as `compose_source_names` with everything still running, instead of starting the service without it.

A sourced file also carries the release recipe, in `HOMELAB_DASHBOARD_DEPLOYMENT_TARGETS`. A deployment runs with the recipe that was confirmed, and the dashboard finishes it with the recipe its Compose file gives it, so the two must be the same: a release whose file carries another recipe for this target, or none, fails as `release_recipe` with everything still running. Entries that are null do not count as a difference. To change a recipe, for example to add a service and its unit:

1. Change the recipe in the site's file and publish the release.
2. On the host, put the same recipe in the installed Compose file and in `/etc/homelab-updates/release-targets.json` (`homelab-backend release-host-config <connection>` prints the latter), install any new unit, and restart dashboard and worker.
3. Review the deployment policy, which never carries over to a changed recipe, and deploy the release. State and configuration files must be owned by the SSH execution user (normally root), without group/world write access. The state directory must already exist with mode `0700`. The account needs existing scoped authority for Docker, systemd and those paths. No new SSH identity or trust is created.

## Coordinated Auth deployment

Add an optional `auth` object to the dashboard recipe to update Auth first, followed by dashboard, worker and Mira under one confirmation. It has its own `id`, `label`, `connection`, project, paths, fixed commands, `services` and `units`, with the same validation as the main recipe. Its connection and ID must differ from the dashboard's. Set `mira: false`, include only services with `app: "auth"`, and omit browser fields. Use Auth's existing Compose and secret-loading entrypoints; no new SSH identity or network access is created.

The Auth backup command invokes `{runner} release-backup auth` with `HOMELAB_AUTH_DATABASE_URL`. Its migration command runs the confirmed `{authImage}` with `--entrypoint homelab-db` and `identity adopt` against that same database, using the scoped `DATABASE_URL` supplied by the host wrapper, then removes the one-off container. `{image}` remains the dashboard image. Auth has a separate private state directory, database backup, migration and health verification. Keep Auth's deployment independent of dashboard startup and availability.

Before the Auth host stops anything or takes its backup, the runner checks Auth's configuration with the release's pulled Auth image. For each Auth service it runs `homelab-auth check-config` with the environment and bind mounts that the Compose command resolved, without network, capabilities or a writable root file system, and removes the container. Values reach Docker through its environment, never its arguments. If Auth refuses a setting, the operation ends as a recovered failure with code `auth_configuration`: nothing is stopped, the dashboard host is untouched and queued work continues. The dashboard shows Auth's reason, which names the setting and what it must be, never its value. Correct the setting and prepare the release again. A check that cannot run ends the same way without a reason.

Preparation freezes both recipes, SSH authorities and host observations. The coordinator records a submission boundary and receipt for each host, so a lost SSH acknowledgement never resubmits either installation. Once Auth succeeds, its current containers are checked again before the dashboard host starts. The overall operation succeeds only after both hosts provide verified completion. If Auth fails, the dashboard host is untouched. If Auth succeeds but the dashboard host fails, the result reports the partial deployment; it does not claim to roll back Auth or its database. Each failed host uses its own recorded backup and operator recovery procedure.

Manual preparation also accepts Auth already healthy on the exact candidate image, verified against its release labels and image identity. It records that observation and skips Auth replacement; it never invents a migration receipt. This permits an intentional Main retry after a recovered partial failure, or when Auth was updated independently. Before Main starts, Auth is checked again against the approved image and schema; recreating the same healthy container is allowed. If that verification fails, the operation ends without starting Main and releases its queue hold. Prepare a new operation after checking Auth. Mixed, newer or same-version Auth images with different digests are refused.

The release overview also shows Mira's runtime status and the signed-in operator's paired Windows companions. Windows downloads use the verified release manifest; pairing and local access remain in Settings. Installing a Windows update remains a separate client action.

## Automatic deployment policy

Each target starts in **Manual**. In the release card, **Edit policy** can authorize stable patch releases or stable patch and minor releases during a daily 15–240 minute maintenance window. Saving or pausing a policy requires a recently verified human with `updates:configure`, `updates:apply` and `jobs:run`. The policy binds the current host recipe, SSH authority and server timezone. Configuration or timezone changes suspend automatic admission until the policy is saved again. Merely configuring a target never enables automatic deployment.

The release editor keeps the policy version and revision it opened with. The
version changes on a policy or pause edit. The revision identifies the current
recipe, connection and server time zone. A policy save needs both values from
the reviewed policy in the deployment overview. If either changes, reopen the
editor and review the new settings. The time zone shown is the one a save
would use.

With an Auth recipe, automatic admission also requires matching Auth database baseline fingerprints from the installed image and the verified publication. Missing legacy metadata or a schema change requires manual preparation and confirmation. The container workflow hashes each database's baseline SQL file together with its numbered migrations and publishes both identities with the tested images, so a release that adds a migration counts as a schema change.

The scheduled `homelab.automatic` check uses the existing network job lane every five minutes and respects ordinary queue and schedule pauses. User-started checks enforce the same policy and window. A policy can be paused independently, with a reason and optional resume time. Saving a changed scope preserves an existing pause. Times follow the server clock shown in the editor; a nonexistent start during the spring DST transition is skipped. Window duration is elapsed time from its scheduled start, including across midnight.

Automatic deployment requires every configured service to run an older stable version in the authorized range. Major releases, prereleases, equal versions and downgrades are never admitted. The official container publication includes a SHA-256 digest covering the dashboard baseline SQL file and all numbered dashboard migrations. Tested dashboard and Mira images carry the same `io.homelab.dashboard-schema` label. Automatic admission requires the candidate's verified publication identity to match the actual installed core images; Compose label overrides cannot supply this evidence. Missing or changed migration evidence requires manual deployment. This is a schema-compatibility gate, not a guarantee of application compatibility or automatic database rollback.

An admitted operation uses the same durable queue drain, backup, host execution and completion verification as manual deployment. Policy version and the original window are checked again under the queue lock immediately before submission. Pausing or changing a policy while it waits cancels it before replacement; work already submitted is allowed to finish. Cancelled candidates are not re-admitted during the same window. Failed, uncertain or previously successful automatic candidates are not silently retried. Recovery and any intentional retry use the existing manual controls. The thirty-minute drain limit is checked again when recording the first submission. A paired deployment that already started on Auth continues through Main and verification. Host execution remains bounded.

The initial release introducing this feature requires the ordinary qualified manual installation. Older releases lack the required migration evidence. Authentication remains independently runnable; when an Auth recipe is configured, the target's policy includes that recipe and requires its separate schema evidence. Without an Auth recipe, the policy only covers the configured dashboard/Mira services.

## Execution and recovery

1. **Deploy release** opens a single confirmation flow and automatically runs its read-only preparation job. The confirm button remains disabled until preparation succeeds. Closing the dialog never submits a deployment. Preparation verifies official publication evidence and observes the complete rendered Compose configuration, image references, containers and systemd invocations. Confirmation expires after five minutes. Preparations dated more than one minute ahead of the database clock are ineligible.
2. Admission atomically freezes new worker claims. Mira finishes admitted operations and acknowledges the exact deployment ID. Browser processes must finish cleanup. Existing queue pause settings are preserved. A waiting deployment can be cancelled; after submission it can only be inspected.
3. The coordinator waits at most thirty minutes for active work and revalidates publication before submission. Existing services may be unhealthy or stopped. A live Mira executor must acknowledge the drain, and live execution leases and outstanding local cleanup must clear. A stopped executor needs no acknowledgement. If the host reports Mira running without a heartbeat, **Stop Mira and recheck** fences new dispatches, checks for active work and stops only the reviewed executor container by ID. The dialog verifies the resulting host state and asks for a separate deployment confirmation. The host rechecks the frozen configuration, container and unit identities, acquires the deployment-directory lock, pulls exact digests and verifies version/revision/platform labels. Every replacement still has to start and pass its health check before the release succeeds. The dashboard, database and a deployment-capable worker remain necessary to initiate the dashboard workflow.
4. A systemd transient service owns the replacement independently of SSH and the replaced worker. On the Auth host it first checks Auth's configuration with the release's image. It then stops the selected units, writes a private PostgreSQL custom-format backup and reads the full archive with `pg_restore --exit-on-error --file=/dev/null <archive>`. A failed read, diagnostics or a 180-second timeout stops the release before migration. This check adds time while the writers are stopped. It does not exercise a database restore. After a successful read the runner preserves the original files, applies the confirmed Compose changes described above and checks the complete rendered configuration before migration.
5. After migration, it starts the units and checks exact image IDs, references and health. A durable host receipt allows the replacement worker to finish the operation and reopen the queue.
6. A successful deployment brings the hourly `updates.automatic` check forward to now. Targets with an automatic update policy, such as the host tool on each host, are then updated to the new release without waiting for the next hour. Each recorded install of the host tool makes the check due again, and a due check waits until no check and no install is queued or running. A round of installs therefore ends with one check, which finds the programs the host tool carries into Home Assistant. Targets without a policy, a paused schedule and major releases still wait for the Updates page.

At admission, the dashboard also records the last published container identities for
the approved service names. If a service has been recreated since that publication,
its verified release receipt can still advance Software inventory. A later host
report or a different container identity supersedes this fallback.

The host stores `intent.json`, `status.json`, `compose.before`, optional `browser.before` and `code.before`, and `database.dump` under `<stateDirectory>/<operation-id>`. The dashboard never exposes command output, expanded Compose secrets or backup contents. The only host text it shows is Auth's checked reason for a refused setting. A submission is never replayed after a lost acknowledgement. An interrupted runner or uncertain migration leaves the queue closed.

Failures before migration restore the original pins and only resume after verifying the previous services. If the stopped proxy units recreate their containers during this recovery, the runner starts and verifies the original proxy images first, refreshes only their saved container/image IDs, then starts the remaining services. A changed network, concurrent configuration edit or failed verification keeps recovery blocked. After migration starts, do not restore an old image alone. Stop the affected units, inspect the journal and backup, restore the correct database/configuration using the existing operator procedure, and verify the original services. Run the local verifier on the affected host with the recipe hash from the saved intent's `expected.targetHash` and the operation ID from `status.json`.

```text
/usr/local/libexec/homelab-host release-recover <target-hash> <operation-id> --database-restored
```

`--database-restored` is an explicit operator attestation, not an automatic database restore. It is required if migration may have started. Recovery refuses an active runner or configuration/images that differ from the recorded originals. Once verification succeeds, the coordinator records the recovered failure and allows queued work to continue. No web/API action can assert database recovery. If submission has no host journal, investigate the original SSH process and the operation's database record before operator recovery; do not resubmit that operation ID.

If restoring the original proxy images recreates their containers, restore the original browser configuration and refresh only its proxy container/image IDs from the verified original services. Start proxies first, then update the file, then start the browser host and remaining services. Recovery accepts these identity changes only when the network identities and every other browser setting match the original backup and the actual proxies match the original image IDs. A stale proxy ID or a different browser image, host UUID, socket or network keeps recovery blocked. The recovery verifier does not edit files or restore the database for the operator.

The runner has a thirty-minute systemd lifetime and an 8 GiB backup ceiling. Backups stream directly to the private file; ordinary command output remains limited to 2 MB. Each backup write checks that at least 1 GiB remains free on its filesystem. A size or space refusal stops the backup before migration and verifies recovery of the previous services. After a verified host deployment, the runner records its durable success receipt and removes its temporary database dump. Each new submission retries cleanup of completed deployments before checking free space. Journals and original configuration files remain available for reconciliation and replay detection. PBS provides the homelab’s retained backups. Admission requires 1 GiB free space and fewer than 100 unresolved entries or entries still holding recovery data. Failed and interrupted operations retain their recovery files for operator review.

When counting completed 0.x and 1.x deployments without a dump, the host
checks the package names used by that release's publisher. The request hash,
version, revision and every service's healthy pinned image must still match.
Submitting a release or removing a dump always requires the current image
rules. Keep all journal directories in place. Hosts running alpha.3 or earlier
that report `history_limit` need the corrected host tool on both deployment
targets before their next deployment.

## Manual verification

After an authorized deployment, confirm the durable receipt, service readiness,
installed image identities and affected product behavior. Use a development
installation when changing deployment recipes; builds do not establish backup,
migration or recovery behavior. The repository has no automated deployment test
harness. Follow the recovery procedure above for an interrupted live deployment.
