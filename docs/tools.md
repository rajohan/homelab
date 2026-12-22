# Tools on Main

Use [Applications](applications.md) for current health and [Updates](update-management.md)
for versions. The [Tools project](https://github.com/rajohan/homelab-tools)
contains the deployment inputs. See [Compose operations](stack-publication.md)
for the shared update and publication process.

## Access through Edge

| Service           | Entry point                                     | What to check                                                                |
| ----------------- | ----------------------------------------------- | ---------------------------------------------------------------------------- |
| OpenSpeedTest     | [Speed test](https://speedtest.home.rajohan.no) | Client path through Edge to Main. A run can use significant bandwidth.       |
| IT-Tools          | [Tools](https://tools.home.rajohan.no)          | Private site and static assets. Verify a fresh load and a returning browser. |
| Shlink management | [Links](https://links.home.rajohan.no)          | Web client and the private API under `/rest`.                                |
| Short links       | `https://go.rajohan.no/CODE`                    | Public single-code GET and HEAD redirects only.                              |

The [Tools routes](../backend/host/files/edge/etc/homelab-edge/dynamic/homelab-tools.yml)
require a private client and Homelab Auth for the three management sites.
Check the [access policy](../apps/auth/config/access-policy.homelab.yml)
for the required group. Keep access to the management API and the web
client's generated server configuration equally restricted. Never copy a
client's API key into a ticket or Knowledge. The public redirect route
must stay separate.

The private IT-Tools service-worker update path serves a cleanup script
without an interactive login. The
[server template](https://github.com/rajohan/homelab-tools/blob/main/apps/it-tools/auth-cache-sharevb.conf)
controls cache headers and unregisters the worker. If a browser loops,
compare asset responses, the worker registration and the current login.

## What needs recovery

Shlink keeps links and visits in PostgreSQL on DB. Confirm that the
selected logical backup includes Shlink. Restore the matching Main and
DB configuration and verify the PgBouncer connection with the
[certificate and hostname check](https://github.com/rajohan/homelab-tools/blob/main/apps/shlink/database-tls.global.php)
in place. Check one known redirect and authorized management access.

Shlink uses a separate internal Valkey for cache and shared locks.
It has no published port. Check the [memory limit and eviction policy](https://github.com/rajohan/homelab-tools/blob/main/apps/valkey-shlink/valkey.conf)
and remaining capacity before diagnosing a cache write refusal. This cache
is disposable. OpenSpeedTest and IT-Tools require no application database.
See [host recovery](host-recovery.md) for external configuration and credentials.
