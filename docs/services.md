# Services on Main

Use [Applications](applications.md) for live health and [Updates](update-management.md)
for installed versions. The [Services project](https://github.com/rajohan/homelab-services)
holds the deployment inputs. Follow [Compose operations](stack-publication.md)
for rollout and image publication.

## Follow a playback request

AIOStreams uses StremThru on Main to create stream links. Players request
the link through Edge. The [stream route](../backend/host/files/edge/etc/homelab-edge/dynamic/private-apps.yml)
and [Auth policy](../apps/auth/config/access-policy.homelab.yml) allow matching
GET and HEAD requests under `/v0/proxy/` without an interactive sign-in.
Administration stays private and requires Homelab Auth. A stream URL
carries a credential. Never record the URL or its query in a report.

For a failed stream, distinguish link creation, the Edge route and the
upstream fetch. Verify the forced proxy settings, the Gluetun path and
StremThru health independently. Comet also uses StremThru for store
queries. A healthy proxy does not guarantee a particular stream works.

## Diagnose search and imports

- **Gluetun** supplies the network namespace for Bitmagnet, FlareSolverr,
  Gost and Jackett. Inspect the whole affected group before recreating it.
  Verify each consumer after recovery.
- **Comet** briefly waits for the proxy and Jackett when it starts. After
  the wait it can start with a dependency unavailable. Check readiness,
  search results and rate limits separately. Keep the
  [log filter](https://github.com/rajohan/homelab-services/blob/main/apps/comet/compose.yaml)
  in place. Do not expose indexer credentials while diagnosing a failure.
- **Imports** unpack complete archives on Main. Check the block-device
  mapping in the Comet service against the parent disk of Docker's data
  directory. Confirm the effective write rate in `/sys/fs/cgroup/io.max`
  and completion of an import. Database writes on DB have a separate path.

## Protect state

AIOMetadata, AIOStreams and StremThru share a private cache. Their numbered
databases share one memory budget. Submaker has a separate persistent
Valkey instance. Preserve its append-only data, StremThru's SQLite data
and application state when rebuilding Main. Verify the
[cache](https://github.com/rajohan/homelab-services/blob/main/apps/valkey-cache/valkey.conf)
and [persistent store](https://github.com/rajohan/homelab-services/blob/main/apps/valkey-submaker/valkey.conf)
separately. Check the DB backup selection instead of assuming it includes
every index and cache.

## Update playback configuration

A full AIOStreams template import can overwrite the formatter, exclusions,
failover, resource visibility, catalog choices and tracking integrations.
Take an encrypted recovery copy. Compare the functional changes and apply
only the reviewed differences. Verify the saved result, a real client and
watch-state synchronization before declaring the update complete.
Individual stream failover cannot cover a provider outage.
