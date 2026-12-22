# Compose operations on Main

See [Services](services.md) for playback, search, proxy and import dependencies.
See [Tools](tools.md) for Shlink, IT-Tools and OpenSpeedTest.

## Working directories

The source workspaces on main are `/srv/workspaces/homelab-services` and
`/srv/workspaces/homelab-tools`. Their Compose project names match these
directory names. Dashboard update targets keep their existing IDs so task history
and automatic-update settings continue to identify each service. The publisher
requires the configured project name to match the workspace and its public repository.

The public repositories [homelab-services](https://github.com/rajohan/homelab-services)
and [homelab-tools](https://github.com/rajohan/homelab-tools) contain the complete
nonsecret projects: Compose files, settings, the Doppler key names and helper
scripts. Edge's route files are host files in this repository, under
`backend/host/files/edge/etc/homelab-edge/dynamic`. Application data, tokens and keys stay on main. The
live directories have no Git remote. Keep the reviewed project and its
deployment in sync. Editing a file or merging a PR alone leaves the running
containers unchanged.

## Review and apply changes

- Keep one service per application file. Use four spaces, LF, explicit
  port mappings and quoted published ports. Group image and runtime,
  dependencies, environment, command, networking, storage, permissions and
  resource limits. Keep health and logging last. Preserve list order.
- Run `bun --no-env-file fmt --no-script --check compose.yaml "apps/*/compose.yaml"`.
  For formatting changes compare `docker compose config --hash '*'` before
  and after with the same environment in the same directory.
- On Main, use the deployment account and the reviewed project environment.
  Verify the project with `docker compose config --quiet` and inspect
  `docker compose ps`. Never share expanded configuration, raw container
  inspection output or unfiltered logs. They can contain credentials.
- Apply only the approved scope. For a complete start use the appropriate
  `homelab-host stack services up` or `homelab-host stack tools up`.
  Changed environment values require recreating the affected containers.
  Check health, real requests, dependent services and the current update
  approvals afterwards.

## Image publication

After an approved single, batch or automatic container update verifies its new
image, the host records the previous and new public pins in
`/var/spool/homelab-stack-pins`. A timer publishes as `mira-2026` to the fixed
service file on the corresponding repository's `main` branch. It reads that
file from GitHub and changes only the validated image reference. The GitHub
Contents API creates one commit and uses the current blob SHA for concurrency
control. Each receipt requires the Mira account ID, login and user type.
The publisher verifies the original Git blob against the downloaded bytes.
After a write, it checks the path, new blob ID and commit ID in the
[GitHub Contents response](https://docs.github.com/en/rest/repos/contents).
The updater never stages files from the production workspace.

The publisher uses its Rust YAML parser to locate the image scalar
at `services.<service>.image` regardless of indentation. Each public service
file must contain one service with a literal image pin, use no YAML anchors and
stay within 4096 bytes.

The dashboard updater gives Compose only the variables that
`apps/dashboard/config/update-targets.json` names for the project, and requires
every one of them. A new variable name in a Compose or `.env` file on main, or
the removal of a listed one, fails every container update in that project until
a release with a matching list is deployed. Add or remove the name here first,
or use a literal.

Install the matching Linux executable from the [release archive](host-recovery.md#installing-the-host-tool) on Main. To build it from the checked-out release instead, use the source build below. The service and timer are [host files](host-recovery.md#host-files); write them with `homelab-host host-files --apply` as root.

```sh
docker buildx build --platform linux/amd64 -f deploy/Dockerfile --target native-host --output type=local,dest=dist/host .
install -D -o root -g root -m 0755 dist/host/usr/local/libexec/homelab-host /usr/local/libexec/homelab-host
install -d -o rajohan -g rajohan -m 0750 /var/spool/homelab-stack-pins
/usr/local/libexec/homelab-host host-files --apply
systemctl enable --now homelab-stack-pins.timer
```

The service runs without root privileges. Its fixed GitHub CLI wrapper must
authenticate as Mira and have contents write access to both repositories. New
projects and images require review of the explicit mapping in
the Rust host publisher in `backend/host/src/stack_pin.rs` and a matching service file in the public repository.

If GitHub is unavailable, the timer retries the verified receipt after a minute.
A successful push with a lost response is acknowledged when the remote file
already has the same pin. A conflicting human edit holds later receipts for
that service. Inspect `journalctl -u homelab-stack-pins.service`, reconcile the
public file and restart the service. A `.prepared` receipt older than 30 minutes
means the installer did not record final verification. Review host and job
state before either completing that receipt or discarding it. Receipts contain
only immutable public image references and service identifiers.
