# Update targets

`update-targets.json` is the explicitly reviewed, nonsecret deployment configuration
for this Homelab installation. Internal hosts/IPs, installation paths, service users,
fixed loader commands and secret-reference names are intentionally versioned with
the owner's approval. Do not add passwords, tokens, private keys, loader output,
session data or user data.

The dashboard build packages this directory into the dashboard/worker image; auth
and browser bundles do not include it. Set
`HOMELAB_DASHBOARD_UPDATE_TARGETS_FILE=/app/config/update-targets.json` explicitly
in both dashboard and worker, with the legacy inline variable absent. Merely shipping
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
Add a host or an application here; nothing is installed on the host for it. The
runtimes on Main (`bun`, `node`, `github-cli`) are not listed: their installed paths
change with every update and stay in `/etc/homelab-updates/inventory.json` on Main.

## Restart targets

`maintenance-targets.homelab.json` is the reviewed, nonsecret restart catalog. It
references existing update connection IDs and pins service names, health checks,
impact descriptions and prerequisite checks. It contains no SSH keys or new trust.
Deploy its JSON as `HOMELAB_DASHBOARD_MAINTENANCE_TARGETS` identically in dashboard
and worker after review and live read-only qualification. Merely packaging it does
not activate restarts. DNS peers share update leases; worker/database dependencies
are visible read-only entries. See [maintenance](../../../docs/maintenance.md).
