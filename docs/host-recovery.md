# Host setup and recovery

Start here to install the Linux tools or rebuild a host from its repository
files, separately held credentials and backups. This procedure must remain
available when Dashboard, Auth and the database are offline. See
[backup coverage](monitoring-operations.md#recovery-readiness) and
[restore checks](#verify-a-restored-host).

For the application images, see [release deployment](release-deployment.md).
For a new PC, follow [Windows setup](windows-setup.md).

## Installing the host tool

Stable releases and previews ship `homelab-host-VERSION-linux-ARCH.tar.gz` for
AMD64 and ARM64. Use these steps for first setup, for installations without
[combined confirmation](release-deployment.md#manually-testing-a-pre-release), or
when completing an interrupted installation after checking the target.

1. Download the archive for the exact release and destination architecture.
   Check its SHA-256 digest against the asset on the GitHub release **before**
   extracting it.
2. Extract into a staging directory and run `sha256sum -c SHA256SUMS` there.
   Verify that `./homelab-host --version` matches the full release version,
   including any preview suffix.
3. Install the binary as `/usr/local/libexec/homelab-host` (root, 0755).
   The command runs on demand. No service needs to restart.

The archive also contains the static `homelab-core-restart` observer for the
Home Assistant Core container and the static `homelab-certificate-receive`
and [`homelab-ssh-access`](terminal.md#activate-paired-access-on-a-target)
for its SSH app. The `native-host` Docker target exports the same four
executables for local builds. The paired access receiver has a separate
activation step. A host can read its matching preview archive to
identify its Home Assistant programs. A manual **Deploy pre-release**
confirmation can cover the observer and certificate receiver when the dialog lists them. The
hypervisor checks its archive against the exact approved version and digest.
Unknown program builds and downgrades require operator review.

The host reports `application:homelab-host` in its software inventory. The
`*-homelab-host` targets in Updates download the newer stable archive, check
its published digest and replace the binary atomically. Automatic updates
between stable versions follow the target policy. After staging a preview,
manually approve the upgrade to a newer stable build.

## Host files

The scripts and systemd units that Homelab itself installed on a host live in `backend/host/files` and are built into `homelab-host`. The first directory level names the hosts that share a version of a file: `all` when every host that has the file uses the same one, otherwise the host names joined with `+`. `backend/host/src/host_files/table.rs` lists each file with its path, mode and hosts.

`homelab-host host-files` reports differences from the release. Running `homelab-host host-files --apply` replaces managed files, removes retired drop-ins and reloads systemd when a unit changes. Both commands need root because some files are readable only by root. A running service keeps its old script until its next start.

Updates checks that the new binary can compare the files before replacing the installed tool. If that check fails, the old tool stays in place. If the subsequent `--apply` fails, Updates reports `host_files_not_applied` and leaves the new tool installed.

Each write holds an exclusive lock and leaves `/var/lib/homelab-host-files/apply-pending` until it succeeds. The writer sets up `homelab-host-files.timer` first. Every 15 minutes, the timer can retry unfinished work, including failed systemd reloads. The service runs `host-files --retry` and checks the marker again under the lock. If the installer has finished, the service exits without starting another write. An explicit `--apply` always checks the files.

Main's private computer site and peer filter ship as a pair. Bootstrap waits
for nginx and its existing TLS certificate. The host tool checks the release
pair in isolation, creates a missing site link and verifies both includes in
the complete nginx configuration before reloading. It refuses a conflicting
link. Review [the routing boundary](../deploy/README.md) before deployment.

`applyPending` reports whether the host still has its `apply-pending` marker.
Matching file contents alone cannot establish that a reload or activation
finished. When the marker persists, inspect
`systemctl status homelab-host-files.timer homelab-host-files.service` and
`journalctl -u homelab-host-files.service`. Fix the failed prerequisite and
check the next retry. Clearing the marker manually would suppress retries.
If the field is unavailable, update the host tool and refresh the report
before using Apply. This check is independent of outstanding service restarts.

`--apply` also keeps systemd in step with the unit files:

- A unit file with an `[Install]` section that systemd has left disabled is enabled and started, so a unit that is new to a host needs no manual step. A masked unit is left alone, and so are a unit listed under `STAGED` in `policy.rs`, which its own workflow enables (PgBouncer, by the database activation, the two cleanup timers, by an operator who has reviewed what they remove, and CrowdSec with the two [Edge security](edge-security.md#installation) timers, by the setup an operator runs on the Security page), and a unit that starts such a unit along with itself (pgAdmin).
- A unit that runs while its unit file or a drop-in changes in a way that would start it differently is recorded in `/var/lib/homelab-host-files/stale-units` before the files change; for a template, that is every instance systemd has loaded. Comments, blank lines, `Description`, `Documentation`, `[Install]` and the `[Service]` settings in `IN_PLACE` of `backend/host/src/host_files/policy.rs` (how the unit stops, reloads and restarts) do not count, since systemd applies them to a running unit once it reads the files. A new unit file counts; a retired one is handled as before. A unit that is still starting counts as running, and one that starts or restarts before systemd has read the new files stays recorded. Only timers are rearmed automatically. A running service keeps its old definition and is reported under `restartRequired`, and once systemd has read the files under `restartInvocations` with the invocation ID of the run that waits, until `homelab-host host-files --restart UNIT` restarts it, something else restarts or stops it, or the host reboots. `--restart` accepts only a unit that is waiting.
- Before the unit files of retired units are removed, the units are stopped and disabled, timers and other triggers before the services they start.
- An account the release retired (`RETIRED_ACCOUNTS` in `policy.rs`) is reported under `retiredAccounts` for as long as it exists. `homelab-host host-files --retire-account NAME` removes it with its home directory, and refuses while the account still runs a process.

The report also lists the files that do not exist yet under `missing` and, without `--apply`, the units it would enable under `notEnabled`. Guarded files with an earlier copy to return to are listed under `restorable`.

`homelab-host host-files-action` is the same set of actions for the dashboard worker: it reads `{"host": "...", "catalog": "...", "action": "apply" | "applyGuarded" | "restore" | "restart" | "reload" | "retireAccount", "target": "..."}` from standard input, with no `target` for `apply` and `reload` (which only has systemd read changed unit files, for a restart the dashboard's restart plan makes), and refuses with `host_not_addressed` when `host` is not its own name, so that only a fixed command line passes through sudo. The `catalog` must match the digest from the reviewed `host-files` report. A mismatch returns `host_catalog_changed` before dispatch. A failure the dashboard can explain is printed as `{"refused": CODE}`. See [Host configuration](update-management.md#host-configuration).

`homelab-host nft-table FAMILY TABLE FILE` loads one `homelab_*` nft table, or the `adguard_web` table, from a root-owned rules file under `/etc` that contains no backslash, `include`, `owner` or `dormant`, replacing the previous copy after `nft --check` accepts the rules. The `adguard_web` file must also define `node_ipv4` as the address of one of the two AdGuard nodes before the table. The monitoring port restrictions, the container routing table and the AdGuard web access rules are loaded this way.

The small helpers that units and keepalived call are verbs of the same binary, so no interpreter or separate script is involved:

- `homelab-host adguard-check` is the keepalived health check on the AdGuard nodes. It asks ordinary DNS and certificate-verified DoH on the node itself for `pve.home.rajohan.no` and fails unless both answer `10.77.10.10`.
- `homelab-host doh-metrics` asks every AdGuard address over DoH for an internal, a public and a blocked name and writes `adguard-doh.prom` for node_exporter on Monitor.
- `homelab-host docker-access-health` writes the state of the Docker proxy on Main and the expiry of its certificates to `homelab-docker-access.prom`.
- `homelab-host publish SOURCE` checks that `SOURCE` is the local machine's short hostname in the packaged inventory before looking up credentials. It then runs `publish` under that source's Doppler configuration. `software-inventory` also requires the matching hostname. `homelab-update-inventory@SOURCE.service` starts it. An incomplete reading, as during a package installation, is read again up to three times. If it stays incomplete it is still delivered and the run fails, so the unit's retry reads it again within the day.
- `homelab-host nut-timer NAME` is what upssched on Sentinel runs when a timer fires. For `shutdown-timer`, after 30 seconds on battery, it asks upsmon for the coordinated shutdown; any other name is only logged. If the host tool fails, as an older one put back by hand would, the wrapper script asks upsmon for the shutdown itself. upssched takes the path of one program as `CMDSCRIPT`, so `/usr/local/sbin/nut-upssched-handler` remains as a wrapper that passes the timer name on. The last step of a shutdown stays a shell script, `/usr/local/sbin/nut-shutdown-local`: systemd runs it from `system-shutdown` after every service has stopped, where it wraps Debian's own `nutshutdown` shell script and adds the pause after the UPS command. It is 31 lines with no parsing or credentials, and it can only be exercised by a real shutdown on battery, so it is not part of the host tool.

`homelab-host services-network-guard` on Main reports the Homelab Services containers that no longer share the Gluetun network namespace, as one JSON line, and exits with status 1 unless every running consumer matches. With `--repair`, which `homelab-services-network-guard.service` uses, it restarts those containers, at most three rounds in 30 minutes and never while Gluetun is unhealthy or younger than 30 seconds.

`homelab-host edge-ddns` on Edge prints the Cloudflare A records for `rajohan.no` and `proxy.rajohan.no` it would change, without writing anything. With `--apply`, which `homelab-edge-ddns.service` uses, it creates or updates only the records whose comment and saved ID show that this updater owns them, and stops on anything else. It never deletes a record. AAAA records are included once `/etc/homelab-edge-ddns.json` approves them. A failure prints a fixed category on standard error and no API detail.

The database host uses these verbs, all as root:

- `homelab-host database-backup --run` writes one verified set of logical dumps of the databases selected in `/etc/homelab-database/backup.json` to `/var/lib/homelab-pg-dumps` and prunes older owned sets. `homelab-database-backup.timer` runs it daily. Without `--run` it does nothing. The output of a failed PostgreSQL tool goes to the root-only `last-error.txt` in that directory, never to the journal.
- Keep the rotation directory private (root, 0700) and its files and configuration root-owned (0600). Rotation and monitoring validate the same set names, dates, owner, database selection, sizes and SHA-256 format. Publication performs the archive read and rehash. The minute check only reads metadata. Restore historical dumps outside this directory, especially those containing retired databases. Any unexpected file inside a set stops pruning.
- `homelab-host database-backup-health` publishes the state of those sets and of the backup units to `host-health.prom` in the node exporter's textfile directory. `--stdout` prints the metrics and writes nothing.
- The same timer samples `homelab_database_size_bytes{database}` for known applications with a read-only catalog query. Compare the same time of day over at least one full retention window. Check table ages and delete counts before concluding that a growing data file means cleanup failed.
- Compare `homelab_database_backup_bytes{item}` with `homelab_database_backup_limit_bytes{item}` for each file and the full set. The `DatabaseBackupNearLimit` alert fires at 80% for 15 minutes. One file over its cap prevents publication of that entire new set. Previously successful sets remain. The job reads the limits in MiB from `backup.json` on each run. Review per-file and set limits together with the free space needed for a staged set alongside all retained sets.
- `homelab-host database-provision --apply --secrets-file FILE [--activate]` creates the application roles and databases of `/etc/homelab-database/plan.json` on a fresh PostgreSQL host, from a root-owned regular JSON file (0400 or 0600, at most 32 KiB). Supply each planned application role exactly once with a distinct password. `homelab-host database-activate --apply` starts the staged PgBouncer service after checking its certificate. Both do nothing without `--apply` and report a failure by its kind only.
- `homelab-host database-render KIND` prints what the plan defines for `postgres-config`, `postgres-hba`, `postgres-hba-provisioned`, `pgbouncer-hba`, `pgbouncer-config` or `service-unit`. The unit comes from the [shipped service](../backend/host/files/all/etc/systemd/system/homelab-pgbouncer.service). Rendering changes nothing.

Prefer restoring an existing cluster with its matching PgBouncer user list, roles,
extensions and owned data. Do not apply fresh provisioning to a restored cluster.
For a new cluster, stage PostgreSQL 19, the service account, plan, TLS pair and
PgBouncer configuration first. Verify the fresh bootstrap marker and compare
the rendered access rules and pool settings with the guarded release files.
Provisioning claims the attempt before creating the first role. After a
failure inspect the phase markers, role and database inventory before recovery.
The completion marker records application provisioning and the PostgreSQL
reload request. Activation waits for the expected trusted certificate at each
configured PgBouncer address over PostgreSQL TLS. Test application credentials,
rejected access and a real query from the intended client separately. Maintenance access in the
plan configures routes and limits only. Recover the maintenance role, grants
and matching verifier separately before checking pgAdmin.

`homelab-host secrets prepare` is what `homelab-secrets.service` runs. It reads `/etc/homelab-secrets/manifest.json` and the host's Doppler token, asks Doppler for exactly the keys the manifest names (with Doppler's encrypted cache under `/var/lib/homelab-secrets` as fallback), writes the files the manifest describes to `/run/homelab-secrets` and removes the ones it no longer describes. It refuses a manifest for another host or configuration, a manifest, token or cache that someone other than root could have written, and an answer from another Doppler project. `homelab-host secrets offline-check` compares the files in `/run/homelab-secrets` with the offline cache without a network request and changes nothing. `homelab-host secrets values KEY...` prints the named manifest keys as one JSON object for a root caller that keeps them in memory. `homelab-host secrets pgadmin` is what `homelab-pgadmin.service` on db runs as root before pgAdmin starts: it writes the two pgAdmin database passwords to `/run/homelab-pgadmin/pgpass` as a libpq password file owned by the `pgadmin` account. A failure is one line, `Secret preparation failed:` and a fixed reason. No value, token or Doppler output is logged.

`homelab-host certificates-distribute` is what `homelab-certificates.service` runs every hour on edge. It takes the internal wildcard certificate from Traefik's `acme.json` and sends it to every recipient in `/etc/homelab-certificates/targets.json` over SSH, two at a time, then writes `/var/lib/homelab-certificates/status.json` and the `homelab_certificate_*` metrics. Only currently configured recipients count towards health. A removed name drops out on the next run. A failed delivery preserves its last success time. Empty inventory fails the run. Duplicate or invalid names reject the configuration. The recipient alert checks the eight expected names as well as the count.

On a recipient the SSH key is restricted to `command="/usr/bin/sudo -n /usr/local/libexec/homelab-host certificate-receive"` in the guarded host file `/etc/ssh/homelab-authorized-keys.rajohan`. That verb validates the pair (key matches the certificate, only the internal wildcard names, at least 14 days left, not older than the installed one, chain accepted by the system trust store), installs it to the paths in `/etc/homelab-certificates/receiver.json`, reloads the service and checks that every listed endpoint presents the new certificate. Configure at least one endpoint with an address, port and DNS name. The certificate and key require separate paths. If one does not, it puts the previous pair back. Verify distribution through the guarded file and check that the distributor has no additional authorization in the operator's own `authorized_keys`.

Home Assistant's SSH container is another distribution and cannot run the host tool, so the release archive carries the same receiver as `homelab-certificate-receive`, linked statically. It needs the system trust store, `/usr/bin/openssl` and the Supervisor CLI to restart the proxy. Install it by hand once as `/share/homelab-certificates/homelab-certificate-receive` (root, 0700) and name that path as the `command=` of the distributor's key in Home Assistant's `authorized_keys`. With `receiver.json` in `/share/homelab-certificates` the receiver keeps its files there, and the `ha` role restarts the NGINX proxy app through the Supervisor's command line. From then on the Updates page keeps it current as **Certificate receiver** under Home Assistant, see [update management](update-management.md). Every receiver names its release in its answer, edge reports `homelab_certificate_receiver_current` per recipient, and `CertificateReceiverOutdated` fires when one has differed from edge's release for a week.

`homelab-host code-server-password` on main reads `{"password": "..."}` from standard input, replaces `hashed-password` in `/etc/code-server/config.yaml` with an Argon2id hash, removes a plain `password`, restarts code-server if it is running and deletes `/etc/code-server/initial-password`. Run it as root with the JSON on a pipe, never as an argument.

[VS Code sync](editor-sync.md) uses the paired Windows connection and the existing worker. The only privileged entry point on Main is `homelab-host code-server-sync`. It starts a restricted, short-lived import as `code-server`.

`homelab-host stack` starts the Compose projects with their Doppler values in memory. `stack dashboard compose ARGS...` (root on main) and `stack auth compose ARGS...` (root on edge) run `docker compose` on `/etc/homelab-dashboard/compose.yaml` and `/etc/homelab-auth/compose.yaml` under `doppler run`, with Doppler's encrypted copy as fallback for a start without a network; for the dashboard it first writes the worker's SSH identities and registry credentials to `/run/homelab-dashboard/updates` and takes them out of the environment Compose inherits. `stack dashboard|auth with-secrets COMMAND...` runs any command with the same configuration. `/etc/homelab-dashboard/run.sh`, `/etc/homelab-auth/run.sh` and the two `with-secrets.sh` beside them are one-line wrappers around these, kept because the release recipes in `/etc/homelab-updates/release-targets.json` name those paths. `stack services validate|up|status [SERVICE...]` and `stack tools validate|up` run as the ordinary Docker user in `/srv/workspaces/homelab-services` and `/srv/workspaces/homelab-tools`: they read the project's `settings.env` and `doppler-keys.txt`, ask Doppler for exactly those keys and start Compose with `--pull never`. `stack services|tools environment shell|json` prints that environment, values included, for a shell that keeps it in memory. `stack services environment compose` prints it as JSON together with what Compose reads from the project's `.env`; the Docker update targets load their Compose environment with it, and the tools targets with `stack tools environment json`. A failure is one line, `Stack operation failed:` and a fixed reason.

The backup and recovery jobs are verbs of the same tool:

- `homelab-host backup-control` accepts a single operation, group and snapshot timestamp on standard input. It checks its local hostname before running the fixed PVE, Sentinel or PBS action. The [manual backup controls](monitoring-operations.md#manual-backup-controls) require a separately installed guarded permission. This command does not accept storage credentials, executable names or restore options.
- `homelab-host pve-backup` (`pve-backup.service` on pve) refreshes the recovery data under `/root/pve-recovery`, sends the recovery archive to Sentinel and backs the host up to the backup server. It validates a temporary archive before replacing the local copy. `/var/lib/homelab-secrets` is required. An archive over 32 MiB remains local. A failed or skipped transfer does not stop the PBS backup, but the job then ends as failed.
- `homelab-host pbs-recovery` (`pbs-recovery.service` on pbs) sends an archive of the backup server's configuration, at most 32 MiB, to Sentinel.
- `homelab-host receive-pve-recovery` and `homelab-host receive-pbs-recovery` are the receivers on Sentinel. Both senders limit the transfer to three minutes and 32 MiB. Each receiver runs as the forced command of its own account, takes `check` or `receive SHA256` from `SSH_ORIGINAL_COMMAND`, never extracts an archive and keeps the incoming archive plus the two most recently modified previous archives with receiver-generated names. The timestamp in a filename cannot establish transfer order. Use a separate directory for manually preserved copies. `check` verifies the receiver account and permissions. Only a real transfer tests storage. The `authorized_keys` files of the two accounts are guarded host files; their forced commands are `/usr/local/libexec/homelab-host receive-pve-recovery` and `/usr/local/libexec/homelab-host receive-pbs-recovery`.
- `homelab-host nextcloud-backup prepare|resume|recover` runs in the Nextcloud virtual machine. `prepare` turns maintenance mode on, stops the Nextcloud timers and PHP-FPM, and writes a verified database dump to `/var/lib/nextcloud-backup` with a 200-second preparation budget. `resume` uses the saved `state.json` to restore maintenance mode and start previously active timers and PHP-FPM. It rejects other service names. `nextcloud-backup-recover.service` runs `recover`, which resumes only a pause that is older than 15 minutes or from before the last restart.
- `homelab-host nextcloud-ready` (root, in the Nextcloud virtual machine) succeeds only when `occ status` and `status.php` each report an installed Nextcloud that is neither in maintenance mode nor waiting for a database upgrade. Each has to state all three values itself; a missing value counts as not ready. The Nextcloud update target runs it as its health command.
- `homelab-host vzdump-hook PHASE MODE GUEST` is the vzdump hook on pve. It acts for guest 109 only: it runs `prepare` in the guest before the backup and `resume` after it, and fails the backup if the guest refuses. vzdump accepts only the path of a script, so `/usr/local/libexec/homelab-vzdump-hook` remains as a wrapper that passes the arguments on.

Configuration under `/etc` is in the same tree, without tokens, private keys or generated state. Each row of the table says how the file is rolled out:

- `Plain` files are written by every `--apply`.
- The host stages and validates changed `Checked` files together after installing the retry timer. Active services with a reload operation use `systemctl reload`. A failed reload stays in `/var/lib/homelab-host-files/pending-reload` for the next apply. Active services without reload support appear in `restartRequired`. Installing files grants no permission to restart a running service.
- A changed secrets manifest reloads the active `homelab-secrets.service` first. Its reload runs the same preparation command as startup. This refreshes `/run/homelab-secrets` without stopping the units depending on it. Review active services that declare `Requires=homelab-secrets.service` in the release. They appear in `restartRequired` because they can retain credentials from startup. This is a conservative list, not a comparison of secret values. Traefik on edge reads a directory, so the guarded drop-in `traefik-edge.service.d/identity.conf` links the generated `homelab-identity.yml` into it at every start; apply it, reload systemd and restart `traefik-edge.service` to switch from the hand-kept copy.
- `Guarded` files (nft rules including the AdGuard web access rules, the SSH and sudo drop-ins, the service SSH keys, the PgBouncer configuration) are never written by `--apply`, so a host tool update cannot change them. They are written and restored only when every directory above them is a real directory that root owns and no one else can write to. `host-files` lists the ones that differ under `guarded`. `homelab-host host-files --apply-guarded PATH` validates and writes one of them and keeps the previous content under `/var/backups/homelab-host-files`; `homelab-host host-files --restore PATH` puts that content back, or removes the file if it did not exist before. A restore uses the kept copy up, so a second restore needs a new `--apply-guarded` first. Neither reloads anything: load the rules or restart the service once the file is in place, from a session that would survive a mistake. A guarded systemd drop-in is the exception in one respect: its unit, if it runs, is reported under `restartRequired`, and `--restart` reloads systemd first.

The SSH public authorizations for services are guarded host files, so a release can change a forced command. `ssh-keygen -l` has to accept the file before it is written:

- `/var/lib/homelab-updater/.ssh/authorized_keys` on every host, and `/var/lib/pve-recovery/.ssh/authorized_keys` and `/var/lib/pbs-recovery/.ssh/authorized_keys` on Sentinel. These accounts have no other keys, so the whole file is managed.
- `/etc/ssh/homelab-authorized-keys.rajohan` on the hosts that receive certificates. It holds only the certificate distributor's key. The operator account's own `~/.ssh/authorized_keys` holds personal and per-host keys and is not a host file. The guarded sshd drop-ins set `AuthorizedKeysFile /etc/ssh/homelab-authorized-keys.%u .ssh/authorized_keys .ssh/authorized_keys2`, so sshd reads both, the managed file first: a key that is still in the account's own file as well gets the options of the managed line. sshd reads the file as the account, so it is `root:root` with mode 0644 in `/etc/ssh`.

A changed sshd drop-in takes effect after `systemctl reload ssh`; a changed key file takes effect at the next connection.

## SSH access during recovery

Keep a working console until a replacement has passed independent identity and
access checks. Guarded files carry public authorizations. Private identities
must be recovered separately.

| Connection                        | Required outside the release                                                                                                                                                                                                                                            |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Main worker to 11 update accounts | [Worker delivery](../backend/host/src/stack/identities.rs) takes one `HOMELAB_DASHBOARD_UPDATE_<HOST>_SSH_KEY` per host from Doppler. Recreate the temporary worker files through deployment. Restore Main's `/etc/homelab-dashboard/update-known-hosts` independently. |
| PVE and PBS to Sentinel           | Restore each exporter’s own private key and trusted host list from its protected store. The PVE plan names root's standard list. PBS uses a dedicated list. Verify each against its own forced-command receiver on Sentinel.                                            |
| Edge to certificate recipients    | Restore the identity, trusted hosts and recipient list under `/etc/homelab-certificates`. Review the shared distributor public key separately from personal access.                                                                                                     |
| Mira and terminal on Main         | Restore their separate settings and key directories from the [site mounts](../deploy/sites/main/compose.yaml). Check each configured target. The worker's keys do not establish these connections.                                                                      |
| Operator and host identities      | Restore personal access and any approved host-specific authorizations separately. Recover the host's identity from protected backup or verify the replacement's new fingerprint over an independent channel before updating trust.                                      |

Treat the Doppler bootstrap token and backup access as independent recovery
inputs. Do not rely on a running copy of the machine being recovered. Never put
private keys, live environment files, backup contents or tokens in Git, release
assets or task output. A path check cannot establish that an identity matches,
that the permissions are correct or that a backup exists.

## Rebuilding a host

Run `homelab-host bootstrap-plan main` on a development machine before preparing
a replacement. Substitute the registered hostname. The command reads only the
compiled release and outputs JSON. It requires no privileges or network access.
It lists accounts, directories, links, diversions, file rollout types, known
program paths, external paths to restore and the packaged software inventory.
`updateTargets` names direct targets and their revisions. `guestTargets` lists
Home Assistant separately on its VM host. Guarded files require individual review.

`programs` includes absolute executable paths for service startup, reload and
shutdown, including pre- and post-commands. It omits command arguments.
It also covers the PVE configuration database and storage tools, archive
creation on PVE and PBS, validation on Sentinel and Nextcloud's switch to
the web service account. Restore Sentinel's PBS token separately. Main's
mail tunnel skips startup while its token is absent. Leave it disconnected
on isolated replacements. Both paths appear in `externalPaths`.
`unitInputs` identifies the unit or drop-in declaring each ordering rule,
dependency, conflict, timer target and install target. It includes mounts,
state, runtime and working directories, file-backed credential paths and
absolute path existence and mount point checks. For a local device
mount the report also gives the device and destination (`What` and `Where`).
An absent disk leaves the mount waiting. The plan omits remote mount sources
and options.

Check `User`, `Group`, `SupplementaryGroups` and `DynamicUser` separately
from accounts created by bootstrap. For example, Docker must supply the
`docker` group on Main. Check `ReadWritePaths` against restored storage.
Permission to write a path does not create the directory or recover its data.

The plan reads the single-line directives used in this tree. Use the original
file to resolve templates, package defaults and drop-in overrides. Ordering by
itself does not start another unit.
Verify the effective dependency graph on a booted replacement before joining
the network. Compare the plan's `catalog` with the installed tool's report.

This is a list of expected inputs. Compare it with the host's `host-files` and
`inventory` reports and verify backups, application data and services separately.
Local runtime paths, package dependencies and the contents of external files
cannot be inferred from the plan. Install the OS trust store (`ca-certificates`
on Debian) before downloading releases. The [DNS checks](../backend/host/src/maintenance/check.rs)
run inside the Rust host tool. Install the matching tool before switching
maintenance policies. Running the following command changes the host.

`homelab-host bootstrap` prepares a host with its operating system and the host tool. It runs as root and can be repeated. Before changing the host it checks the required executables and groups listed by `bootstrap-plan` and contacts the running systemd manager. A missing prerequisite or unreachable manager stops setup before account or file changes. A minimal container alone cannot qualify a host. Accounts, groups, directories, links and diversions that already exist are left as they are; the host files are written as `host-files --apply` writes them, so a managed file with other content is replaced:

1. Install the operating system with the host's name, the operator account and SSH access, and the packages the host's role needs (for example NUT on Sentinel and pve, Grafana on monitor, PostgreSQL on db).
2. Place the released `homelab-host` for the host's architecture at `/usr/local/libexec/homelab-host`, owned by root with mode 0755.
   Restore the original SSH host keys and the [approved Terminal profiles](terminal.md#recover-paired-access-during-bootstrap) for paired access before bootstrap. These recovery inputs stay outside Git. PVE also handles the SSH app on Home Assistant.
3. Run `/usr/local/libexec/homelab-host bootstrap`. It creates the system accounts, groups and directories listed in `backend/host/src/host_files/needs.rs` (taken from the hosts as they were), writes the host files as `--apply` does, enables their units and the host's own instance of the update inventory timer, on Sentinel diverts the NUT package's shutdown script and links the local one in its place, and on adguard links the sync configuration to the file the secrets service makes.
4. Read its report. `created` is what it added. `differs` lists accounts, directories, links and diversions that exist with other properties, and those below a path that is not a real directory; they are left as they are. `waiting` lists directories whose owner or group does not exist yet; they are created by running `bootstrap` again once the account is there, not by the retry timer. `files.waiting` lists pending Terminal recovery and files that wait for a group or a validator that a package or program brings, and `files.notStarted` the units that could not start yet. `missingPrograms` are the programs the host's units and validators start that are not installed, and `missingSecrets` lists absent external paths, including local maintenance policies and Main's identity and configuration mounts. A local policy is provisioned separately from managed files. Only its presence is checked here. Sentinel waits for the original NUT shutdown script before diverting it. After installing a missing package, repeat `bootstrap` to finish the diversion. Every later `--apply`, including the one the retry timer runs every 15 minutes, writes each waiting file as soon as its group or program is there, and ends with `host_files_waiting` until none is left.
5. Restore the secrets, install the missing programs (the packages by hand, the applications of the Updates page from there once the host reports), and apply the guarded files one at a time with `host-files --apply-guarded`, starting with the sudo and SSH files the dashboard worker needs.

The retry timer finishes pending files and starts their units once the programs are available. A successful application clears the marker and any recorded failure on the retry service. Running `bootstrap` again shows what is left.

Bootstrap does not install packages or third-party programs, does not restore data, secrets or the operator account, does not write guarded files, and does not join the host to anything (backup server, monitoring targets, DNS). Its list of external paths also covers selected service inputs. Verify the contents and permissions independently.

To change a file, edit it under `backend/host/files`. To add one, add the file and its row to the table.

The `requires_secrets` entries use one [systemd drop-in](../backend/host/files/all/etc/systemd/system/requires-secrets.conf)
at the service-specific paths in the table. pgAdmin has additional sandbox
settings and keeps its own drop-in. Both Alertmanager paths use
[one source](../backend/host/files/all/etc/alertmanager/alertmanager.yml).
The service reads the copy checked by `amtool`.

For Alloy, the `alloy!` rows in [the table](../backend/host/src/host_files/table.rs)
assemble one `/etc/alloy/config.alloy` per host at compile time. Edit the
host's `etc/alloy/journal.alloy` for allowed services and labels. Edit the
[shared output](../backend/host/files/all/etc/alloy/output.alloy) for journal
redaction, rate limits and delivery. Main and Edge also have `compose.alloy`
for application logs. PVE and Sentinel have `storage.alloy` for kernel events.
The fragments are never installed separately. The host runs `alloy validate`
on the complete file before replacing an existing configuration.

For a Linux release host, generate that host's recipe with `homelab-backend release-host-config CONNECTION` using the dashboard's configured deployment targets. Install its JSON output as a root-owned file at `/etc/homelab-updates/release-targets.json` with mode 0600. The deployment check passes the recipe hash, release manifest and requested check to the host over SSH. The host gets its Compose command and paths from its installed recipe. Regenerate the file when you change that recipe.

Container updates and applications installed on Linux need no file on the host. The host tool has the [target registry](../apps/dashboard/config/update-targets.json) of its release built in and accepts the Docker and native targets whose `source` is its own host name, and those with another source name that connect to the same address. The worker sends the hash of the selected target and the confirmed versions, and the host looks the target up by that hash. A target that was added or changed in a release is therefore unknown to a host until its host tool is updated to that release, and the update is refused with `unregistered_update_target` until then. The host tool's own target is the exception: when its hash is unknown, the installed tool updates itself by the recipe it was built with, so a release that changes that target can still be installed.

For the Proxmox controller, generate its deployment-owned recipes with `homelab-backend maintenance-host-config CONNECTION`. Provision the output at `/etc/homelab-updates/maintenance-targets.json` (root, 0600) and create the root-owned parent `/var/lib/homelab-dashboard`. For privileged SSH accounts that use sudo, grant the controller account the exact installed binary with the `maintenance-submit` and `maintenance-status` subcommands. The detached `maintenance-run` command is internal to systemd. Install the binary and allow `maintenance-state` on guests that require a fresh SSH login. The controller journals a single use of the approved request before dispatch. The worker verifies network service recovery by comparing the controller's guest-agent observation with a new SSH login on the guest's configured management route.

For Linux service maintenance, generate the guest's own recipes with `homelab-backend maintenance-local-config CONNECTION` and install them on that guest at `/etc/homelab-updates/maintenance-local-targets.json` (root, 0600). For a Home Assistant connection, use `maintenance-ha-config CONNECTION` and install the output on its Proxmox host at `/etc/homelab-updates/maintenance-ha-targets.json` with the same ownership. The two files bind execution to different machines. Grant the guest account `maintenance-inspect` and the HA controller account `ha-maintenance-inspect`. Grant `maintenance-submit` and `maintenance-status` on hosts that perform restarts. Changes for registered units and services discovered by needrestart share the same operation journal. Verify that an SSH disconnect after submission can be recovered by receipt and that concurrent workers never dispatch it twice.

Exercise a restart batch with two independent hosts, a shared resource, a preflight refusal and a lost recovery acknowledgement. Check the individual job results, the per-host follow-up and the deduplicated notification. Include HA Core's fresh process heartbeat, Supervisor repair requests, add-on container identity and guest-local HTTPS recovery. Recheck the D-Bus recovery profiles for Main and Sentinel and the affected-service receipt from a real package installation in the isolated rehearsal.

In a release recipe, configure the existing secret wrapper to invoke `{runner} release-backup dashboard` or `{runner} release-backup auth` directly. The runner is the installed native host executable. It supplies the selected database connection to `pg_dump` through a restricted libpq environment. A release stores its database backup and journal in the configured host state directory. Verified success removes the temporary dump. An interrupted migration keeps it for recovery.

## Verify a restored host

Match the host, backup group, snapshot and guest definition before restoring.
An ID can be reused. Keep the replacement isolated from production networks,
scheduled jobs, automatic writers and the real UPS. Allocate space for the
expanded data, working copies, indexes and temporary files.

- **PVE and PBS.** Check the configuration database offline, guest definitions,
  storage, bridges and datastore access. Do not register duplicate guests.
  Distinguish host configuration archives from guest disk backups.
- **Sentinel and AdGuard.** Check DNS and UPS configuration independently.
  Verify actual answers on each resolver and on both shared DNS addresses
  during a separately approved cutover. Keep one resolver available.
- **DB and Main.** Pair the [logical restore](operations.md#restore-rehearsal)
  with its uploads. Verify digests and database privileges as the application,
  then sign-in and an operation that reads a known record.
- **Mesh boot.** Match machine type, disk bus and virtual devices. Check that
  repeating bootstrap leaves guarded files alone. After reboot, verify SSH,
  Node Exporter, NordVPN and Alloy locally. Test routing from a client only
  when the network change is authorized.
- **Mesh and Sentinel.** Both hosts stage the
  [Meshnet recovery timer](monitoring-operations.md#meshnet-access) for
  operator enrollment. A new host leaves it disabled. On a restored copy
  disable it before connecting the host and verify the approved device and
  peer permissions before enabling it.
- **Nextcloud.** Check the database, file contents, maintenance state and
  background services as described below. Qualify the NAS and pooler paths
  before allowing writes.

Record which checks ran and what remained isolated. A PBS verification, a
file comparison, an offline guest boot and an enrolled replacement are
different results. Confirm guest identity and management access before
retrying a restart with an uncertain outcome.

## Recovering Nextcloud in isolation

1. Keep the restored VM away from production clients, the live database,
   shares and outbound integrations. Before its first boot, account for
   [automatic recovery](../backend/host/files/all/etc/systemd/system/nextcloud-backup-recover.timer).
   A different boot ID makes a recorded pause eligible to resume immediately
   when the recovery service runs. That service never restores data.
2. Match VM 109's application files, configuration and local data with
   `/var/lib/nextcloud-backup/manifest.json` and `nextcloud.dump`. Check
   the version, size and SHA-256 against the restored files. The host
   metric checks age, size and metadata. It does not rehash the dump or
   check the contents of a PBS snapshot. Verify external files against
   the corresponding NAS backup (VM 108) separately.
3. Restore the trusted dump into an empty isolated database with the
   intended owner and access grants. Use `pg_restore --exit-on-error`.
   Confirm the application points only at the replacement and verify
   an expected file record. Restore external configuration and credentials
   independently. Never put secrets in a recovery report.
4. Check the saved pause and active units before resuming. A pending
   pause blocks application and app updates. Verify `homelab-host nextcloud-ready`,
   the expected timers and PHP-FPM. Download a known file over WebDAV
   and compare its checksum with the original. Check shared files
   separately before accepting the restore.
