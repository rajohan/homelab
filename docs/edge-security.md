# Edge security

CrowdSec on Edge detects bursts of refused requests against the public apps. The dashboard
shows what it detects under **Incidents → Security** and lets a verified operator choose between
Observe and Block there. Detection and blocking are separate: CrowdSec only detects, and the
host tool on Edge is the only thing that can refuse a request for this feature.

A new installation is in Observe. Nothing is refused until an operator starts a blocking trial
and confirms it.

## What it never touches

- The firewall, source limits, sign-in, rate limits and security headers stay as they are. A
  block is one more refusal in front of selected apps and can never let a request through.
- Auth, the dashboard, every private name, the administration paths of the public apps, SSH, DNS
  and internal traffic cannot be blocked. They are not selectable, and the block route does not
  answer them.
- Nothing is blocked on the host, the router or Cloudflare.
- An exemption only keeps a detection from blocking one address. It opens nothing that sign-in
  or a source limit protects.

## Traffic and what is logged

Requests for the public apps reach Traefik on Edge either through Cloudflare or directly, over
IPv4 and IPv6. Private names are reached from the home network and through Mesh.

- **Through Cloudflare.** Traefik trusts `X-Forwarded-For` only from Cloudflare's ranges in
  `traefik.yml`. The client is the last entry of that header, which Cloudflare writes itself.
- **Directly.** Traefik removes the header from every other peer, so the client is the
  connecting address and a client cannot name itself or anyone else.
- **Mesh and the home network.** These clients arrive from internal addresses. Many Mesh clients
  share one gateway address, so internal addresses are left out of detection and can never be
  blocked.
- **Unknown client.** A log line that does not name one address is dropped by CrowdSec and
  counted as unattributed. Nobody is blocked for it.

Traefik's access log is the only source. It has the client, status, name, route, method, size,
duration and start time of each request for the public apps. It has no path, query, header,
cookie or content, and this feature adds none. The log does not contain responses with status
429, requests for Auth and the dashboard, or private names. The **Coverage** list in the
dashboard names every source as covered or not covered. A source that is not covered is never
shown as zero.

## Detections

| Detection                           | Counts                         | Alerts when one client on one name exceeds |
| ----------------------------------- | ------------------------------ | ------------------------------------------ |
| Repeated sign-in redirects          | Responses with status 302      | 100 faster than one a second               |
| Repeated refused requests           | Responses with status 401, 403 | 20 faster than one every 20 seconds        |
| Repeated requests for missing pages | Responses with status 404      | 40 faster than one every 10 seconds        |

Each detection is a leaky bucket for one client and one name. A name counts as Traefik routes
it: in lower case and without one trailing dot, so `App.Example.Test.` is `app.example.test`. A
single refusal, a few a minute, a cancelled request (status 499) and playback never fill a
bucket. After an alert the same client and name are silent for five minutes, so one burst is one
alert. A request the block route refused is not counted again. The files are under
`backend/host/files/edge/etc/crowdsec`.

CrowdSec's profile produces no decision for any alert, and simulation is on. The host tool reads
alerts about single addresses with `cscli` and never reads decisions, so a decision that is old,
imported, added by hand or cached in CrowdSec has no effect in any mode. An alert about a single
address that is not one of the three detections above is counted as an ignored record. Ranges
and imported lists are not read at all.

CrowdSec numbers its alerts, and Edge remembers the newest one it handled. If CrowdSec's
database is replaced and the numbers start over, Edge counts the alerts made after its last
reading, skips the rest and records the restart in the history.

## Modes

**Observe.** The block route file does not exist, so Traefik cannot refuse anything for this
feature whatever CrowdSec or the saved state contain. Each detection is listed with what would
have happened in Block and why.

**Trial.** Starting a trial needs a security verification from the last five minutes, the public
names to block on, how long one address stays blocked (5 to 60 minutes) and a reason. Edge
refuses unless the guard, the detector, the traffic reader and the address lists below are
current, Traefik answers, and Auth and the dashboard each answer from their own routes before
and after the route file is written. A trial lasts five minutes. Only detections made after
the trial started can block. Earlier ones stay as they were recorded.

**Block.** Confirming needs a new security verification and is refused unless Traefik still
uses the route file, Auth and the dashboard each still answer, and Traefik served at least one
real request on the selected names during the trial. Open the dashboard and one public app
from outside the home network before confirming.

A block names one address, never a range, and always expires. At most 50 addresses are blocked
at a time. Refused requests get status 403 and the header `X-Homelab-Security: blocked`.

These addresses are never blocked: internal and private ranges, addresses that are not one
client, the proxies Traefik trusts, the public IPv4 address the homelab uses, and the /56 around
each global IPv6 address of Edge. If the trusted proxies or the homelab's own addresses are not
known, nobody is blocked. The public IPv4 address is read the way dynamic DNS reads it. The
addresses are refreshed every ten minutes, and every minute while an address is blocked or a new
detection could block one. If that reading fails, the detection is recorded and blocks nobody.
A block on an address that has become protected is lifted at the next run. A reading without a
global IPv6 address keeps the networks of the reading before it.

The mode Traefik enforces is shown apart from the mode that was requested.

## Automatic return to Observe

`homelab-security-guard.timer` runs every 20 seconds and needs only its own directory and the
route file. It removes the route file and lifts every block when:

- a trial was not confirmed within five minutes,
- Edge restarted,
- the agent (`homelab-security-sync.timer`) has not run for 90 seconds,
- the dashboard has not read the status for five minutes,
- the route file differs from the saved state, or a block outlived its expiry,
- the clock on Edge was set back by two minutes or more,
- an activation ended before Traefik confirmed the route,
- the saved state cannot be read,
- the emergency stop is set.

If the guard fails, `homelab-security-failsafe.service` removes the route file without the host
tool. Traefik removes the file before every start, so blocking does not survive a restart or a
crash of Traefik or Edge. The agent returns to Observe when Traefik has not confirmed the route
for two minutes. Every return is recorded with a reason, and none of them turns blocking back
on: an operator has to start a new trial. When the guard acts while another run holds the lock,
the record follows at the next run and names the missing route file as the reason.

When a route file is gone or replaced but Traefik has not yet confirmed that it let go of it,
the status keeps saying Block and the dashboard shows the console command. A new trial is
refused until Traefik has let go.

CrowdSec being stopped or unreachable changes nothing for the apps. Existing blocks expire as
usual, nobody new is blocked, the status names the missing detector and a new trial is refused
until it runs again.

## Emergency stop

On the Edge console, as root or with `sudo`:

```sh
/usr/local/libexec/homelab-host edge-security off
```

It sets the emergency stop and removes the route file using only the local disk. It needs no
dashboard, Auth, Main, network, browser, SSH or CrowdSec, and it does not wait for a run that
holds the lock. A change that is writing the route file at that moment finds the stop and
removes the file again. The emergency stop keeps the feature in Observe, whatever was
requested, until an operator starts a new trial in the dashboard and acknowledges it there. A
trial lifts only the stop the operator was shown: a stop set while the trial starts stays and
ends it.

The command then asks Traefik on loopback about every route file it may still have loaded: the
one on record, earlier ones it has not let go of, and the one the command just removed. It
prints one of three results and fails unless the first one applies:

- **verified.** No selected name answers from a block route.
- **DID NOT ANSWER.** Traefik did not answer every question on loopback, so what it enforces
  could not be measured. The route file is gone, and Traefik has nothing to block with when it
  starts. Run the command again once Traefik answers.
- **STILL ANSWERS FROM THE BLOCK ROUTE.** Traefik keeps its previous routes while it cannot
  read a file in `/etc/homelab-edge/dynamic`. The command names each file there that does not
  parse, and points to Traefik's journal when it finds none. Repair or remove the file, and
  Traefik lets go within seconds. Do not restart Traefik before that. Run the command again to
  see the result verified.

If the stop cannot be recorded because `/var/lib/homelab-security` cannot be written, the
command says so, removes the route file all the same and fails. Nothing writes the route file
while that directory cannot be written.

Without the host tool, this has the same effect on blocking:

```sh
rm -f /etc/homelab-edge/dynamic/homelab-security-block.yml
```

## Recovery

1. On the Edge console run `sudo /usr/local/libexec/homelab-host edge-security off` and read
   what it prints about Traefik.
2. Check from outside that the app answers. A refusal without the header
   `X-Homelab-Security: blocked` does not come from this feature.
3. Open **Incidents → Security** when the dashboard is reachable. History shows what blocked
   and what returned Edge to Observe.
4. Start a new trial only after the cause is understood. The dialog asks you to acknowledge the
   emergency stop.

## Lifting a block and exemptions

Open the block under **Active blocks**. The dialog shows the address, the CrowdSec alert, the
detection and where it is refused. Lifting needs a security verification from the last five
minutes and a reason, and it can add an exemption of up to 24 hours for that address. Edge
holds at most 50 exemptions that have not run out. A further one is refused, and nothing is
changed, until one runs out or is removed. The block can still be lifted without an exemption.

Edge rewrites the route file without the address and asks Traefik which file it uses. The
change is reported as successful only when Traefik confirmed it: it uses the new file, or Edge
is in Observe and Traefik answers from no route file it had loaded. The result lists five checks:
the route file, other blocks for the address, network ranges, caching and whether the detection
can be applied again. The detection behind a lifted block is never applied again. A new burst
from the same address blocks it again unless the address is exempt.

Each change is recorded on Edge with the actor, time, target, reason and outcome, and in the
dashboard's audit log and job history.

## Dashboard and Mira

- `ops_security_overview` reads the stored status and needs `alerts:read`. The dashboard and
  Mira use the same operation, so Mira can explain detections, blocks and history. It returns
  the last status the worker stored and says when it is out of date.
- `ops_security_control` starts a trial, confirms Block, lifts a block and removes an
  exemption. It needs a signed-in operator with a recent security verification.
- `ops_security_observe` returns to Observe. It needs a signed-in operator and no fresh
  verification, because it only removes blocking.

Neither control operation can be granted to an automation account or to Mira, and no schedule,
job or log content can call them. The worker refuses a change that is not a fresh request from
a signed-in operator. A trial or confirmation is refused when the status the operator reviewed
is older than three minutes or the mode changed since.

The worker reads the status once a minute (`security.status`) and stores one snapshot. A change
runs as `security.control` and succeeds only when Edge measured its effect.

## Installation

The release contains everything. Nothing below is done by a release on its own.

1. Update the dashboard and the host tool on Edge as for every release, and apply Edge's host
   files. They contain CrowdSec's configuration, the units and a drop-in for Traefik. The three
   units `crowdsec.service`, `homelab-security-guard.timer` and `homelab-security-sync.timer`
   are staged: applying host files never starts them.
2. Install both programs with [`program-install`](update-management.md#deployment-owned-targets).
   Until they exist, Edge reports neither program and nothing else changes.

    ```sh
    sudo /usr/local/libexec/homelab-host program-install crowdsec VERSION
    sudo /usr/local/libexec/homelab-host program-install cscli VERSION
    ```

3. Start detection in Observe.

    ```sh
    sudo systemctl enable --now crowdsec.service homelab-security-guard.timer homelab-security-sync.timer
    ```

4. Review and apply the guarded sudo rules, which allow the updater account the two verbs
   `edge-security-status` and `edge-security-control`.

    ```sh
    sudo /usr/local/libexec/homelab-host host-files --apply-guarded /etc/sudoers.d/homelab-updater-rust
    ```

5. Set `HOMELAB_DASHBOARD_EDGE_SECURITY=true` for the worker and restart it. Without the
   switch the worker registers neither job, and the page says that Edge security is not set up.
6. The drop-in for Traefik applies from Traefik's next start. Host files list
   `traefik-edge.service` as waiting for a restart until then. Restart it at a quiet moment.

To turn the feature off, return to Observe, remove the worker switch, and run
`sudo systemctl disable --now homelab-security-sync.timer homelab-security-guard.timer crowdsec.service`.

## Updates, compatibility and data sharing

- CrowdSec is free software under the MIT licence. Edge runs the static `crowdsec` and `cscli`
  programs from the release archive on GitHub, as its own unit with a dynamic user. The Debian
  package is not used, because installing it registers the machine with CrowdSec's Central API.
- Both programs are native applications on the **Updates** page. An update is discovered from
  the GitHub release, verified against the published digest, and followed by a health check.
- CrowdSec runs without an account. The configuration has no Central API section, the machine
  is not enrolled in the Console, no hub collection or community blocklist is installed, and the
  unit allows loopback traffic only. No event, address or log leaves Edge. Community blocklists,
  the Console and paid lists would require registration and sharing detections, and are not
  used.
- The feature needs Traefik's file provider with a watched directory and the access log format
  in `traefik.yml`. CrowdSec keeps at most 2000 alerts for seven days in SQLite under
  `/var/lib/crowdsec`.

## Limits

- Edge keeps the last 300 detections, 300 history entries, 72 hours of hourly counts, 50 blocks
  and 50 exemptions under `/var/lib/homelab-security`. The hourly counts include detections
  that are no longer listed. The dashboard stores one snapshot.
- Edge keeps one hourly record for every hour it read the access log through, also an hour
  without a request. The dashboard draws the last 24 hours and marks an hour without a record
  as not read. Hours are left without a record when the log was replaced or held more than
  one run reads, and while Edge could not read it.
- Every change waits until Traefik has confirmed it, which takes a few seconds.
- One run reads the 300 newest alerts about single addresses from the past day.
- Deadlines are times of day. A clock set back by less than two minutes can extend a trial or
  a block by that much.
- Detection sees status codes, not requests. An attack that only produces successful responses
  or is rate limited (429) is not detected here.
- A client behind a shared public address is blocked together with the others behind it for
  the time of the block.
- CrowdSec logs one GeoIP error at start. No GeoIP database is installed and none is needed.
