# Independent deployment

The definitions build Auth and dashboard separately. Building an image leaves routing,
database provisioning, runtime credentials and firewall rules unchanged.

```sh
docker compose -f deploy/compose.yaml build auth
docker compose -f deploy/compose.yaml build dashboard
```

Set `HOMELAB_AUTH_EMAIL_FROM` to a single mailbox such as `noreply@example.test` or
an unquoted simple display name such as `Homelab Notifications <noreply@example.test>`.
Display names support letters, numbers, spaces, periods, underscores, apostrophes and hyphens;
address lists, comments and folded headers are not supported. Startup validates the syntax,
but the sender domain must also be verified in Resend before production mail is enabled.

Supply only the selected app's scoped environment and use
`docker compose -f deploy/compose.yaml up -d --no-deps auth` (or `dashboard`).
Unprovided variables remain absent; runtime validation fails closed. Do not print
`docker compose config` with real secrets or store its expanded output in Git.

This Compose file is a single-host verification definition, not a multi-host orchestrator.
Dashboard maps to loopback 3110 and auth to loopback 3111. Both Rust services run as UID 1000,
with read-only root filesystems, dropped capabilities, bounded logs and no source mounts.
Auth mounts only the reviewed policy file read-only at `/etc/homelab-auth/access-policy.yml`.
That is also the default host path; `HOMELAB_AUTH_POLICY_FILE` may override the host path.
The file must exist and be readable by the container user before starting auth. Compose never
creates it automatically. Dashboard-only builds and starts do not require that file or variable.
Deploy them separately on Main and Edge using the existing approved private network pattern.
No Docker daemon, development package installation or source tree is needed inside either app.

## Optional Mira and private computer receiver

For interactive operator shells, include `compose.terminal.yaml` and follow [Operator terminal](../docs/terminal.md). Only the terminal host receives its SSH identities; the dashboard reaches it through a private socket volume.

For manual SSH administration, include the optional `compose.mira-operations.yaml` overlay and qualify the operator-bound destinations described in [Mira host administration](../docs/mira-operations.md). Only the trusted executor receives the private key mounts.

Add `compose.mira.yaml` to the dashboard/worker deployment to supply Mira's tested
image, dedicated runtime profile and shared files. It forwards the nonsecret
`HOMELAB_MIRA_GITHUB_OWNER` to dashboard and executor, and the dedicated
`HOMELAB_MIRA_GITHUB_TOKEN` only to the executor. The owner is the Homelab operator
ID, not a GitHub login. The adapter separately verifies `mira-2026`. Unset values
leave the integration unavailable; this overlay never discovers CLI credentials.

The computer receiver remains disabled unless `compose.computer.yaml` is also
selected. It binds to a fixed private **container** address and publishes only
`127.0.0.1:3113` on the Docker host. Do not use the host's Meshnet address as the
container bind address. Choose an unused bridge subnet and a dynamic allocation
pool that excludes the fixed dashboard address. Illustrative values, to replace
after checking existing host, VPN and Docker routes:

```dotenv
HOMELAB_MIRA_COMPUTER_SUBNET=172.30.113.0/24
HOMELAB_MIRA_COMPUTER_DYNAMIC_RANGE=172.30.113.128/25
HOMELAB_MIRA_COMPUTER_HOST=172.30.113.2
```

The separate dynamic pool prevents a worker or another service started first from
taking the dashboard address. Changing the default network's IPAM requires planned
network recreation; do not apply this overlay blindly to a running installation.
Use Docker Engine 28 or newer for the documented [loopback publication boundary](https://docs.docker.com/engine/network/port-publishing/).
The address and pool use standard [Compose IPAM](https://docs.docker.com/reference/compose-file/networks/#ipam).

A TLS proxy **on the same host** must forward the private
computer hostname to `http://127.0.0.1:3113`. Its listener, DNS and firewall must be
restricted to the approved Meshnet peers or their routed LAN path, including IPv6.
Do not add this upstream to the public dashboard router, publish `3113` on a
wildcard address or configure a public fallback. Keep browser `Origin`/`Cookie`
headers intact so the receiver can reject them. The PC uses outbound HTTPS and
opens no listener. Host administrators and containers on this bridge remain inside
the host trust boundary; the overlay is not tenant isolation.

Main's [private site](../backend/host/files/main/etc/nginx/sites-available/mira-computer-https)
and [peer filter](../backend/host/files/all/etc/nginx/conf.d/mira-computer.conf)
ship in the host tool. Main shares port 443 with other sites and restricts both
the local destination and the original peer for IPv4 and IPv6. Install nginx
and restore its certificate through the normal certificate owner. With routing
approval, the usual host bootstrap or tool upgrade installs both fragments,
enables the site, checks the effective configuration and reloads a changed site.
An unrelated file or link at the enabled path blocks installation.

For a different topology, the [nginx example](nginx/computer.conf.example)
uses a dedicated listener. Include it in nginx's `http` context after replacing all
placeholders: one exact private IPv4 address/port, the private DNS hostname, its
verified certificate/key paths, and the approved peer address or CIDR. Additional
peers require explicit entries in the `geo` block. Choose a port with no competing
wildcard listener; do not add IPv6, HTTP redirects, a public vhost or an Edge proxy
without separately qualifying that route. The certificate must cover the selected
hostname and be trusted by Windows. Use the existing certificate renewal owner;
nginx package updates remain part of the host's normal package updater.

The peer gate uses nginx's [original socket address](https://nginx.org/en/docs/http/ngx_http_realip_module.html#var_realip_remote_addr),
so inherited real-IP settings and forged forwarding headers cannot admit another
peer. It requires nginx's HTTP real-IP and SSL modules. This example expects a
direct PC connection through Meshnet or its approved routed LAN path, not another
HTTP proxy or a shared NAT gateway that hides peer identity. The TLS SNI and HTTP
host must both match the private name. Only machine protocol paths reach the
loopback receiver. Browser headers remain intact, access logging is disabled,
early data and proxy retries are disabled, and the 3 MiB limit accommodates command
results. The private Rust receiver uses the same 3 MiB ceiling; the receiver still
limits control routes to 2 KiB. Request/response
buffering and caching are disabled; do not override these in inherited includes.

Before activation, review the rendered configuration and `nginx -T` output locally
without exposing certificate keys or real credentials. Verify routing, peer source
addresses, firewall rules, private DNS, public IPv4/IPv6 refusal and loss of the
Meshnet route from the actual Windows PC. A passing loopback fixture does not prove
that a production firewall or DNS zone is private. Qualify the approved route
before the host upgrade. DNS and firewall changes remain separate operations.

## Built artifact

The Auth release packages `homelab-auth`, `homelab-db` and the built identity UI.
Its default entrypoint serves the UI and identity endpoints. Use `homelab-db identity init`
only on an empty database. For an existing installation, follow the
[baseline prerequisites](../docs/operations.md#configuration-and-rollout).
Rehearse on a restored copy first. With writers stopped, run
`homelab-db identity inspect`, then `homelab-db identity adopt` on a supported
versioned database. Inspect again before resuming writes. Pass the scoped
connection in `DATABASE_URL` as described in
[Identity operations](../docs/identity-operations.md).

The dashboard image starts `homelab-backend web`. Worker and Mira use the same image with the `worker` and `mira` commands.

## TLS and trusted proxy

Use the existing Edge wildcard certificate lifecycle and HTTPS routing. Production auth's
database also requires verified TLS. Do not expose the loopback OIDC adapter listener, publish
auth directly to WAN, trust arbitrary forwarded headers or forward the proxy key to an app.

The illustrative middleware file `traefik.example.yaml` is **not installed automatically**.
Review its addresses and attach it only to approved test routes first. Its Go-template value
reads the dedicated proxy key from Traefik's scoped environment; never replace it with a
literal committed secret.

The sequence is important: clear untrusted identity headers, add the proxy credential, run
ForwardAuth, then strip the proxy credential before the backend. ForwardAuth creates its own
forwarded request metadata. Pass cookies, not browser Authorization headers, to this check.
The callback path `/.homelab/sso/callback` must traverse the same middleware; it must not be
sent directly to a backend that cannot redeem it.

The identity issuer itself must not use ForwardAuth (that creates a login loop). Its API may
receive the proxy credential for trusted client-IP rate accounting, but that credential is
not permission to skip login or MFA. Configure the edge's trusted upstream IP ranges explicitly,
and discard user-supplied forwarded identity/IP metadata.

Preserve the full set of existing public media, WebDAV/mobile and API exceptions. Do not
automatically attach the middleware to every `*.example.test` host. A browser redirect is
not an appropriate auth method for all clients.

See [operations](../docs/identity-operations.md) for Doppler, backup, physical-device tests,
monitoring and the explicit production cutover gate.

## Published images

For production, wait for the release's **Publish release packages** workflow and download its
`container-images.json`, `browser-image.json` and `code-check-image.json`. The `dashboard` image contains the dashboard, worker, Mira and the browser host. Their Compose commands select the process. The `auth` and `mira-browser-proxy` packages supply the identity service and network proxy. The `code-check` package supplies the isolated code environment with Cargo, Bun and Codex on Main.

For Main, follow the [release deployment procedure](../docs/release-deployment.md)
with the installed project and its [site template](sites/main/compose.yaml).
The commands below use the single-host verification project. Run them only
in an isolated environment with the complete tag-and-digest reference from
the verified manifest.

To verify Auth independently, run

```sh
export HOMELAB_AUTH_IMAGE='ghcr.io/rajohan/homelab/auth:<release-version>@sha256:<auth-digest-from-release>'
docker compose -f deploy/compose.yaml -f deploy/compose.auth-image.yaml pull auth
docker compose -f deploy/compose.yaml -f deploy/compose.auth-image.yaml up -d --no-build --no-deps auth
```

To verify dashboard independently, run

```sh
export HOMELAB_DASHBOARD_IMAGE='ghcr.io/rajohan/homelab/dashboard:<release-version>@sha256:<dashboard-digest-from-release>'
docker compose -f deploy/compose.yaml -f deploy/compose.dashboard-image.yaml pull dashboard
docker compose -f deploy/compose.yaml -f deploy/compose.dashboard-image.yaml up -d --no-build --no-deps dashboard
```

The selected override removes its build definition with Compose's supported `!reset` tag.
It requires its image reference and never requires the other application's image variable.
Use a current Docker Compose supporting `!reset`; the homelab's Compose supports it.
Authenticate to these private packages with a scoped read-only registry credential, not the
release workflow token or an editor's broad personal token.

These commands illustrate artifact selection, **not approval to deploy**. Database provisioning,
migration, policy installation, ingress routing, runtime credentials, backup and approval
follow the [identity operations guide](../docs/identity-operations.md). Publication itself never accesses the
homelab or restarts a service.

## Package metadata before inventory

The inventory collector reads installed versions and existing package lists; publishing
a fresh report does not itself refresh APT metadata. The dashboard considers OS reports
stale when their package-list timestamp is missing or more than 48 hours old.

For an explicitly approved host whose normal `apt-daily` refresh is unavailable,
`20-refresh-metadata.conf` is a per-instance drop-in for
`homelab-update-inventory@<source>.service`. It is one of the [host files](../docs/host-recovery.md#host-files)
and is listed there for each host that has it; `homelab-host host-files --apply` writes
it and reloads systemd. It runs only `apt-get update`
before the existing publisher, never `install`, `upgrade`, service restarts or reboots.
APT must already maintain `/var/lib/apt/periodic/update-success-stamp` through its
standard success hook. Any repository refresh failure prevents a new report.

`/etc/systemd/system/homelab-update-inventory@.service.d/30-retry.conf` is a host file
on inventory publishers, written by `homelab-host host-files --apply`. A failed daily
publication retries after 15 minutes,
up to four times within two hours. The daily timer remains the fallback. Only a
newly collected and accepted report advances the inventory timestamp.

The `+` prefix gives only this fixed APT preparation command its normal root context
(including its own `_apt` privilege drop); the publisher retains its existing sandbox.
This avoids releasing unrelated package-upgrade jobs queued behind incomplete
cloud-init provisioning. It does not repair or resume cloud-init itself. Qualify the
host's APT sources/hooks first, compare installed package versions before and after,
and verify both report and package-list timestamps. Do not install the drop-in globally.

### Isolated browser web access

Main already defines all six proxies in [its site configuration](sites/main/compose.yaml). Follow the [browser network guide](../docs/mira-browser.md#combined-network-access) for the matching network modes. Slots A, E and F provide internet access. B, C and D also reach the configured home networks. The [shared limit](../backend/browser/src/lib.rs) is three simultaneous sessions across the six slots.

For a generic public-only deployment, `compose.browser.yaml` adds the trusted host and six browser slots. Merge it with the dashboard's deployment Compose project so the host can reach the same database. The dashboard, Mira model executor and browser workers do not receive the Docker socket. The browser host alone controls that local engine; a read-only socket mount still permits Docker API mutations and must be treated as host administrative authority.

The overlay requires Docker's `isolated` bridge gateway mode and Compose support for `interface_name` (2.36 or newer). Each slot is internal and has no host bridge address. It contains only its dedicated proxy and, while reserved, one browser. The public-only browser proxies share a separate outbound network, publish no ports and use their immutable, baked configuration. Public IPv4 HTTP/HTTPS on ports 80/443 is supported. IPv6-only sites and other destination ports are deliberately unavailable. TLS remains end to end; the proxy does not intercept certificates.

Squid resolves through 1.1.1.1 and 9.9.9.9 inside its own namespace. Both its address ACL and an independent nftables output policy reject loopback, private, link-local, CGNAT, reserved and multicast destinations, including DNS rebinding and redirects. The firewall permits DNS only to those two resolvers. The startup process installs namespace-local rules, then drops every capability before Squid serves requests. The health check requires that capless process. An unprivileged browser has no direct outbound route, and Chromium's fixed proxy policy includes loopback destinations rather than silently bypassing the proxy.

Use the following steps for the generic public-only overlay.

1. Pull the dashboard image for the Mira role from `container-images.json` and both browser images from `browser-image.json` for the same reviewed release. Keep their immutable digest references. The release publisher publishes only images already qualified in CI.
2. Set `HOMELAB_MIRA_BROWSER_PROXY_IMAGE`, `HOMELAB_MIRA_IMAGE`, `HOMELAB_DOCKER_GID`, `HOMELAB_DOCKER_SOCKET`, `HOMELAB_DASHBOARD_DATABASE_URL`, `HOMELAB_MIRA_FILES_DIR` and `HOMELAB_MIRA_BROWSER_CONFIG`. The config file is nonsecret and must exist before starting the host. Do not pass model/provider credentials to this service.
3. Start only `mira-browser-proxy-a` to `mira-browser-proxy-f` with Compose. Read their immutable container IDs and image IDs with `docker inspect`, and the slot network IDs with `docker network inspect`. The browser worker image ID comes from `docker image inspect` after pulling its published digest.
4. Write the configuration below with those exact IDs and a stable host UUID. Inside the host container the canonical socket path is `/run/docker.sock`. Verify the dashboard database baseline before starting `mira-browser-host`.
5. Start the host, verify its private health check, and qualify a disposable human-granted Chat session before enabling browser access for normal use.

```json
{
    "hostId": "00000000-0000-4000-8000-000000000001",
    "socketPath": "/run/docker.sock",
    "imageId": "sha256:<installed-browser-image-config-digest>",
    "networks": [
        {
            "networkId": "<slot-a-network-id>",
            "proxyId": "<proxy-a-container-id>",
            "proxyImageId": "sha256:<installed-proxy-image-config-digest>"
        },
        {
            "networkId": "<slot-b-network-id>",
            "proxyId": "<proxy-b-container-id>",
            "proxyImageId": "sha256:<installed-proxy-image-config-digest>"
        }
    ]
}
```

One to six slots may be listed, C to F in the same form as A and B. Each carries one browser at a time, with a maximum of three active browsers across the host. A missing `networks` property preserves the existing fully offline mode. The database reserves each configured slot until the original browser's removal is confirmed, including after host crashes. Before start and every two seconds while active, the host checks the exact proxy/image, healthy capless startup, isolated network and absence of other peers or browser routes. Losing that configuration retires the session; input is never replayed.

### Optional local code execution

The trusted browser host dispatches reviewed Homelab source/check/edit jobs on Main. It also supplies an isolated native terminal and file environment when an authorized chat or operator task needs to work on Homelab. Main has its own pause control under Integrations. The worker retains its separate approval policy for fixed checks and automatic improvements. Production directories and credentials stay in their owning services.

1. Pull the qualified Homelab check image for the release and record its local immutable image ID. Start `mira-code-proxy` using `--profile local-code` with this Compose overlay. It uses a separate internal network from all browser slots. Inspect its immutable proxy/image and network IDs as above.
2. Save this nonsecret JSON in an operator-owned file: `{"kind":"main","owner":"<Homelab account ID>","hostId":"<same stable browser-host UUID>","imageId":"sha256:<check-image ID>","egress":{"networkId":"<code-network ID>","proxyId":"<code-proxy ID>","proxyImageId":"sha256:<proxy-image ID>"}}`. Set `HOMELAB_MIRA_LOCAL_CODE_FILE` to its host path and include `compose.local-code.yaml` after `compose.mira.yaml` and `compose.browser.yaml`; it mounts the same file read-only into dashboard, Mira and the trusted host. The existing inline `HOMELAB_MIRA_LOCAL_CODE` remains supported for manual deployments, but must not be combined with the file setting. No socket path or credentials belong in this value. Only the trusted host gets Docker access. The host refuses a mismatched host identity or a reused browser network/proxy.
3. Restart the three services with matching configuration, verify the fresh Main code execution status and enable it explicitly. Changing the host, image or network requires pausing and re-enabling that control. Keep the `local-code` Compose profile during subsequent deployment; the proxy uses the same restart policy as the browser proxies.

The host runs code independently of browser sessions, publishing availability every five seconds; a stale heartbeat prevents execution. The host runs one code job at a time. Main containers have 4 CPUs and bounded temporary storage, which counts as memory. A check has 14 GiB of memory: 8 GiB for its processes and 6 GiB for its temporary storage. A workspace has 8 GiB for both. Checks have a ten-minute deadline. The host renews a check's lease before it creates the container, and every two seconds while the check runs. A renewal that fails because the database is busy or unreachable is retried. No renewal, and no check of the container after it, runs past the lease from the last renewal that succeeded. When the lease cannot be renewed, or the check's result is lost, the host removes the container at once, without waiting for the database. Shutdown interrupts active execution, and the durable queue retains uncertain cleanup for the original host to reconcile. Cleanup continues while paused. Coordinated releases stop new local admissions and wait for active work, result collection and cleanup, preserving queued jobs. Add `localCodeConfigFile` and the code proxy to the [release recipe](../docs/release-deployment.md) so future releases update and back up this file with the browser configuration. Changed immutable bindings still require renewed Main consent, and queued jobs with an old binding return to review. An unconfigured deployment continues operating without local code execution.

For upgrades, stop accepting new browser sessions, allow active jobs to finish or explicitly stop them, and verify cleanup before recreating proxies. Recreating a proxy or network changes its immutable ID: update the nonsecret host configuration before restarting the host. A release notification or image publication alone does not perform this deployment. No production routing or activation is changed by this overlay.

#### Native chat workspace

`compose.local-code.yaml` creates two Docker-managed volumes. Only Mira and the trusted browser host share the private Unix socket. Only the trusted host mounts the checkpoint volume. Neither volume is mounted in a coding guest. This requires the updated Homelab image for the host and guest, and no LAN listener, new account or credential.

The broker prepares one workspace on demand for a running, leased, owner-authorized Main chat or task. Scheduled reports and calendar reminders have no native workspace. A fresh guest checks out the public `rajohan/homelab` repository and installs its locked frontend packages with lifecycle scripts disabled. The host verifies and then disconnects the qualified Docker egress network before restoring user edits or starting Codex. Shell and file operations run offline in `/workspace/repo`. Use Mira's reviewed source tools to inspect upstream updates and its publication flow to send changes to GitHub. A change to dependencies still needs the normal qualified verification build.

After the run, the host saves Git metadata, tracked files and nonignored untracked files together. A conversation resumes its own edits against the original commit. Each source preparation resumes only its own task archive on the current `main` commit. Ignored dependencies and build directories are regenerated. Each archive is limited to 96 MiB. The [workspace retention policy](../docs/mira-runtime.md) covers capacity, active reservations and expiry. An interrupted or oversized save preserves the previous archive. Container exit clears the 4 GiB workspace tmpfs. Loss of the host's Docker stdin connection also stops the guest. The broker checks cancellation, lease ownership and the integration switch while work is running.
