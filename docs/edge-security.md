# Edge security

CrowdSec on Edge detects repeated refused sign-ins at Auth and bursts of refused requests
against the public apps. A client whose sign-ins Auth keeps refusing can be blocked. The bursts
are only reported. It can also receive CrowdSec's free community list and the free lists a
CrowdSec Console account subscribes to. The dashboard shows all of it under **Incidents →
Security** and lets a verified operator choose between Observe and Block there. Detection and
blocking are separate: CrowdSec detects and stores lists, and the host tool on Edge is the only
thing that can refuse a request for this feature. CrowdSec runs on Edge and on no other host.

A new installation is in Observe. Nothing is refused until an operator starts a blocking trial
and confirms it.

## What it never touches

- The firewall, source limits, sign-in, rate limits and security headers stay as they are. A
  block is one more refusal in front of selected apps and can never let a request through.
- Auth, the dashboard, every private name, SSH, DNS and internal traffic cannot be blocked. They
  are not selectable, and the block routes do not answer them.
- The administration paths of a public app stay with the private route that answers them, where
  the app has one. Edge reads which names have such a route from Traefik's route file each time
  it writes the block routes. A name without one has no administration path at Edge: a path with
  `admin` or `dashboard` in it is an ordinary page there, and a blocked address is refused on it
  like on any other.
- Nothing is blocked on the host, the router or Cloudflare.
- An exemption only keeps one address from being blocked. It opens nothing that sign-in or a
  source limit protects.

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
- **Counted and blocked.** A detection counts by one IPv4 address, or by the /64 an IPv6 address
  is in. One household or one server holds a whole /64, so a sender that moves to its next
  address is still counted as the same one. A block names one address, IPv4 or IPv6, and never a
  network, so nobody else in that /64 is refused.

Traefik's access log is the only source for local CrowdSec detections. It has the client,
status, name, route, method, size,
duration and start time of each request for the public apps, and of Auth's answer to each
sign-in with a username and password. It has no path, query, header, cookie, username, password
or content, and this feature adds none. The log does not contain responses with status 429, any
other request for Auth, the dashboard, or private names. The **Coverage** list in the dashboard
names every source as covered or not covered. A source that is not covered is never shown as
zero.

### Inspect a request

In **Incidents → Security**, choose a blue bar to see requests for that hour. The red
part opens only the requests Edge refused through a local block or a blocklist. An app's
own 403 is in **Requests** only. Choose **Requests** or **Refused** to switch within the
same hour. With no hour selected, either opens the latest hour with that kind of traffic.

Search the hour by client IP, host, method or HTTP status. Open a row to see the time,
duration, response size, country when available and the source of a refusal. Refresh to
pick up new arrivals. The list reads the log on demand, so it can be newer than the
chart. A warning marks incomplete reads. If fewer entries remain than the chart
counted, the list shows both counts. For example, a request that started before the
first recorded hour can count toward a later hour in the chart. Its log entry always
belongs to the hour it started.

### Incoming threats at the router

**Incidents → Security → UniFi** shows up to 100 incoming IDS/IPS reports from the last
24 hours. **Allowed** and **Blocked** describe the router's action. A packet can trigger
a reputation rule before a TLS connection or HTTP request exists. An allowed packet does
not prove that an application received a request. Return packets describe the network
flow. Missing packet counts stay unknown. IP country here comes from UniFi.

Monitor receives CEF over UDP only at `10.77.20.3:5514` and only accepts the gateway
address `10.77.20.1`. UDP can lose packets and does not authenticate the sender. Reports
are observations only. They cannot start an action, change an exemption or cause a block.
The receiver ignores ordinary firewall events, including IoT discovery. It writes only
the time, public source IP and country code, transport, destination port, router action,
severity, signature ID, signal category and packet counts to the journal. Alloy forwards
these records to Loki under `homelab-unifi-threats`. Neither the raw CEF message nor
the internal destination, payload or device names are stored by the receiver.

The service is installed **disabled**. After operator approval, check the gateway and
Monitor addresses, apply the Monitor files, load the updated Alloy rules and enable
`homelab-unifi-threats.service` on Monitor. In [UniFi System Logging / SIEM](https://help.ui.com/hc/en-us/articles/33349041044119-UniFi-System-Logs-SIEM-Integration)
choose **SIEM Server**, select only the security events needed for intrusion detection
and send CEF to the address above. Keep the datagrams on the management network.
To stop collection, turn off this export and disable and stop the receiver.

Check the receiver's five-minute status in **Logs** on Monitor and compare an incoming
event with the router. A running receiver alone does not confirm delivery. No receiver
update for twelve minutes marks the feed stale. A dash means no count is available.
The receiver reports malformed records and allows ten reports in a burst, then one per second.
**Incomplete** indicates known gaps. A plus after the count means the query reached its
display or log limit.

## Detections

| Detection              | Counts                                            | Alerts when one client exceeds      | Can block |
| ---------------------- | ------------------------------------------------- | ----------------------------------- | --------- |
| Sign-in burst          | Auth's answers with status 401 to a sign-in       | 12 faster than one every 30 seconds | Yes       |
| Failed sign-ins        | The same answers                                  | 5 faster than one a minute          | No        |
| Rapid sign-in failures | The same answers from one IP (CrowdSec Hub)       | 5 faster than one every 10 seconds  | No        |
| Access denied          | Responses with status 401, 403 on one public name | 20 faster than one every 20 seconds | No        |
| Missing pages          | Responses with status 404 on one public name      | 40 faster than one every 10 seconds | No        |

Each detection is a leaky bucket: one for each client at Auth, and one for each client and name
on the public apps. A name counts as Traefik routes it: in lower case and without one trailing
dot, so `App.Example.Test.` is `app.example.test`. A single refusal, a few a minute, a cancelled
request (status 499), a redirect (status 302) and playback never fill a bucket. A redirect is
ordinary traffic: it is the whole answer of a short link, and it is how an app sends a visitor
to sign in. After an alert each local bucket is silent for five minutes, so one burst is one
alert. A request a block route refused is not counted again. The files are under
`backend/host/files/edge/etc/crowdsec`.

Only **Sign-in burst** can block. **Access denied** and **Missing pages** are listed as **Report
only** in every mode, and no block is ever made for them. A status on a public name does not
show who meant the request: a page on any other site can make a visitor's browser ask a public
name for addresses that refuse or do not exist, and the access log has nothing that tells those
requests from the visitor's own. A refused sign-in is different. Auth looks at a username and
password, and can answer status 401, only when the request names Auth or the dashboard as its
`Origin`, the browser does not mark it as sent from another site, and its content is JSON. A
request that a page elsewhere has a browser send fails one of these and is turned away with
status 403 or 415, which no detection counts.

CrowdSec keeps every request of the burst that filled a bucket, with the address each came from.
For an IPv6 client, whose bucket is its /64, Edge reads those and names an address only when it
sent at least a quarter of them, and never for fewer than three. For refused sign-ins that
address is the one blocked. A neighbour in the same /64 that mistyped a password meanwhile is
not, and each of several senders is judged by its own share. When the sign-ins were spread so
thin that no address sent a quarter of them, the detection is listed with the /64 and the result
**No block**, and Edge blocks no one: it does not guess. A reported burst is listed the same
way, by its address or by its /64, as **Report only**. A detection's row shows the requests of
its one address, with a plus when CrowdSec kept only part of the burst. Its details show the
whole alert: the /64, how many requests are kept, how many addresses they came from and how many
this address sent.

Auth answers a sign-in with status 401 when it refuses the username and password. Traefik logs
that answer on the route `homelab-auth-signin`, which matches `POST /api/login` on Auth's name
and nothing else, so a line says that a sign-in was refused and not who tried or with what.
Auth's own limits on sign-in attempts act first: 10 attempts on one account in five minutes and
20 from one client in a minute. An attempt they turn away has status 429 and is not logged. They
count by the client Traefik names to Auth, which is one IPv4 address or the /64 an IPv6 address
is in. A second factor that fails is limited by Auth alone and is not part of this detection. A
client detected at Auth is blocked on the selected public names. Auth and the dashboard still
answer it.

Guessing at one account therefore ends at Auth's limit after ten refusals, below the 12 that can
block. The lower limit reports it: more than 5 refusals faster than one a minute are listed as
**Report only**. No block is ever made for that detection, because a handful of mistyped
passwords from a shared address must not keep anyone from the public apps. The limit that can
block is reached by a client that tries several accounts, and by guessing at one account that
falls on both sides of the end of Auth's five-minute window. Its detection then takes the place
of the report of the same sign-ins, so they are listed once. Refusals slower than one a minute
are not reported here, and Auth's limits are what applies to them.

**Rapid sign-in failures** uses the unmodified
[HTTP Generic BF scenario](https://app.crowdsec.net/hub/author/crowdsecurity/scenarios/http-generic-bf).
Only a 401 on the Auth sign-in route has the required `auth_fail` classification. The
other filters in the upstream file require full HTTP access logs, which Edge does not
collect. The Hub rule counts one IP at a time and waits one minute before reporting
it again. Within the five-minute local window, the details of a matching sign-in
detection show the Hub alert number for that client (IPv4 address or IPv6 /64). This
does not raise the detection count twice or change who can be blocked.

Measured on a test host with Auth's limits in place: fifteen attempts on one account gave ten
refusals and one report. Eighteen attempts over three accounts gave one detection that can
block. Eight refusals from one address, two each on four accounts, gave one report. Three wrong
passwords and then the right one, five refusals in a row, and five with a sixth a minute later
gave nothing.

CrowdSec's profile produces no decision for any alert, and simulation is on. The host tool
reads local scenario alerts with `cscli`. The Hub rule must name a single IP matching the
events. The four local rules name an IPv4 address with `/32` or an IPv6 `/64`. A network of another size
names no client, and nobody is blocked for it. A decision in CrowdSec blocks nothing by being
there: one that was added by hand, imported from a file or left by an earlier setup is counted
as another entry and never enforced, in any mode. Only the addresses of an external list an
operator confirmed are enforced, as described under [External lists](#external-lists). An alert
outside the five detections above is counted as an ignored record.

CrowdSec numbers its alerts, and Edge remembers the newest one it handled and when CrowdSec made
it. If CrowdSec's database is replaced and the numbers start over, Edge counts the alerts made
after its last reading, skips the rest and records the restart in the history. It notices this
when the newest number is lower than the one it remembers, and when that number now belongs to
an alert made at another time.

The agent asks CrowdSec for alerts and for list entries only while CrowdSec's unit runs. A run
with CrowdSec stopped therefore does not wait for CrowdSec's tool to give up, and the status
names the missing detector.

## Modes

**Observe.** The block route file does not exist, so Traefik cannot refuse anything for this
feature whatever CrowdSec or the saved state contain. Each detection is listed with what would
have happened in Block and why, and each request from a listed address is counted as a list hit
that was served.

**Trial.** Starting a trial needs a security verification from the last five minutes, the public
names to block on, the external lists to refuse (none unless selected) and how long one address
stays blocked (5 to 60 minutes). Edge refuses unless the guard, the detector, the
traffic reader and the address lists below are current, Traefik answers, and Auth and the
dashboard pass the [administration check](#three-separate-checks), before and after the route
file is written. A trial lasts five minutes and blocks for real from its start, on the selected
names and with the selected lists. Only a sign-in burst detected after the trial started can
block. Earlier ones stay as they were recorded.

**Block.** **Keep blocking** confirms the trial. It needs a new security verification and is
refused unless Traefik still uses the route file, Auth and the dashboard pass the administration
check again, and at least one selected name answered a request from outside the homelab during
the trial. The dialog lists every selected name with what Traefik served on it during the trial:
requests from outside that were answered, requests from outside that were answered with a
redirect, and requests from the homelab's own networks. A request from inside does not come the
way a visitor's does and is not evidence, and neither is a request that began before Traefik
first confirmed the route. A request is counted once its answer is complete, also when that
takes minutes, as a stream can. A name nobody outside asked for is shown as not tried. The
operator confirms knowing which names those are: the confirmation names exactly them, Edge
refuses it when its own record names others, and the history records which names were tried.
Open the public apps from outside the home network, for example over mobile data, during the
trial.

### Three separate checks

Edge measures three things, and each has its own time on the page. None stands in for another.

- **Block route.** Traefik refuses a request that carries the probe value of the current route
  file, on every selected name and on IPv4 and IPv6. The agent asks again about once a minute
  while Edge blocks. This says which file Traefik uses, and nothing about Auth or the dashboard.
- **Auth and Dashboard routes**, the administration check. Auth and the dashboard are each asked
  through Traefik, on IPv4 and IPv6, with the probe values of the route file. Each has to answer
  its health check `/health/ready` with status 200, its own service name and `ok`, which is what
  Monitor's probes of the same addresses require. Auth's entry `/dashboard` has to lead to the
  dashboard's sign-in page, and that page has to lead to Auth. An error status such as 500 or
  503, a page that is no health answer, another service on the name, any other redirect, a
  refusal by a route of this feature and no answer on one address family all fail the check. It
  runs before and after an activation, at **Keep blocking**, and before and after blocking comes
  back by itself. Nothing else sets its time, and a request to a public app never does. The page
  shows when it last ran and the first answer that was wrong. Nobody signs in for it, so it
  shows that both services are up and reachable past the block route, and not that a sign-in
  succeeds.
- **Outside traffic.** What Traefik served on each selected name to clients outside the homelab
  during the trial, as described under **Block** above.

A failed administration check before an activation leaves Edge in Observe, and one before
blocking comes back keeps Edge waiting until it passes. Once the route file is live, and at
**Keep blocking**, a failure returns Edge to Observe, blocking does not come back by itself, and
the history names the answer.

Three durations are separate. **Block** as a mode has no end: it lasts until an operator returns
to Observe, the emergency command is used or a check fails. A block of one address that a
detection caused lasts the block time of the terms, 5 to 60 minutes. An address on a selected
external list is refused for as long as the list names it.

A block names one address, never a range, and always expires. Traefik matches the address as the
connecting peer and, behind Cloudflare, as the last entry of `X-Forwarded-For` in every way that
address can be written. Edge ends it 20 to 40 seconds before the time it was given, at a run of
the agent, so that Traefik serves the address again before that time. At most 50 addresses are
blocked at a time. Refused requests get status 403 and the header `X-Homelab-Security: blocked`.

These addresses are never blocked, whether a detection or a list names them:

- internal and private ranges: `127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`,
  `100.64.0.0/10`, `169.254.0.0/16`, `::1`, `fc00::/7` and `fe80::/10`,
- addresses that are not one client: `0.0.0.0/8`, `192.0.0.0/24`, `198.18.0.0/15`,
  `224.0.0.0/3`, `::`, `64:ff9b::/96` and `ff00::/8`,
- the proxies Traefik trusts,
- the public IPv4 address the homelab uses, and the /56 around each global IPv6 address of Edge.

The homelab's own addresses count as known for 30 minutes after they were last read. If they or
the trusted proxies are not known, nobody new is blocked, and an Edge that blocks returns to
Observe and brings blocking back once they are known again. The public IPv4 address is read the
way dynamic DNS reads it. The addresses are refreshed every ten minutes, and every minute while
an address is blocked or a new detection could block one. If that reading fails, the detection
is recorded and blocks nobody. A block on an address that has become protected is lifted at the
next run, and a listed address that has become protected leaves the route at that run. A reading
without a global IPv6 address keeps the networks of the reading before it.

## Wanted and enforced

Edge keeps what an operator confirmed, which is the names, the detection that can block, the
lists and the block time, apart from what Traefik enforces right now. The page shows the mode
Traefik enforces right now at its top, and **Mode details** shows what was requested, by whom
and when, whether blocking comes back by itself, and the confirmed terms. The mode at the top
names what Traefik can refuse: while a route file is written or removed it says Block, a few
seconds before the first refusal and until Traefik has confirmed that it refuses nothing. When
Edge does not answer, the page says **Unknown** and shows the last status it has with its time,
which is no evidence that nothing is blocked.

A block route never survives a start of Traefik: its unit removes the file before every start.
After an ordinary interruption Edge is therefore in Observe first. The agent then brings the
confirmed terms back by itself once everything an activation checks passes again: the guard, the
detector, the traffic reader and the address lists are current, the dashboard has read Edge in
the last five minutes, Traefik answers and has let go of every earlier route file, and Auth and
the dashboard each answer from their own routes before and after the new route file is written.
Only blocks that have not run out come back, each until the expiry it had, and only sign-in
bursts detected from then on can block. The history records the return of blocking with the
cause of the interruption and who had confirmed the terms.

Blocking comes back this way after Edge restarted, after Traefik restarted, after the agent
stopped running, after the dashboard lost contact with Edge, after the addresses that are never
blocked could not be read, and after Traefik stopped confirming the route or did not confirm a
changed one.

Blocking does not come back by itself, and needs a new trial and confirmation, after any of
these:

- the emergency stop,
- an operator's return to Observe,
- a trial that ended without confirmation,
- a state Edge cannot explain: a clock that was set back, a route file that differs from the
  saved state, a saved state that cannot be read or names blocking without its terms, a block or
  a listed address that outlived its expiry, or an activation that ended before Traefik
  confirmed the route,
- Auth or the dashboard not answering from its own route once the route file was back,
- the agent not having run for more than 15 minutes, as after a shutdown or a restore from a
  backup,
- checks that do not pass within 30 minutes, or three attempts that Traefik did not confirm.

The emergency stop and an operator's return to Observe also end the wish to block. In every
other case Block stays wanted. While the wanted and the enforced mode differ, the page shows the
reason, since when, and either what Edge is waiting for or that a new trial is needed, and the
alert `EdgeSecurityBlockNotEnforced` fires after ten minutes. While Edge waits to bring blocking
back, the page lists the blocks Edge keeps for it under **Kept blocks**, each marked Kept and
not refused now, and a kept block can be dropped by itself so that it does not come back. **Stay
in Observe** on the page withdraws the confirmed terms and drops the blocks Edge kept for them,
so blocking does not come back by itself.

## Automatic return to Observe

`homelab-security-guard.timer` runs every 20 seconds and needs only its own directory and the
route file. It removes the route file when:

- a trial was not confirmed within five minutes,
- Edge restarted,
- the agent (`homelab-security-sync.timer`) has not run for 90 seconds,
- the dashboard has not read the status for five minutes,
- the route file differs from the saved state, or a block or a listed address outlived its
  expiry,
- the clock on Edge was set back by two minutes or more,
- an activation ended before Traefik confirmed the route,
- the saved state cannot be read,
- the emergency stop is set.

A change an operator asks for and every run of the agent make the same checks first, so neither
writes a route file where the guard would have removed one. The agent also takes a block out of
the route as soon as it has run out, before it reads CrowdSec. If the guard fails,
`homelab-security-failsafe.service` removes the route file without the host tool. The agent
returns to Observe when Traefik has not confirmed the route for two minutes. Every return is
recorded with a reason. When the guard acts while another run holds the lock, the record follows
at the next run and names the missing route file as the reason.

When a route file is gone or replaced but Traefik has not yet confirmed that it let go of it,
the status keeps saying Block and the dashboard shows the console command. A new trial is
refused, and blocking does not come back, until Traefik has let go.

CrowdSec being stopped or unreachable changes nothing for the apps. Existing blocks and listed
addresses expire as usual, nobody new is blocked, the status names the missing detector and a
new trial is refused until it runs again.

## Emergency stop

On the Edge console, as root or with `sudo`:

```sh
/usr/local/libexec/homelab-host edge-security off
```

It sets the emergency stop and removes the route file using only the local disk. It needs no
dashboard, Auth, Main, network, browser, SSH or CrowdSec, and it does not wait for a run that
holds the lock. A change that is writing the route file at that moment finds the stop and
removes the file again. The emergency stop overrides what was confirmed: it withdraws the
confirmed terms and the wish to block, and it keeps the feature in Observe until an operator
starts a new trial in the dashboard and acknowledges the stop there. The status names a stop by
the moment it was set, and the trial names the stop the operator was shown. It lifts that stop
and no other: a stop set after the operator looked, or while the trial starts, stays and ends
the trial. A stop that was being lifted when Edge lost power is still set afterwards.

The command then asks Traefik on loopback about every route file it may still have loaded: the
one on record, earlier ones it has not let go of, and the one the command just removed. It
prints one of three results and fails unless the first one applies:

- **verified.** No selected name answers from a block route.
- **DID NOT ANSWER.** Traefik did not answer every question on loopback, so what it enforces
  could not be measured. The route file is gone, and Traefik has nothing to block with when it
  starts. Run the command again once Traefik answers.
- **STILL ANSWERS FROM THE BLOCK ROUTE.** Traefik keeps its previous routes while it cannot read
  a file in `/etc/homelab-edge/dynamic`. The command names each file there that does not parse,
  and points to Traefik's journal when it finds none. Repair or remove the file, and Traefik
  lets go within seconds. Do not restart Traefik before that. Run the command again to see the
  result verified.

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
2. Check from outside that the app answers. A refusal without the header `X-Homelab-Security`
   does not come from this feature.
3. Open **Incidents → Security** when the dashboard is reachable. History shows what blocked and
   what returned Edge to Observe.
4. Start a new trial only after the cause is understood. The dialog asks you to acknowledge the
   emergency stop.

## Lifting a block and exemptions

Open the block under **Local blocks**. The dialog shows the address, the detection and alert
behind the block, when it runs out and where it is refused. It acts on that block only: when
another block has taken over the address or the block has run out meanwhile, the dialog says so
and cannot be sent. Lifting needs a security verification from the last five minutes.
You can exempt that address for up to 24 hours or until an operator
removes it. Edge holds at most 50 exemptions that are in force. A further one is refused, and
nothing is changed, until one runs out or is removed. A block can still be lifted without an
exemption.

A list names its addresses again at every reading, so an address on an enforced list is lifted
with an exemption and never without one. Open it under **List hits** and choose **Exempt**. The
exemption outlives every later reading of the list, and it ends when it runs out or an operator
removes it. An address can be on several lists. It needs the exemption as long as one of the
enforced lists names it, and its requests are counted for that list. Once the exemption runs out
or is removed, the lists refuse the address again the next time Edge writes their part of the
route, which is within about five minutes.

Edge rewrites the route file without the address and asks Traefik which file it uses. The change
is reported as successful only when Traefik confirmed it: it uses the new file, or Edge is in
Observe and Traefik answers from no route file it had loaded. The result lists five checks: the
route file, other blocks for the address, network ranges, caching and whether the detection can
be applied again. The detection behind a lifted block is never applied again. New refused
sign-ins from the same address block it again unless the address is exempt.

Edge records who made each change, when, the target, the action and its outcome. The dashboard
fills in the details from the confirmed choice, such as the exemption duration. Automatic
changes include the reason Edge acted. The dashboard also keeps an audit log and job history.

## External lists

Without a connection to CrowdSec's Central API Edge holds no list, CrowdSec's unit reaches
loopback only, and nothing in this section applies. Everything else works the same with and
without the connection.

CrowdSec checks the community list and Console subscriptions about every two hours.
On startup it can skip the download if the last fetch was less than 90 minutes ago or was
interrupted. **Reconnect** restarts CrowdSec to sign in again. It cannot force a download.
After disconnecting and reconnecting, lists can stay empty until the next scheduled fetch.

**External lists** shows when Edge last checked the local copy. Edge reads CrowdSec every five
minutes. **Blocklists** shows sources with unexpired entries at that read. A subscription with
no entries has no row. The community list is tailored to enabled scenarios and can be empty.
The bundled Hub scenario is recognised by CrowdSec independently of signal sharing.
Its presence does not guarantee a particular list size.
Edge shares no detections and qualifies for the Lite edition. A list's update time reflects
changes received by CrowdSec. Only bans for single addresses can take effect. Ranges and
other entries are counted separately.

**Observe only** lists can produce **List hits** on public apps without refusing requests.
Protected and exempt addresses are excluded. **Would block** covers local detections.
In Observe the eligibility counts assume all lists are selected. During a trial or in Block
only lists marked **Block enabled** enter the calculation. A trial selects both the lists and
the public apps they cover. New lists stay in observation until selected in a new trial.

The addresses of the confirmed lists share one route in the block route file, beside the route
for the addresses Edge blocked itself. The rule is a prefix tree over the addresses, so Traefik
holds two routes however many addresses are listed. Refused requests get status 403 and the
header `X-Homelab-Security: listed`. At most 20,000 addresses are enforced: the community list
first, then the subscribed lists by name. The page says how many were left out. A list hit and a
local block are shown apart, with the list or the detection behind each.

- An entry leaves the route within five minutes of its own expiry, whether or not CrowdSec or
  the Central API can be reached. The guard returns Edge to Observe if one stays longer.
- What a new reading adds or removes is written to the route at most every five minutes. An
  address that becomes protected, or that an operator exempts, leaves at once.
- While CrowdSec or the Central API is unavailable, the entries Edge holds stay enforced until
  each runs out, and nothing is added.

### IP country

Detection, list hit and block details can show the estimated country of one public IP.
Search by country name or two-letter code. The location describes the network, which
can be a VPN or a relay. It never changes the detection, protection or blocking rules.
There is no estimate for an entire IPv6 prefix, a protected sender or missing data.

The dashboard displays the country name with a locally served flag for both Edge and
UniFi. [Twemoji](https://github.com/twitter/twemoji) artwork by Twitter and contributors
is licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The [TalkJS flag subset](https://github.com/talkjs/country-flag-emoji-polyfill) of
[Twemoji Mozilla](https://github.com/mozilla/twemoji-colr) supplies the glyphs.

While CrowdSec is connected, the worker fetches the public
[DB-IP Country Lite](https://db-ip.com/db/download/ip-to-country-lite) table for the
UTC month. It checks the compressed size, record format and continuous coverage of both
address families before using it. The worker keeps the table in memory and looks up IPs
locally. No IP from a detection or log is sent to DB-IP. On a download failure the
worker can use the previous month's table and retries after six hours. The Edge check
never waits for the download. IP geolocation by [DB-IP](https://db-ip.com/),
licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

### Connecting

**Connect** under **External lists** needs a security verification. The host tool
opens CrowdSec's unit to the network with a drop-in, has CrowdSec's own tool register Edge as a
machine with the Central API, and starts CrowdSec again. The registration is a machine name and
a password that CrowdSec's tool makes up. The tool writes them in the directory of that one
call, which only root and CrowdSec's account can enter, and the host tool moves them to
`/var/lib/crowdsec` on Edge, readable only by CrowdSec's account. The host tool never prints or
records either, and they reach neither Git, the dashboard nor a browser. A connection that could
not be made leaves no registration and no drop-in.

`/var/lib/crowdsec` belongs to the account CrowdSec runs as. Whatever the host tool puts there
as root is written beside its place and renamed over it, and what it reads there as root is
never a link or a pipe, so a CrowdSec that was taken over can neither point root at another file
nor keep it waiting. No CrowdSec account is needed, and nothing is paid for.

The host tool never runs CrowdSec's own tool as root to ask CrowdSec anything or to read its
state. Each such call, for alerts, list entries, the health check and the registration, runs as
the account of the CrowdSec that is running, in a directory under `/run/homelab-security` that
root makes for that call and removes after it. The directory holds this release's configuration
and a sign-in to CrowdSec's local API. The name and password in it come from the file CrowdSec
writes at each start. The address does not: it is always `http://127.0.0.1:8743`. When
CrowdSec's file names another address, nothing is run, detection is shown as unavailable, and
the step **CrowdSec answers its command line tool** under **Setup** says so. **Run setup**
starts CrowdSec again, which writes the file anew. So nothing CrowdSec's account writes can send
a local call to another address or have root run a program on its files. Only **Connect** and
the Console enrolment reach outside Edge, and each is an action an operator starts. One thing
root does with the two programs, as with every native application: the inventory, the setup and
an update ask each for its version. That opens nothing in `/var/lib/crowdsec` and no connection.

While connected CrowdSec sends this to the Central API, and nothing else:

- its sign-in: the machine name, its password and the names of Edge's detections,
- a usage report: its version, the machine name `edge` and when it was last active,
- the requests for the community list and for the file of each subscribed list.

It sends no alert, decision, address, event or log line. Sharing of detections is off in
`config.yaml`, every Console option in `console.yaml` is off, and the report of what was blocked
is off. CrowdSec's service sees the public address Edge calls from.

CrowdSec does not start when it holds a registration and cannot sign in. So the registration is
kept in a file of its own, and a step before every start of CrowdSec gives that start the
registration only when the Central API accepts the sign-in. Otherwise CrowdSec starts without it
and detects as usual. The agent starts CrowdSec again once the Central API accepts a connection:
first after two minutes, then less often, up to once an hour. **Reconnect** does the
same on request. A CrowdSec that stops by itself while it holds the registration is started
without it at the agent's next run, also after systemd has given up starting it, and gets the
registration back the same way. A CrowdSec an operator stopped stays stopped. The page shows
whether Edge is registered, whether this run of CrowdSec is signed in, when that was last
checked and when the lists were last read.

### Console account

Subscribing Edge to further free lists needs a CrowdSec Console account, whose free plan allows
a few subscriptions. Edge joins an account without a key being typed or stored. On the Edge
console:

```sh
sudo /usr/local/libexec/homelab-host edge-security enroll
```

CrowdSec's tool prints a link. Open it in a browser that is signed in to the Console, accept
Edge there, and choose **Reconnect** under **External lists** on the page. Every sharing option
stays off, so the Console receives no alert or decision of Edge: CrowdSec's tool writes its
Console options to a copy that is thrown away, and the file CrowdSec reads stays as the release
ships it. The command runs CrowdSec's tool as CrowdSec's own account, in a systemd unit of its
own with the limits of CrowdSec's unit, and never as root. A link in `/var/lib/crowdsec`
therefore leads the tool nowhere that account could not go itself. Lists are subscribed to in
the Console and arrive at CrowdSec's next reading.

### Disconnecting

**Disconnect** first takes the lists out of the route and out of the confirmed terms and deletes
their entries from Edge. It then removes the registration and the drop-in, the drop-in whatever
becomes of the other steps, starts CrowdSec again so that it reaches loopback only, and deletes
the entries of every list from CrowdSec. If a later step fails, the lists are already out of
force, and disconnecting again finishes the rest. Blocking for Edge's own detections stays as it
was. The machine stays known to the Central API, and in a Console account, until it is removed
there or left unused.

## Dashboard and Mira

- `ops_security_overview` reads the stored status and needs `alerts:read`. The dashboard and
  Mira use the same operation, so Mira can explain detections, blocks, list hits and history. It
  returns the last status the worker stored and says when it is out of date.
- `ops_security_router` reads the separate UniFi reports and receiver status from Loki.
  It requires `logs:read`. The Edge controls do not depend on this log source.
- `ops_security_requests` requires `logs:read` and returns up to 50 rows at a time for
  one of the 24 chart hours. Dashboard and the worker share a private Unix socket
  (`HOMELAB_EDGE_REQUESTS_SOCKET`). Only the worker connects to Edge. A regular status
  check must first confirm that the host tool can read requests. The read scans at most
  48 MiB of uncompressed log data for up to four seconds, including rotations. It neither
  stores a second log nor renews the safety heartbeat.
- `ops_security_control` starts a trial, confirms Block, lifts a block, removes an exemption,
  runs the setup, connects and disconnects the Central API, and decides what happens to the
  exemptions of an earlier installation. It needs a signed-in operator with a recent security
  verification.
- `ops_security_observe` returns to Observe. It needs a signed-in operator and no fresh
  verification, because it only removes blocking.

Neither control operation can be granted to an automation account or to Mira, and no schedule,
job or log content can call them. The worker refuses a change that is not a fresh request from a
signed-in operator. A trial or confirmation is refused when the status the operator reviewed is
older than three minutes or the mode changed since.

One change runs at a time. While one runs, another is refused, except a return to Observe: it is
accepted and carried out as soon as the running change ends, which takes eight minutes at most.
The setup, **Connect** and **Disconnect** wait for a download or for CrowdSec to start. Edge's
agent and guard keep running meanwhile, and the emergency stop never waits.

The worker reads the status once a minute (`security.status`) and stores one snapshot. A change
runs as `security.control` and succeeds only when Edge measured its effect.

## Installation

The release contains everything, and no file is edited by hand. The approvals below set the
feature up on a new Edge, and each can be repeated.

1. Update the dashboard and the host tool on Edge as for every release.
2. Under **Updates → Configuration**, check Edge and apply its host files. They contain
   CrowdSec's configuration, the units, the drop-in for Traefik and the route that logs Auth's
   answer to a sign-in. Applying them starts nothing: `crowdsec.service`,
   `homelab-security-guard.timer` and `homelab-security-sync.timer` are staged.
3. In the same place, review the sudo rule of the updater account under **Manual approval
   required** and choose **Approve and install**. It allows the two verbs `edge-security-status`
   and `edge-security-control`.
4. Open **Incidents → Security**, choose **Run setup** and complete security verification.
5. Check Monitor under **Updates → Configuration**, apply its host files and load the alert
   rules as described under [Alerts](#alerts).

Until step 3 is done the page says **Set up Edge security** and names the step that is missing.
This is an ordinary state and not a failure. The dashboard does not ask Edge for its status
before the configuration it last read for Edge is at most two hours old, comes from this
release's host tool and shows the sudo rule as applied. So an Edge that is not prepared yet
causes no failed job and no alert. Once those hold, the status is read every minute without
anything to turn on. After Edge has answered once, a reading that fails is a failed job as on
every other host, and `HomelabWorkerJobFailed` covers it.

From its first answer the page shows **Setup**: a list of what the feature needs, what is in
place and who can provide the rest. **Run setup** is offered once the host files are in place.
The setup installs `crowdsec` and `cscli` from the newest release on GitHub when neither is
installed, or brings a missing one to the version of the other. It has systemd read the units,
enables and starts the three units and waits until CrowdSec answers its tool. It does only what
is missing, so it can be run again after an interruption and on a host that is half set up, and
it never turns blocking on. It starts CrowdSec also after systemd has given up starting it, and
it takes back an update of the two programs that was cut short. A setup that was interrupted
while it fetched the release leaves nothing in the way: the next run removes what was staged and
installs a program whose file or link is missing.

The drop-in for Traefik applies from Traefik's next start, which is the only moment it acts. The
same page lists `traefik-edge.service` under **Service restart required** until then.

### What takes effect when

| Step                                 | Takes effect                                                                                                                                                     | To take it back                                                                                                                                                                                                                                                                                                         |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Release of the dashboard             | The **Security** section exists and names the step that is missing. Nothing runs on Edge.                                                                        | Nothing to take back.                                                                                                                                                                                                                                                                                                   |
| Host tool on Edge                    | The tool knows the verbs. Nothing calls them yet.                                                                                                                | Nothing to take back.                                                                                                                                                                                                                                                                                                   |
| Edge's host files                    | Configuration and units are on disk and staged. The route that logs Auth's sign-in answers is live at once. Traefik's drop-in applies from Traefik's next start. | With the earlier release the same page puts Traefik's route file back, and Auth's sign-in answers are no longer logged. The files only this release has stay on disk and do nothing once the feature is turned off.                                                                                                     |
| The updater's sudo rule              | The dashboard can read the status and send changes. It starts reading within a minute.                                                                           | Not from the dashboard: it offers no **Restore previous** for this rule, because its earlier copy would lock the dashboard out of Edge. **Return to Observe** stops blocking without any change to it. Putting the earlier rule back is a manual step for an operator on Edge, together with a release that matches it. |
| **Run setup**                        | CrowdSec, the agent and the guard run. Edge detects in Observe and refuses nothing.                                                                              | The `systemctl disable --now` line below.                                                                                                                                                                                                                                                                               |
| Monitor's host files and vmalert     | The four alert rules are evaluated.                                                                                                                              | By hand on Monitor: remove the rule file and start vmalert again. Left in place, the rules count a feature that is turned off as off.                                                                                                                                                                                   |
| A trial, then **Keep blocking**      | Traefik refuses blocked and selected listed addresses on the selected names, from the start of the trial.                                                        | **Return to Observe**, or `edge-security off` on the Edge console.                                                                                                                                                                                                                                                      |
| **Connect** under **External lists** | CrowdSec may reach the Central API and receives lists. Nothing is refused for a list until a trial selects it.                                                   | **Disconnect**.                                                                                                                                                                                                                                                                                                         |

To turn the feature off, return to Observe, disconnect the Central API if it is connected, and
run `sudo systemctl disable --now homelab-security-sync.timer homelab-security-guard.timer
crowdsec.service` on Edge. The page then shows the setup as open, and the alert rules count the
feature as turned off, not as failing.

## Replacing Edge or Main

The wanted setup is in the release: configuration, units, routes, sudo rules and alert rules are
host files, and the two programs are installed by the setup. What an operator decided is kept in
two places.

- **On Edge**, under `/var/lib/homelab-security`: the mode, the confirmed terms, blocks,
  exemptions, history and counts. CrowdSec's alerts, its lists and the registration with the
  Central API are under `/var/lib/crowdsec`. A backup of Edge holds both.
- **In the dashboard's database**: the last status, and a record of the operator's choices for
  the installation it came from, which is the exemptions that are in force with their reasons,
  and the names, lists and block time that were last confirmed. No block and no registration is
  kept there. The record follows the database's backups.

**A new, empty Edge.** Follow [Installation](#installation). The new installation starts in
Observe. The page shows that the dashboard holds choices of an earlier installation and asks
once what to do with its exemptions: **Restore** hands Edge those that have not run out, with
their expiry and reason, and **Discard** puts them aside. A restored exemption counts at once.
If Edge already blocks, a block on a restored address is lifted and the route file is written
again without it, and the restore is reported as successful only when Traefik confirmed that
file. If Traefik does not confirm it, Edge returns to Observe. The earlier names, lists and
block time are filled in when a trial is started, and blocking still needs the trial and its
confirmation. No block is replayed. The Central API is connected again from the page, which
registers a new machine. The earlier one can be removed in the Console.

**An Edge restored from a backup.** The saved state comes back with the exemptions, the history
and the registration. Its last run is more than 15 minutes old, so Edge is in Observe without
confirmed terms, blocks that ran out are gone, and blocking needs a new trial and confirmation.
An emergency stop that was set stays set.

**A replaced Main or a restored database.** Nothing changes on Edge. While the worker does not
read Edge for five minutes, Edge returns to Observe. Blocking comes back by itself when the
worker reads Edge again within 30 minutes and every check passes. After that it needs a new
trial. If the database lost the record, the next reading of Edge writes it again.

These steps need a person every time: applying the host files of Edge and Monitor and the
guarded sudo rule, restarting vmalert, running the setup, deciding about earlier exemptions,
starting and confirming a trial, and, for lists, connecting the Central API and accepting Edge
in a Console account.

## Updates, compatibility and data sharing

- CrowdSec is free software under the MIT licence. Edge runs the static `crowdsec` and `cscli`
  programs from the release archive on GitHub, as its own unit with a dynamic user. The Debian
  package is not used, because installing it registers the machine with CrowdSec's Central API.
- Both programs are native applications on the **Updates** page. They come from one release and
  share one database, so an update of either brings both to that release. The archive is
  verified against the published digest. CrowdSec is then started again and its tool must sign
  in to it. When it does not, both programs return to the versions they had and CrowdSec is
  started with those. A program that cannot be returned, for example on a full disk, keeps the
  new version its stable path leads to, so the path never leads nowhere. Such an update, and one
  that is cut short before the check, for example by a restart of Edge, leaves a record beside
  the programs. The page then shows it under **Setup**, and the setup or the next update first
  returns both programs to the versions they had. An update that would take the other program
  back to an older release is refused.
- Without a connection to the Central API no event, address or log leaves Edge, and CrowdSec's
  unit allows loopback traffic only. What a connection sends is listed under
  [Connecting](#connecting). The release includes one Hub scenario and its index entry.
  Source dependencies tracks its version. There is no separate Hub update on Edge.
- The configuration in the release needs CrowdSec 1.8.3 or later. It turns off a profiling
  listener that those versions open on loopback, and earlier versions do not start with that
  setting.
- The feature needs Traefik's file provider with a watched directory and the access log format
  in `traefik.yml`. CrowdSec keeps at most 2000 alerts for seven days in SQLite under
  `/var/lib/crowdsec`.

## Alerts

Edge publishes the state of the feature through the node exporter, and the rule group
`homelab-edge-security` in `edge-security-rules.yml` on Monitor alerts on it:

- `EdgeSecurityBlockNotEnforced`: Block was confirmed and Edge has been in Observe for ten
  minutes.
- `EdgeSecurityAgentStale`: a timer of the feature is on and the agent has not run, or its
  numbers have not reached Monitor, for about ten minutes: one minute for collection and nine of
  waiting. It ends by itself once the agent runs again.
- `EdgeSecurityDetectorUnavailable`: Edge has not been able to read CrowdSec's detections for 15
  minutes.
- `EdgeSecurityListsUnavailable`: CrowdSec is registered and has run without the connection, or
  its lists could not be read, for an hour.

An Edge where the feature is not set up, or where both timers were stopped as described under
[Installation](#installation), alerts on none of them. A timer that is on, or that failed, with
no run of the agent is the failure the second rule is for, also when Edge's numbers are missing
altogether. The other three need a run of the agent in the last ten minutes, so old numbers left
on disk alert on nothing.

The rules are a host file of Monitor. Applying Monitor's host files validates the file with
`vmalert -dryRun` before it is written. Automatic rule reloading is disabled on Monitor, so
**Updates → Configuration** then lists `vmalert.service` under **Service restart required**:
choose **Restart** there. The file on disk is not the evidence. Afterwards confirm that vmalert
evaluates the group: **Incidents → Monitoring rules** lists the four rules above, and on Monitor
`curl -s http://127.0.0.1:8880/api/v1/rules` names the group `homelab-edge-security` with four
rules.

## Limits

- Edge keeps the last 300 detection rows, 300 history entries, 72 hours of hourly counts, 50
  blocks, 50 exemptions and the 100 listed addresses that asked most recently under
  `/var/lib/homelab-security`. One alert about an IPv6 /64 can give several detection rows, one
  for each address it names, so the list can hold more rows than the chart counts alerts. The
  hourly counts are of alerts, each once, and include alerts whose rows are no longer listed.
  The dashboard stores one snapshot and one record of the operator's choices.
- **Last 24 hours** distinguishes an hour with zero requests from one that Edge did not read.
  When the access log rotates, Edge finishes reading `access.log.1` and follows both files
  until Traefik writes to the new log. **Incomplete logs** marks a possible gap if Edge cannot
  match or finish the old file or if more than 8 MiB arrived between reads. The warning stays
  visible while the affected hour is in the chart.
- Every change waits until Traefik has confirmed it, which takes a few seconds. The setup can
  take a few minutes, and **Connect** and **Disconnect** up to three. While such a step runs,
  the dashboard reads no status, and Edge counts it as present for as long as the dashboard
  waits for that step: eight minutes for the setup and five for **Connect** and **Disconnect**.
  If the dashboard is lost during such a step while Edge blocks, Edge therefore returns to
  Observe five minutes after the step's last minute and not five minutes after the loss, which
  is up to 12 minutes for the setup and 9 for a connection change. A trial still ends at its own
  time, and the emergency stop does not wait for anything. When Edge cannot record how such a
  step ended, because another change held its record for a minute, the page says that the result
  was not recorded. The step itself has run, and the setup list and the connection show what is
  in place.
- One run reads the 300 newest alerts of the past day.
- Deadlines are times of day. A clock set back by less than two minutes can extend a trial or a
  block by that much.
- A trial that nobody confirms ends at the guard's first run after its five minutes, which is up
  to 20 seconds later.
- Detection sees status codes, not requests. An attack that only produces successful responses
  or is rate limited (429) is not detected here.
- A client behind a shared public address is blocked together with the others behind it for the
  time of the block.
- A burst of refused requests or missing pages on a public name is reported and blocks nobody,
  because a page on another site can make any visitor's browser send one. A scanner that only
  probes the public apps is therefore not blocked by Edge's own detections. The apps' own
  controls, the source limits and the confirmed lists are what applies to it.
- Refused sign-ins that are spread over four or more addresses of one IPv6 /64, none of which
  sent a quarter of them, are detected and listed, and Edge blocks nobody for them. Auth's
  limits are what applies to such a sender, and to one that moves between /64 networks.
- The route for external lists matches a listed IPv6 address in its shortest writing, in either
  case, which is how the addresses in Edge's access log are written. The route for local blocks
  matches every writing.
- A list is somebody else's judgement. An address on it is refused on the selected names without
  having done anything here, until it leaves the list or is exempted.
- A listed address can be refused for up to five minutes after its entry ran out or the list
  dropped it.
- CrowdSec can log missing `GeoLite2-City.mmdb` at startup. Its rules here
  do not depend on that database. The dashboard uses DB-IP for Edge
  detections and the router's country code for UniFi events.
