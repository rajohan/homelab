# Update targets

`update-targets.json` is the explicitly reviewed, nonsecret deployment configuration
for this Homelab installation. Internal hosts/IPs, installation paths, service users,
fixed loader commands and secret-reference names are intentionally versioned with
the owner's approval. Do not add passwords, tokens, private keys, loader output,
session data or user data.

Each target references a connection by ID. Keep the update source separate from
the connection. Home Assistant uses PVE's SSH connection and its own guest, source
and approvals. Each Docker target names a Compose project on its connection.
The project owns the directory, Compose file and optional environment loader.
The service owns its image file and individual checks. Review every referencing
target when a project or connection changes. See the
[2.0 conversion example](../../../docs/update-management.md#deployment-owned-targets).

The dashboard/worker image includes the registry at `/app/config/update-targets.json`.
Auth and browser bundles do not include it. Set
`HOMELAB_DASHBOARD_UPDATE_TARGETS_FILE=/app/config/update-targets.json` explicitly
in both dashboard and worker, with the inline variable unset. Merely shipping
the file grants no access and enables no automatic policies. Keys remain separately
mounted in the worker; target source publishers must also be configured.

Jackett tracks LinuxServer's `latest` image channel instead of scanning its large
version-tag catalog. Its source publisher must set
`imageTrackingTags["homelab-services-jackett-1"]` to `"latest"` as well. A source
that still discovers the former `stremio-jackett-1` uses the same channel. This changes only
version discovery and the matching execution recipe, not the installed digest or
automatic-update consent. Deployment still requires a reviewed release.
When the worker installs a Jackett update, it prefers the numerically versioned tag
if that tag resolves to the channel's exact digest. LinuxServer build labels remain
available for comparing both the application version and package revision.

The host tool has the same file built in and uses it to look up the Docker and native
targets of its own host, so a changed target reaches a host with the host tool of that
release. Nothing is generated or installed per host.

Review changes through PR and deploy a released image. Do not edit production's
container copy and do not mount another file over it. See [update management](../../../docs/update-management.md) for
privilege boundaries, external-file overrides and native activation prerequisites.

## Host inventory

`host-inventory.json` lists, per host name, what `homelab-host inventory` reports: whether
APT is observed, the Docker Compose projects, the image tracking tags and the native
applications with the path their version is read from. It is built into the host tool.
Add a host or an application here; nothing is installed on the host for it. An
application with `"optional": true` is left out of the report while its path does not
exist, so a host without it still reports completely. The
runtimes on Main (`bun`, `node`, `github-cli`) are not listed: their installed paths
change with every update and stay in `/etc/homelab-updates/inventory.json` on Main.

## Restart targets

`maintenance-targets.homelab.json` is the reviewed, nonsecret restart catalog. It
references existing update connection IDs and pins service names, health checks,
impact descriptions and prerequisite checks. It contains no SSH keys or new trust.
Main sets `HOMELAB_DASHBOARD_MAINTENANCE_PROFILE=homelab` and passes the
same reviewed ID list to dashboard and worker through
`HOMELAB_DASHBOARD_MAINTENANCE_TARGETS`. Check both against the generated host
authorities before deployment. DNS peers share update leases. Worker and database
restarts have separate controller rules. See [maintenance](../../../docs/maintenance.md).
