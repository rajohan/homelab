# Mira computer driver

## Shared Windows app

Homelab for Windows opens the deployed dashboard at
`https://dashboard.home.rajohan.no/mira` in Microsoft WebView2. Chat, Tasks,
Automations, files, browser controls and Settings are the same React application
and server workflows used by the website. The existing Homelab sign-in flow stays
inside the dashboard and Auth origins; the shell does not extract cookies, OAuth
codes or account tokens. Browser cookies live in the current Windows user's
`LocalAppData/Homelab/MiraComputer/WebView2` profile, outside versioned application
files, so upgrades keep the sign-in. Sign out in the shared account menu as on web.

Pairing is optional for Chat and other server work. In Windows, Settings > Connections > Computers
also shows local connection status and Connect, Stop, Update app and
Remove pairing. After creating a pairing code with the existing fresh verification,
**Pair this Windows PC** passes that one-use code directly to the local companion;
successful pairing starts the connection. Existing pairings reconnect when the app
opens. The web version retains code copying for pairing another PC. Removing local
pairing requires confirmation in shared Settings before sending the local command;
there is no bridge timeout while the user considers the dialog. Revoke the server
entry too.
No pairing form covers the chat when an already paired app starts.

On a replacement PC, [Windows setup](windows-setup.md) offers SSH shortcuts
and the NAS drive separately. [VS Code sync](editor-sync.md) can restore the
saved editor profile before the new PC takes over.

Minimizing keeps the app in the system tray. Open Homelab and Settings restore the same
window. Settings opens Connections at Computers, including when Windows started
Homelab in the tray. Exit shuts down the companion and local controllers. Screen lock/suspend
stops local access. Chat and automation jobs continue on Main independently of the
window, network connection and PC power. Direct chats can use a selected PC
when the Windows user has enabled control for that pairing.

Only the dashboard origin can send the fixed, bounded local commands for pairing,
connection, chat control, updates, editor consent and Windows setup. Auth pages and other
origins receive no bridge authority.
No shell, filesystem, clipboard, generic host object or computer-input bridge is
exposed to pages. Foreign document navigation is refused in the embedded view;
user-initiated HTTPS links open in the normal browser. Downloads use WebView2's
normal user-facing download UI. Certificate validation is never bypassed.

The Windows build downloads the official WebView2 SDK pinned by version and SHA-256 in
`package.json` → `config.windows.webview2`, verifies Microsoft's signature on the x64
loader and packages that DLL with its license. The native hosts load it from the installed
package directory. Update the SDK pin and hash together in reviewed repository
changes. Use the verified installer for clients unable to validate the current
release.
Microsoft maintains the separate Evergreen runtime.
Reopening Homelab applies its updates. If it is missing, the app links to Microsoft's
installer instead of silently installing software. The repository release/update
pipeline ships the Windows shell and verified SDK files together.

The embedded browser for Mira chats uses a separate, fixed WebView2 runtime.
The installer includes the Microsoft-signed x64 engine pinned under
`config.windows.browserRuntime` and stores it once per engine version under
`browser-engines`. Mira opens each session in a dedicated profile. When a
human takes control, **Open on PC** shows the same browser, including all open tabs
and the address bar, in a separate Windows window. Open it before starting a security-key sign-in. When Windows reports
a pending request from this browser, the chat points you to Windows Security.
Use Alt+Tab on the paired PC to select a prompt behind another window.
**Open DevTools** opens the inspector for that tab. Returning control to Mira closes
the inspector and returns the tab to the chat panel.

References: [Microsoft WebView2 distribution](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution),
[Microsoft WebView2 security guidance](https://learn.microsoft.com/microsoft-edge/webview2/concepts/security).

The Windows computer worker loads the official CUA Driver DLL through its public C ABI. The root package manifest and lockfile select the driver release. The Rust adapter binds every operation to the locally approved target and runs under a supervised private child process. A share requires the installed Windows app, private routing and local consent on the PC.

## Window authority and observations

In direct chat Mira selects one window using a temporary ID from the
chosen PC. She checks the application and window title together. She can work
with controls in the background or visually in one focused window.
Only an explicit desktop target captures all displays. A manual invitation
uses the target and delivery mode the operator selected. Each window is bound
to its executable, PID, process creation time and native handle. The SDK
manifest restricts the control tree to the executable and disables desktop
capture. Windows within one application can contain multiple tabs. Use browser
sharing for origin isolation. View mode accepts guidance but no input.

The paired companion checks the current owner/run lease, local stop, pauses, connection generation and interactive OS desktop state before each call and before returning results. The driver's `desktopUnlocked` and `desktopCaptureAuthorized` fields report capture permission, **not** Windows lock state. A paired Windows companion must run in the user's interactive session and supply an independently qualified lock/sleep/disconnect check.

An observation expires after one minute and permits at most one input
request, including a single sequence. A new observation invalidates
the previous one. Overlapping calls are refused.
Control trees set `coordinateInput` to false. A focused visual window uses
Windows Graphics Capture for the selected window alone. Gestures are mapped
from the returned frame into its visible bounds. The worker checks focus,
operator activity, window placement, hit targets and the pixels around each
press or release. Losing focus or moving the window invalidates input. A clickable token and a text field token have different formats and
cannot substitute for each other. Screen content and labels are untrusted.
An incomplete tree needs a fresh image. In direct chat, `elementsOnly`
uses a compact image if controls alone are insufficient. PNG and JPEG frames pass the same
size, signature and dimension checks as the runtime image transport.

Input never automatically changes delivery mode or retries. Driver effects remain `confirmed`, `partial`, `unverified`, `refused` or `unknown`. A resolved native call is not proof that the application changed. Errors or cancellations after dispatch are conservatively `unknown` and retire the session. Local stop immediately blocks new calls, aborts admitted calls and releases the native runtime. The native driver runs in a supervised child. Requests have a maximum ten-second deadline; cancellation, invalid replies or timeout retire that child and wait for exit, forcing termination after a two-second grace period. No input is automatically replayed on a replacement process.

Only the foreground manifest includes `type_text`. The driver receives the fixed window target and literal text. It exposes no generic tool execution, shell, launcher, clipboard, filesystem or permission-changing endpoint. Native `snapshotId` values are not capture IDs; the adapter does not substitute them into `CapturedCoordinates`.

## Private child lifecycle

The interactive host selects the packaged child entrypoint and working directory; neither is a model argument. The paired companion uses bounded JSONL over private pipes. The child accepts only one initialization and typed requests appropriate to its scope, refuses duplicate IDs and overlapping or oversized requests, and cannot call host tools. The Rust companion enforces fresh one-use observations and checks local consent and the server lease around each request.

Both ends enforce five-minute total and one-minute idle limits. Parent pipe loss aborts admitted work; the child has its own two-second forced-exit fallback for stuck native cleanup. The parent waits for actual process exit before removing its private temporary directory, including any native capability manifest. Parent-enforced termination is independent of the child event loop; the child's parent-loss fallback still requires that loop to run. The packaged Windows supervisor described below additionally owns and confirms cleanup of the complete worker process tree; other platforms still need equivalent ownership before desktop activation. Native diagnostic output is drained without retaining it. Protocol failures return generic errors; possibly delivered input remains unknown.

The child receives only explicitly selected OS/display variables. Provider tokens, database credentials, GitHub credentials, preload flags and other environment variables are omitted. Display variables necessarily convey local desktop access. This is process supervision and driver scoping, **not an OS sandbox**: it does not remove the user's filesystem or network permissions. The packaged Windows supervisor and independent consent/readiness host are described below. Production activation remains separate from building and testing the package.

## Computer pairing foundation

Computer enrollment belongs to the signed-in Homelab operator. Creating or revoking a pairing requires recent human/MFA verification. A single-use ticket expires after ten minutes. The server stores its SHA-256 verifier and replaces it on successful enrollment with a separate computer credential. Thirty days of inactivity expire that credential. A lost enrollment response requires a new ticket. List APIs and audit records omit credentials and verifiers.

The companion initiates outbound HTTPS requests to `/api/mira/computers/enroll`, `/connect` and `/heartbeat`. Credentials belong only in the Authorization header, never URLs, browser cookies, logs or model context. The machine endpoint rejects browser Origin/Cookie headers and accepts only bounded JSON bodies with a five-second read deadline. The [receiver](../backend/src/companion/receiver.rs) has eight request slots and a separate pool of 32 browser polls. The separate private route must terminate TLS. The companion enforces HTTPS, certificate verification and redirect refusal.

A connection has a server-issued generation, fifteen-second heartbeat cadence and forty-five-second lease. A new connection invalidates the previous generation; stale, duplicate or expired heartbeats cannot restore it. Revocation atomically removes both credential verifiers and the connection. Ticket creation is serialized per owner, with at most twenty live enrollments/computers and twenty tickets per hour. Metadata lists contain only the current owner's fifty most relevant records.

**Pairing and a fresh heartbeat do not authorize input or prove the desktop is ready.** Every machine receipt explicitly reports `controlAllowed: false`. The separate per-run grant, local consent and command queue described below are required for screen/input access. Release distribution, interactive qualification and update qualification remain required before production activation. Installation/platform/version fields are self-reported metadata, not a trust attestation.

## Runtime and build verification

The Windows companion uses the native driver pinned in the root
`package.json` and `bun.lock`. The packaged Windows worker's `--check-runtime`
manifest permits only `get_session` while reading driver metadata; it grants no
application or desktop access. Windows package builds run this metadata check
against the extracted release ZIP before compiling the installer. Interactive
desktop and installation checks require a Windows user session.

Check SDK changes manually on the affected platforms before enabling them. A
successful build alone does not verify screen capture, input, interactive consent
or installation on the operator's PC.

Upstream references: [SDK](https://cua.ai/docs/cua-driver/guides/use-the-sdk), [permission manifests](https://cua.ai/docs/cua-driver/guides/permissions), [platform limits](https://cua.ai/docs/cua-driver/concepts/platform-support).

## Companion and private network

The main dashboard listener always returns 404 for machine computer endpoints. The separate listener is disabled by default. Explicit `HOMELAB_MIRA_COMPUTER_HOST` and `HOMELAB_MIRA_COMPUTER_PORT` opt in with an exact loopback, RFC1918 or Meshnet CGNAT IPv4 address; public addresses and wildcard binds are rejected. Identity and operations configuration are required. The private listener serves only the bounded machine protocol for enrollment and paired devices. It stops with the dashboard.

For Docker, the optional `deploy/compose.computer.yaml` overlay supplies a fixed
private bridge address and loopback-only host port. The normal dashboard port never
proxies machine requests. A same-host private TLS proxy provides the PC-facing
Meshnet route; see [deployment configuration and qualification](../deploy/README.md#optional-mira-and-private-computer-receiver).
The overlay itself does not configure DNS, TLS or firewall policy.

For this homelab, computer traffic must use the existing NordVPN Meshnet route. Keep the dedicated TLS hostname on private DNS/routing, permit only the intended Meshnet peers or their existing routed LAN path, and expose no public reverse-proxy router or port forward. Binding a private address alone does not prove Meshnet isolation: qualify firewall rules, DNS, IPv6 and any proxy forwarding before activation. Loss of Meshnet must interrupt the companion, without a public fallback. The companion opens no listener on the PC. No network policy or production service is changed by building this PR.

Settings > Connections > Computers creates a ten-minute, single-use pairing code and lists paired computers. An authenticated connection or heartbeat renews the pairing for 30 days. After 45 seconds without a heartbeat the computer shows as disconnected and may reconnect with its existing credential until the pairing expires. Revocation removes the computer from the list and invalidates its credential immediately. Historical access and audit records remain available. Closing the code dialog clears its transient UI state.

Build the release on the target operating system with `cargo xtask windows companion linux-x64` or `cargo xtask windows package <absolute-build-directory>`. The public `mira-computer` executable is Rust on both platforms. It owns enrollment, the OS credential store, connection lifetimes and updates. Linux reports presence. Windows starts the packaged `mira-device-work.exe` for local consent, input and browser features while the connection is active. The device worker shares the Rust companion binary and calls the packaged native driver. The native companion validates the pairing in Windows Credential Manager and sends the generation ID and credential through its private input pipe.

On the PC, run `mira-computer pair https://computer.home.example.test`. Paste the ticket into the hidden prompt, never into command arguments, environment variables or a file. Enrollment is sent once; an uncertain response requires revoking the ticket and creating another. The Rust companion stores the device credential in the current user's Windows Credential Manager with local-machine persistence, or in the current user's Linux Secret Service. Existing pairings keep their original lookup keys. A failed save requires revocation in Settings. The vault key is bound to the canonical origin, so another server cannot receive that credential.

`mira-computer run <origin>` connects and reports presence until Ctrl+C. Temporary outages reconnect after thirty seconds; credential/generation rejection stops instead of fighting another companion. `mira-computer forget <origin>` deletes the local key only; revoke in Settings to end already running connections. Windows requires a run grant and either an enabled local chat preference or approval of an individual invitation. No background installation or provider credentials are enabled by the CLI. Optional startup is configured by the installer below.

## Computer access protocol

Direct chat starts computer use on the first fresh observation. A normal
message, a status check or a request for input cannot start it. The conversation
and run must name the same PC. Stopping, ending the run, locking the PC or
disconnecting ends access. Reconnecting never resumes a stopped run.

If a window is minimized, moves during capture or misses its frame deadline, Windows can return
`{"unavailable":"window"}`. This releases the previous controls without
ending the share. Make sure the same window is visible and steady before
the next observation. A confirmed click stays recorded even when a stable follow-up
image is unavailable. Do not repeat the click.

A single observation does not start a monitoring loop. When the operator
asks Mira to watch for a change, Mira sets `watchSeconds` (1–120) on the
observation. After that reply, the authorized run checks for a change on the
same PC. Each check uses a fresh read in the same mode. Windows compares the
image and ordered control labels and roles locally, ignoring refreshed tokens.
For a visual change, omit `elementsOnly`. A controls-only check can miss
changes to the picture. A confirmed click keeps a visual watch in image mode.
The comparison sends only `changed`, `unchanged` or `expired`. It invalidates
input based on the previous observation. No screenshot stream is maintained.

Checks start after 750 ms and back off to eight seconds. A short-lived change
between samples can be missed. A clock or animation in the frame can count as a
change. An unchanged window does not trigger further model turns until the
requested interval expires. New operator guidance can wake the model earlier.
On change, Mira needs a fresh observation to inspect the result or send input.
Another interval needs another explicit watch request. Stopping access, losing
the grant or finishing with `mira_live_assistance_finish` stops further checks.
Stopping assistance leaves the operator's sharing choice intact. Task-linked
chats and automations keep their normal completion rules.

Attachments arriving during assistance wait for a new turn. Unverified tool outcomes
prevent further continuations and remain visible for review. Interrupted work is
never automatically replayed. The PC handles one command at a time per grant.

The Windows app saves the local preference against the pairing ID. Only the
desktop connection to the private computer origin advertises this preference.
Both the companion and its local controller recheck it. A browser can select
a PC but cannot enable it. New connections start with control unavailable
until the PC reports its preference.

Each chat session requires a manual run, a live worker lease and a connected
Windows app with the same version as the dashboard. Automation, task and
delegated runs cannot start a PC session. The first observation reserves
the selected computer and waits up to twelve seconds for it to report
readiness. An unanswered reservation expires within a minute. One session
can run per PC and per job. Its deadline is the earliest of the job budget,
the device credential expiry and eight hours. The server limits starts to
120 per owner per hour, including stopped requests.

The separate operator API `computers_access_request` requires fresh MFA,
the pairing version and an interactive decision on that PC. Explicit
requests have a separate limit of twenty per owner per hour. They can grant
viewing or control for one job for up to five minutes or retain permission
in one conversation until credential expiry. They cannot opt into automatic
control.

The private machine listener exposes `access/pending`, `access/accept` and
`access/stop`. Acceptance is single-use and binds an opaque, locally generated
window selection ID. The executable, PID, window handle and screenshots are not
part of this protocol. The companion checks the local pairing preference or interactive decision,
keep that ID mapped to the immutable host-selected target, retire any previous
local controller before accepting a new session, and enforce OS
readiness before opening the native driver. These endpoints alone cannot read
screens or send input. Enrollment and heartbeat receipts remain
`controlAllowed: false`; presence is never a computer-use capability.

The [server permit check](../backend/src/companion/consent.rs) verifies the exact owner, run
lease, current connection, target and requested action scope. Its dispatch
ceiling is at most five seconds, further bounded by all current lease deadlines.
A transport must measure this from the start of the request using a monotonic
clock, recheck before dispatch and after completion, close on a failed gate or
lost connectivity, and never replay uncertain input. It is not a renewable
standalone bearer credential. OS lock/sleep checks and native process ownership
remain required before actual desktop control can be enabled.

Human stop is idempotent and does not require another MFA challenge or an
optimistic version. Local stop first closes the native session and then records
the stop on the server; reconnecting must never restore it. Cancellation,
completion and expired leases prevent that job from issuing any further commands.
Job-only consent ends with it; retained consent remains available to a later live
manual job in the same conversation. Outstanding commands from an ended job are
retired without replay. Pairing revocation, archived/deleted conversations and
changed pause-control versions invalidate all grants. Resuming a pause
cannot restore a grant. Stop records a durable denial. It does not
claim an already dispatched OS action was undone.

## Local consent controller

The companion holds an outbound request open for up to two seconds while waiting
for an invitation or a command. A committed change wakes the other side through
PostgreSQL. Each process shares one listener from its existing connection pool.
Only a digest of a correlation ID travels on the channel. Every wakeup, timeout
or listener disconnect leads back to the authenticated database checks. The
queue owns delivery and results. Waiting holds no transaction or owner lock.

The companion transport reads consent requests, accepts one opaque target,
checks a short `access/permit` receipt and records stop on the private listener.
Pending metadata includes the original server consent deadline; discovering a request late never starts a new one-minute consent window.
A permit rechecks pause versions, device generation, target and scope. Job-only
consent also requires its original live run. Retained consent may remain idle
between jobs, but command admission and result disclosure always recheck the
current live manual run and its conversation. It cannot extend the consent deadline or
reveal worker credentials. Responses are bounded and identity-checked; acceptance
and input are never retried after uncertain delivery.

The [device worker](../backend/computer/src/device/consent.rs) owns each local grant.
Before an observation, the companion can replace a short-lived native driver
for either consent duration. It confirms cleanup and checks authorization,
readiness and the same fixed target again. The worker runs for at most five
minutes and idles for at most one minute. Rotation keeps the comparison digest
inside the grant and discards the old input tokens. It never extends consent.

After consent, a visible selected window can prepare its private capture helper
and graphics device while Mira is waiting for access. No image or control
list is read until an observation is requested. The worker can reuse this
helper for 45 seconds between reads. The helper checks the same
process, creation time, window and bounds and starts a fresh capture for each
request. A nonce ties each bounded reply to one request. The helper does not
capture while idle. Closing the window, losing consent or ending the worker
ends capture.

The local host verifies the pairing preference for automatic use or presents
the scope for a one-off invitation. Only an opaque session ID leaves the PC
during consent. A manual invitation stays on its selected target. For direct
chat, the PC resolves temporary window IDs locally. A model cannot supply
a native handle, process ID or executable path. View mode removes input
tools from the capability manifest and refuses click and type in both adapters.

Readiness and server authority are checked before startup and before/after each
operation. Permit freshness is measured from request start using a monotonic
clock. A short watchdog aborts authority when renewal stalls; successful renewals
still cannot extend the absolute session lifetime. Connection loss, local stop,
lock/readiness failure and expired or changed server authority permanently retire
the controller. Late observations are discarded and interrupted input remains
unknown. Stop aborts immediately, waits for the starting/active native port to be
reaped, then attempts a bounded server stop. Server unavailability cannot restore
local access. The caller must await cleanup before creating another controller;
failed cleanup must block replacement.

The installed Windows CLI instantiates this lifecycle. Installer, verified release
downloads, updates and optional startup are described below. Interactive Windows
and private routing qualification remain required before production activation.

## Windows local consent host

Use `cargo xtask windows consent` to build the Rust consent window for Windows x64.
The companion launches the installed helper over private pipes. The helper runs
without elevation on Windows 10 or newer.

For direct chat the controller checks the local pairing and registers a tray
stop control before allowing input. Losing the tray on an Explorer restart
ends the session. The controller also listens for Ctrl+Alt+Pause when the
shortcut is available. There is no window to move out of the way.

An explicit operator request instead presents the requested scope and a
window picker for one-window access. The operator can allow foreground
control or background clicks on the selected window. Closing the prompt
declines. The server sends UTC deadlines truncated to milliseconds. The
supervisor and local controller each verify both deadlines. The server allows
59 seconds to accept an invitation and issues time-limited sessions one second
inside the PC's maximum lifetime to tolerate small clock differences. A shorter
run or pairing deadline still wins. An expired or out-of-range invitation is
declined before opening the controller. The paired PC stays connected.

Only visible, non-elevated windows in the current interactive session are offered.
The selection pins the canonical local executable, PID, process creation time and
window handle. Window destruction, identity change, session transitions, sleep,
parent loss and expiry retire the helper. Readiness independently checks both
WTS active/unlocked session information and the current input desktop; a default
input desktop alone is insufficient to detect a disconnected session. Reconnect
changes cannot resume consent. The native helper also expires if the parent stops
checking it for five seconds, independently of the UI refresh timer.

The [local host](../backend/computer/src/device/host.rs) starts the consent
window over private pipes with a restricted environment. It waits for a
selection and checks readiness before the driver starts. No device token,
server credential, screenshot or input command goes to the consent window. It
receives only the geometry needed to draw a pointer or outline for guidance.
An invalid response, missed deadline or closed window ends the attempt.
After local stop, the device worker retires the driver and the consent
window before it accepts another request. An interrupted input has an
unknown outcome and is never replayed.

## Packaged Windows worker

After `bun install --frozen-lockfile --ignore-scripts`, run `cargo xtask-windows worker OUT` on Windows
x64 with an empty output directory. The Rust builder packages the supervisor,
the Rust worker, the locked vendor DLL and its notice. The worker loads the
verified sibling `cua_driver_sdk.dll` through its versioned C ABI. Its
`--check-runtime` qualification verifies the pinned version, an unopened
session and clean shutdown, without observing a screen.

The companion looks up the fixed supervisor in the installed package and
provides only the selected OS environment variables. The supervisor uses
Windows 10+ process-creation job attributes and an explicit three-pipe handle list.
The worker starts suspended inside an unnamed, non-inherited Job Object, with
kill-on-close and no breakaway permission, before its initial thread can run. All
descendants stay in the same ownership boundary. This controls process lifetime;
it does not sandbox filesystem or network access.

Parent pipe loss, malformed/oversized transport, child exit or the absolute
lifetime stops the job. Normal cleanup confirms zero active processes before the
supervisor returns success. Closing the supervisor unexpectedly closes its job
handle and terminates descendants. The device adapter waits for supervisor exit,
terminating a supervisor that does not exit within three seconds after its pipe closes. A nonzero/forced exit is
unconfirmed cleanup, permanently rejects repeated close attempts, retains the
private temporary directory and blocks a replacement controller. Startup failures
retain the same cleanup failure even when no driver port was returned. Interrupted
input is never replayed.

This qualifies packaged startup and process ownership, not interactive Windows
capture/input, lock/sleep transitions, installer signing, release distribution,
private routing or the live PC connection.

## Connection-owned consent lifecycle

Rust starts one Windows device worker per server connection. A parent stop, expired lease or rejected heartbeat closes its input. A new connection can start once the worker has confirmed local cleanup. Network failures retry after 30 seconds. A revoked pairing requires human action.

The [consent loop](../backend/computer/src/device/consent.rs) handles one
invitation at a time. Its record of seen request IDs lasts for the connection.
A lost stop acknowledgement cannot reopen a declined prompt. At 16,384 IDs
the worker refuses more work. A new connection invalidates old grants.

## Companion command transport

The device supervisor connects the local controller to the private command queue. A chat grant requires both an active direct run and the local preference for this pairing.

An accepted controller exposes only its access ID, connection generation and opaque target ID. The outbound client claims one command, validates every binding and checks the operation against the approved mode and scope. A command has at most ten seconds, measured conservatively from the start of its claim request. Local consent, OS readiness, one-use observations and the short server permits continue to gate every native operation.

Commands run sequentially. The client retains every seen command ID for the session, with a hard ceiling of 16,384 and no eviction. Duplicate IDs, stale claims, malformed responses and uncertain acknowledgements retire the session. No claim, input or result request is automatically retried. The server also claims each durable command once; this local replay fence supplements the database guarantee.

The [device client](../backend/computer/src/device/mod.rs) accepts up to 48 KiB
for a command claim and 4 KiB for an access or completion response. Command
completion can send up to 3 MiB. Consent and claim requests use 2 KiB.
Browser traffic has separate limits. A visual observation contains one inline PNG or JPEG matching the declared dimensions and the shared image limits. A controls-only read of a window can return labeled elements without pixels. Completion uploads omit the original input text. No screenshot, input text or native target is logged by this transport.

Local stop or an operation timeout cancels outstanding work. Late captures are discarded. The loop awaits controller cleanup before settling; unconfirmed cleanup remains terminal. A lost input acknowledgement must be reconciled as unknown by the server, never inferred as failure or replayed. The protocol is private machine traffic and adds no PC listener or public dashboard route.

## Durable private command queue

The producer requires a live executor lease and a committed `running` receipt for `mira_computer_observe` or `mira_computer_input`. The receipt ID becomes the immutable command ID. The server selects the active consented target for that run; model arguments cannot supply an owner, lease, connection, native window or executable. Only the server can enqueue commands.

`commands/claim` and `commands/finish` are available only on the separately configured private computer listener. Device credentials, exact access/generation/target binding, account controls, worker leases and tool receipt state are rechecked. A claim atomically removes its stored input payload, and cannot be repeated. Completion is accepted once. Authorized consumption returns the result once and clears it in the same transaction. A lost claim, acknowledgement or consumption is never replayed.

Commands expire after at most fifteen seconds from admission and at most ten seconds from claim. Expired queued work is refused; expired or revoked dispatched work becomes unknown. Both clear content and retire that access. Human/local stop, reconnect, device revocation and conversation deletion erase outstanding content immediately. Periodic resource cleanup handles expiry, worker loss and pauses even while the model provider is unavailable. Expiry also denies fresh PC permits before cleanup runs; the existing local permit and operation deadlines remain mandatory.

The queue allows one outstanding command per access, eight per account and thirty-two globally. Each grant has space for 16,384 command receipts. A sequence consumes one receipt. A fresh command may start as soon as the previous result is consumed. Both model runtimes allow up to 16,384 tool calls per turn. Run deadlines and stop controls still apply. Ordinary direct Chat has no elapsed-time limit. The server refuses excess work before dispatch, so the companion's non-evicting replay history cannot unexpectedly terminate a retained grant. If cleanup stops, admission fails at capacity. Replay tombstones contain no input or image payload. A consumed observation retains only its opaque observation ID, bound to the originating run and lease; retained grants reject input using another reply's observation before it reaches the PC. Observation results reuse the runtime image validation and dimension checks. No command data is copied to audit logs.

## Executor visual tools

Manual runs expose `mira_computer_observe` and `mira_computer_input` through the ordinary durable tool receipt router. Only trusted service context supplies the committed receipt ID, owner and run lease. The model cannot choose a different PC, enable control or accept a local prompt. Automated runs cannot use either tool.

In direct chat, `target: {"kind":"windows"}` returns up to 64 short labels
and random IDs valid for one minute. Each label starts with the executable
name after the optional focus marker. Match the application as well as the
title before choosing an ID. A title alone cannot select a window. The list
grants no input.
Use `target: {"kind":"window","id":"…"}` for direct controls. If an
app needs keyboard input or gestures, use `target: {"kind":"foreground","id":"…"}`
with the window marked `[Foreground]`. This selection never raises a window.
Select `target: {"kind":"desktop"}` only for work that needs the desktop or
multiple windows. Omitting the target keeps the current selection. Switching
invalidates previous controls, comparisons and observations. An unavailable
window never redirects to the desktop.

The stop button describes the scope allowed by the PC. A session with access
to all displays can work in a single window. When a run finishes, **Ending
access** keeps the stop button available until Chat sees the session close.

For direct controls, `elementsOnly` prefers a complete accessibility tree.
On an automatically enabled PC it also looks for writable Windows UI Automation
edit fields. Use `type` with the current `text_field` token to replace a field's
whole value. The worker checks the same control, process, label, bounds and a
local digest of the previous value immediately before writing. Password,
disabled, read-only and offscreen fields are excluded. A field token never
sends keyboard input. For a standard Windows Edit control, the worker also
checks that the control's native handle still identifies the same editable
child of the selected window and replaces its text directly without asking
the provider to focus it. Other fields use the provider's value pattern.
The worker verifies the result by reading back the value.
Use `click_element` with a clickable control token. A `text_field` token is
only for `type`. If validation rejects a reference before dispatch, observe
the same window again and use its current controls. This requires no change
to PC access.

Both `point` and `highlight` consume a visual observation. They draw a
click-through guide without moving the mouse, taking focus or sending input.
Highlights and view-only guides fade. During control, Mira's blue pointer
stays between gestures. The PC can place it on visible controls from their
local accessibility bounds. These coordinates never enter the tool result.
A covered target hides the pointer. Stopping the session removes it.

After confirmed or unverified input, the companion checks permission again and
can return the updated surface in the same result. In direct chat, a selected
window can also return a fresh view when its worker refused or only partly sent
the input. This never changes the target. A refusal before dispatch produces no
readback. Inspect any returned observation and use its fresh ID for the next
decision. Observe the same target again if the result is missing or unclear.
A slow app may still be loading. Never replay partial or unknown input automatically.

The executor waits for at most fifteen seconds without holding a transaction open. Cancellation, uncertain delivery, lost consumption, invalid results or receipt-finalization failure stop the exact grant and erase outstanding command content. Final disclosure locks the same account controls and live run, checks the consumed command deadline and current access, and commits receipt success before releasing the result. A human stop that wins that fence discards the image. Repeated call IDs remain blocked across recreated tool routers.

## Activity previews

Chat and quick chat show the same Activity feed. During work, select a PC
thumbnail to enlarge the last screen Mira received, or a browser thumbnail
to open the active browser. A picture alone does not take control. Viewing
Activity never requests a new screen capture.

The receiver keeps only the latest validated picture per session in memory
for up to 30 seconds. The signed-in owner can read it during the first 25
seconds after receipt while the same run, target and access are active.
Closing access, cancelling work or taking browser control ends the preview.
Chat history, activity records and the file library contain no preview images.

## Chat settings and stop controls

**Chat settings → Computer** lists the operator's paired Windows PCs in
Settings order. The first PC is selected by default, even with several PCs.
The first direct turn pins that choice to the conversation. Select another
PC or **Off** there. Changing the choice ends current access. An expired,
revoked or disconnected PC never redirects an existing chat to another PC.

Pair this Windows PC in Settings to enable control during direct chats. On a
PC paired without control, open Chat settings in the connected Windows app
and choose **Save and enable control** once. To disable control for the
whole PC, turn off **Computer use in chat** in Settings → Connections →
Computers on that PC. A chat's **Off** setting affects only that chat.

The same PC is used for calls, quick chat and the full page. Use the stop
button in Chat, click the Windows tray control or use the registered shortcut
to end a session. Stopping does not disable the PC for later conversations.
`mira_computer_wait` reports readiness and never opens a session.

## Installed Windows composition

`cargo xtask windows package C:\absolute\build-root` builds the desktop manager, companion,
consent window, worker supervisor and unchanged locked native dependencies together
in `build-root/windows-x64`. That subdirectory must be absent or empty. Existing
packages are never replaced. The build does not install, start, pair or update a PC.
The standalone `cargo xtask windows companion windows-x64` command builds only the entrypoint and
is insufficient for Windows `run`.

The Windows companion opens the installation lease before accessing the
credential store. After connecting, it [starts the device worker](../backend/computer/src/presence.rs)
from the installed directory. The [loader](../backend/windows/src/installation.rs)
checks local paths when resolving packaged helpers. Native processes use the package directory and a filtered OS environment, independent of
the current working directory. Package integrity and authenticated distribution
remain release requirements; this does not protect against another process that
can rewrite the same user's installed files.

Each presence generation runs the consent loop and a sequential command
loop. Only the local controller, server acceptance and current readiness
permits together can start the supervised worker. Viewing cannot send input.
A negative acknowledgement for the exact command ends the current grant.
The paired PC stays connected once local cleanup succeeds. A delivery timeout
or a lost acknowledgement retires the connection generation. After cleanup,
the companion can reconnect and verify the pairing again. It never replays
uncertain input. A malformed receipt, failed cleanup or revoked pairing stops
the connection. Local Stop and Ctrl+C take precedence over reconnecting.

Explicit operator invitations use the packaged dashboard modal. Its response
goes only to the local controller. Escape declines. After acceptance a compact
bar shows the scope and **Stop**. In either mode typing, moving the mouse
or switching apps leaves the
share open. The worker checks for interference before sending input. When an
action conflicts, let the operator finish and read the surface again.
The window also works when the dashboard is closed. If WebView2 cannot start, Windows
provides local recovery controls. A renderer failure during active sharing ends access.

## Qualified Windows release archive

Stable Homelab releases and pre-releases attach three Windows files with the base name
`mira-computer-<version>-windows-x64`. They are the archive (`.zip`),
installer (`-setup.exe`) and manifest (`.json`). The release workflow builds the Windows package after
formatting, lint, type and database baseline checks on the release commit. Publication
also verifies source version and ancestry. PRs have no release-write permission. Retries accept
identical existing assets and refuse to replace different bytes. Verify both the
archive and installer against the manifest before use.

The bounded manifest records the source revision, Homelab version, frontend build Bun version and native driver version,
platform, archive and installer digests and complete file inventory. It rejects Windows path
aliases, traversal, reserved names, duplicate/conflicting paths, missing entrypoints
and oversized packages. The file inventory is integrity evidence, not a digital
signature or publisher authentication. Obtain artifacts only from the verified
Homelab release; these executables are not Authenticode-signed. The build-time ZIP
round-trip only reads its own fresh output and is not an untrusted archive
installer.

The per-user installer and Settings download flow are described below. Rollback,
interactive Windows acceptance and private routing qualification
remain separate work before PC activation. No installation, autostart entry, pairing, credential
or network configuration is changed by building or publishing an archive.

## Windows connection window and system tray

Open `mira-computer-desktop.exe` from the complete local package in a normal,
non-administrator Windows session. The desktop app connects to the fixed private
Homelab address `https://computer.home.rajohan.no` at home or through Meshnet.
In **Settings → Connections → Computers**, select **Pair computer**, then **Pair this Windows PC**.
The desktop app [connects after successful pairing](../backend/windows/src/desktop/state.rs).
The standalone CLI requires a separate `run` command. Neither flow grants
screen or input access. The client binds credentials to the approved origin,
refuses redirects and never forwards credentials to another origin.

Connect starts the companion. Stop ends the connection and any owned native
processes. Minimizing hides the window in the system tray without disconnecting.
The tray uses the shared Homelab icon and shows connection status in its tooltip.
The dashboard starts at 1360 × 940 logical pixels when space allows. It remembers
the last normal size and maximized state locally. At launch it centers the normal
window within the primary display's current work area, leaving the taskbar visible.
Background startup stays hidden until the first open.
Its menu offers Open Homelab, Settings, the available connection and update actions,
and Exit Homelab. Double-click restores the window.
Closing the window or choosing Exit stops the connection before exiting.
Session changes, suspension and resume also stop the connection; reconnecting
requires the operator to select Connect again. A new direct run can use the
saved local preference. Optional startup at sign-in uses the installer task
below; there is no PC listener or new public route.

The manager owns the companion and its descendants in a Windows Job Object.
It first closes the private input pipe to request the existing controller's
graceful cleanup, then enforces bounded process-tree termination. If the manager
crashes, kill-on-close retires the same tree. Cleanup that cannot be confirmed
blocks another connection in that manager. One manager is allowed per Windows
account. **Remove pairing** clears the local credential. Use Settings to
revoke server access too. Revoke a failed or cancelled pairing before retrying.

## Per-user Windows installer

The installer `mira-computer-<version>-windows-x64-setup.exe` uses the same
verified payload as the ZIP. It installs into the current user's
`%LOCALAPPDATA%\Programs\Homelab\MiraComputer`, creates a Start-menu shortcut and
registers a normal per-user uninstaller. It does not request elevation, enroll a
computer or start a connection during installation. Startup at sign-in is an
explicit, initially unchecked task. The installer uses the shared
Homelab icon and the standard dark Inno Setup wizard.

Upgrades preserve the installer identity, local pairing, WebView profile and
startup task selection. Check the Start menu and Apps & features after repair.

Exit Homelab from its tray menu and stop command-line clients before installation,
upgrade or uninstall. The desktop and packaged CLI hold a shared installation
lease; maintenance holds an exclusive handle to the same per-user file throughout
its work. CLI cancellation retains its lease until controller cleanup completes.
The installer neither force-closes processes nor schedules replacements on reboot.
An upgrade keeps the new app and the previously installed version for rollback. Under the installation lock, it removes recognized package files from older version directories. Shared browser engines, profiles and unrecognized files remain available. Reinstalling the same version
accepts only byte-identical existing files; altered files or unexpected additions
require uninstalling first. Program directories cannot be linked or network paths.
Uninstall removes the logged program files and shortcuts, while retaining user
preferences and the OS-vault pairing. When retiring a computer, use **Remove pairing** locally and revoke the computer in Settings.

The compiler version, official release URL, SHA-256 and Authenticode publisher are
pinned in `package.json` → `config.windows.inno`. `cargo xtask-windows setup-inno <absolute-directory>` verifies the download
and extracts it in portable mode into a new caller-owned directory. Compiler
updates require a reviewed pin change and Windows package build; Inno is
a build dependency, not an installed Homelab runtime dependency.

The Windows package embeds the desktop browser and consent dialogs.
Keep controls shared with the web dashboard in `apps/dashboard/src/browser/browserControls`.
The embedded bundles must stay independent of the dashboard's `pages`,
`layout` and `features` folders. CI can skip Windows packaging when only
these web views change. Shared controls, UI packages and both desktop
entry points still trigger the package build.

CI compares the merge result with the PR base on every pull request. It builds
the Windows package and installer when package inputs change or cannot be
confirmed. The release workflow always builds and qualifies the versioned assets
before publishing them. Check affected Windows behavior manually with the
operator's local consent. The setup asset is unsigned; a manifest hash verifies
bytes, not publisher authenticity. Download it from the authenticated Homelab
GitHub release.

### Windows downloads in Settings

The existing `homelab.release` worker check also reads the Windows installer metadata.
It requires the stable tag and commit already verified for the container release, a
successful `container-images.yml` release workflow, and an unexpired raw Windows
manifest artifact from that exact workflow attempt. The installer name, size and
GitHub-reported digest must match that manifest. Missing evidence or changed
Windows assets disable downloads without invalidating container reporting.

Settings → Connections → Computers offers **Download app** only while that snapshot is fresh
(20 minutes), belongs to the configured repository, and no newer check has failed.
The button is an ordinary official GitHub release download; it does not verify the
browser's downloaded bytes or install software. Windows x64 on Windows 10 or later
is required. Run the per-user installer and then pair the computer. For a manual
upgrade, exit Homelab, run the newer installer and reopen Homelab; pairing is retained.
The Windows app also offers the authenticated update flow below. Recovery to a retained older installation remains a manual operation.

The **Update available** badge compares a paired PC with the stable download.
For example, `2.0.0` is newer than `2.0.0-rc.1`. The badge does not track each
Windows user's pre-release preference. Each authenticated connection refreshes
the self-reported version. A missing version clears the old enrollment value.
This inventory cannot authorize computer control.
Release downloads do not add a listener, change private routing or grant input access.

### Authenticated Windows update transport

The private machine listener exposes `POST /api/mira/computers/update` only to a
live paired device credential. It returns the existing worker's fresh verified
Windows release identity, hash and size, with at most five minutes of validity.
It does not return an arbitrary download URL, accept browser credentials, create a
connection generation or authorize computer control. The public dashboard returns
404 for this route, as for other computer machine endpoints.

With an empty request, the device receives only the stable channel. A device
that sends `includePrereleases: true` can also receive the highest pre-release
above stable in the worker's recent release index. The worker checks that exact
tag, build and Windows manifest alongside the regular release check. This is
independent of manual pre-release selection and automatic server deployments.
If the index or candidate cannot be checked, the client offers a newer verified
stable release when available. Otherwise it reports the missing evidence.

The [Rust updater](../backend/computer/src/update.rs) checks the receipt on
the private origin. It accepts only a newer version on the selected channel
and derives the official GitHub asset URL. Up to three redirects to approved
GitHub storage hosts are allowed. The asset requests carry no pairing or GitHub
credentials.

The updater streams at most 512 MiB into a temporary file. It checks the size
and SHA-256 digest and requests a second receipt for the same release before
the original deadline. Expired, changed or revoked authorization prevents
handoff. It passes the verified bytes to the desktop manager from that same
open file. The desktop manager checks its own copy before offering installation.

### Updating in the Windows app

In the Windows app, turn on **Settings → Connections → Computers → This Windows PC
→ Include pre-releases** to check for alpha, beta, preview and release candidate
builds as well as stable releases. This preference is off by default and saved
for the current Windows user on this PC. Switching it off never downgrades the
installed version.

The Windows app checks release metadata at startup and every 15 minutes using
the existing private pairing. When a verified newer release is available, a
download icon appears in the title bar. Select it to download the installer.
You can also select the update action in the tray or **Update app** under
**Settings → Connections → Computers**. The Windows app shows progress, the result and the install
confirmation inside its main window, including while the dashboard is offline.
Updates and startup notices use the shared dashboard dialog, packaged with the Windows
client. Click outside, select the close button or press Escape to dismiss it. Dismissing
an install offer leaves the current version running. If WebView2 itself is unavailable,
the client presents local recovery controls.
**Hide** returns to the dashboard during a check or download. **View update** in
the tray opens progress again. A completed download presents the install offer even if
progress was hidden. Automatic checks stay in the background.
When the update is ready, **Later** leaves the connection open. **Update and reopen**
ends local computer access, waits for the companion and its controllers to exit,
then installs the verified release. Stopping the connection, closing Homelab or
locking the PC during download cancels the update. **Stop** in Settings
and **Cancel update and disconnect** in the tray stop both the connection
and the update. When the PC is already disconnected, the tray offers
**Cancel update**. Work running on the server continues.

The download meter uses bytes written from the network against the verified
release size. The companion sends at most 100 increasing integer percentages
after the version. The last one requires the complete size and matching hash.
The app then shows **Verifying** while the second release check and local
verification finish. During setup the meter follows Inno Setup's own gauge.
Its messages affect presentation only. Only a successful installer exit
confirms installation.

When the download finishes, the companion transfers a separate bounded metadata line and the exact installer
bytes over its private launcher pipe, never a credential, URL or local path. The launcher
verifies its own copy and keeps a native read handle that denies modification
and deletion. It requires clean download-process exit and unexpired evidence
before releasing its installation lease. Other running Mira command-line clients
still prevent installation.

After setup starts, Stop/close cannot terminate it mid-write. A separate installer
job waits for all descendants, with no kill-on-owner-close policy; ordinary
connection and download workers retain their existing kill-on-close protection.
The per-user installer keeps pairing, sign-in and preferences. After successful
setup, the app reopens the installed version and restores the previous connection
state. An interrupted PC session never resumes. If setup reports
a clean failure, the old app can reconnect after reacquiring its installation
lease. An unconfirmed installer outcome blocks new work until Homelab is reopened.

### Optional startup at sign-in

The per-user installer offers **Start Homelab in the tray and connect when I sign in**,
unchecked on a new installation. Opting in adds only the current user's startup
shortcut. It starts the qualified desktop manager with `--startup` and always attempts
the fixed Homelab address using its existing OS-vault pairing, even when no preferences
file exists. The app stays in the tray; a missing or rejected pairing leaves it
disconnected. Startup never enrolls the computer or approves a window.

Use **Start with Windows** in the installed app's Settings to add or remove the
shortcut. Without the installer template this switch is unavailable. If Windows
cannot read the shortcut, check the account's Startup folder and retry in Settings.

Setup checks the current user's shortcut when selecting the startup task on
upgrade (`UsePreviousTasks=no`). Explicit installer task selections take precedence.
Setup updates enabled shortcuts to the new version. Uninstall removes the shortcut.
No Windows service, elevated scheduled task, new listener or extra credential file
is installed.

## Windows window capture and element input

Windows view and control sessions use the packaged `mira-window-capture.exe`. The local
consent host supplies the selected process creation time alongside the immutable
executable, PID and HWND. Each capture rechecks that identity and the interactive
session, refuses minimized or closed targets, and uses only Windows Graphics
Capture `CreateForWindow`. It has no desktop, screen-region or GDI fallback.
Control mode reads the SDK's accessibility tree with SDK screenshots disabled.
A full background window read starts its fresh image and accessibility query together.
View-only mode reads only the WGC image, so a game's slow or unavailable accessibility
provider cannot block a screenshot.

Windows retains the capture item for the same verified window and size.
Each read starts a fresh capture session and closes it before returning.
While a focused window is being encoded, the worker fingerprints small areas
of its original pixels. Before clicking, it copies only the tiles around the
target from a new frame and compares them. A drag checks both endpoints
on the same frame. A mismatch prevents delivery.

The helper crops invisible resize margins from known whole-window WGC surfaces
to physical DWM frame bounds with a one-pixel inset, matching the existing window
coordinate convention. Unknown origins are refused. In direct chat a
background window can supply a compact JPEG with `compact: true`. A full
read uses PNG. Both are capped at 1792 KiB so the encoded frame and
accessibility tree fit in the private transport. Dense images are resampled from the already cropped target
with bounded 1600, 1024 and 640 pixel attempts, preserving aspect ratio. This does
not expand capture scope or enable coordinate input. Changed bounds, unsupported
capture, timeouts, excessive frames and invalid or incomplete images fail without exporting pixels. A
missing helper fails package validation before pairing. The helper inherits the
worker's Windows process job; Stop aborts a pending capture and cleanup waits for
its exit. View-only policy and the adapter both refuse input.

A timed-out optional read after input leaves time to report the input result.
The worker must exit cleanly before another read. Closing the selected window
returns no image or control handles. A failed explicit observation retires
the current grant. After confirmed native cleanup,
the paired companion reconnects before accepting another run.
The new connection invalidates the old grant even if its best-effort stop message
was lost; it never resumes old consent or replays the failed read.
Unconfirmed cleanup stops the connection. An interrupted input ends the
grant even if the paired PC reconnects. Stop and expiry block another
automatic start in the same run. A new PC or a follow-up
message from a different device cannot switch the chat's selected PC.

Direct control clicks use the SDK's `ClickPosition.Element` interface.
The worker accepts only clickable tokens from its latest usable tree.
Custom canvases can use focused single-window gestures. Background actions
check the window's identity, focus and geometry. Using another window does
not stop the session. If the selected window comes forward during an action,
inspect the new state before proceeding. An unexplained switch or unknown
outcome ends access. Foreground typing requires unchanged focus.

The capture helper requires Windows 10 version 2004 or later for cursor-free capture.
Microsoft API references: [CreateForWindow](https://learn.microsoft.com/en-us/windows/win32/api/windows.graphics.capture.interop/nf-windows-graphics-capture-interop-igraphicscaptureiteminterop-createforwindow)
and [CreateFreeThreaded](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.direct3d11captureframepool.createfreethreaded).

## Desktop control

Ask Mira to show where to click or work in an app. In direct chat she can
work in a background window using accessible buttons and editable fields
while you use another app. The blue pointer is independent of your mouse.
For apps that require native gestures Mira can work inside one focused window.
Windows mouse input can move the system pointer. Switching apps or using
the mouse can interrupt a foreground gesture without ending the session.
Desktop tasks can expose all displays, including other apps and notifications.
The selected chat model plans the work and reviews the result in both
text and voice conversations. Sharing a camera or screen in a call grants
no PC control.

A manual window invitation allows background clicks or foreground input
according to the local selection. Changing the display layout during display
sharing, disconnecting or locking Windows ends control.

### Short sequences in one focused window

In direct chat the selected model can send up to six steps in one
`mira_computer_input` request. Windows handles the timing locally and
can return a fresh frame at the end. Use separate requests when the next
step depends on a new screen, a decision or confirmation.
New operator guidance cancels a sequence still waiting for the PC,
even when the model has already received that guidance. A cancelled
sequence sends no input.

For movement, a `hold` step keeps up to four letters, digits, arrow keys
or Space down for 16 to 2000 ms. The whole sequence can last up to two
seconds. Optional `dx` and `dy` move the pointer during a step. Use an
empty key list to move only the mouse. For example, these steps hold W
throughout and add A while moving right for the middle 320 ms.

```json
{
    "action": "sequence",
    "observationId": "<current observation ID>",
    "steps": [
        { "action": "hold", "keys": ["w"], "durationMs": 240 },
        { "action": "hold", "keys": ["w", "a"], "durationMs": 320, "dx": 40 },
        { "action": "hold", "keys": ["w"], "durationMs": 180 }
    ]
}
```

The worker checks focus and activity throughout each hold. It releases the
keys it pressed on completion or interruption. Apps decide whether to accept
Windows input. Relative motion requires the app to confine the cursor to its
window. Otherwise the worker checks each destination inside the window.

For predictable form entry, group visible clicks with an optional final
`type` into a native, editable, non-password Windows text field. The worker
checks each click against the original frame and verifies the focused field
before typing. Movement and form steps use separate requests. `sentSteps`
counts complete steps. On a partial result, the next step may also have
started. Check the window before continuing. Never replay uncertain input.

### Page keys and displays

During an active session, address the PC explicitly for a single page key.
For example, type or say “Press Page Down on my PC” or “På PC-en, trykk
Page Up”. Windows sends the key to the focused control. The app decides
what the key does. Mira reports whether the key was sent.

The shortcut needs retained control of all displays, a successful PC
exchange in the last minute and a new direct message in the same chat.
It checks the complete operator message, including the original speech ID
for a call. A warm executor can pick it up immediately. It uses a fresh
compact observation and normal input receipts without a second model call.
Windows refuses stale focus or intervening input. No automatic replay.
The next model turn reloads chat history, including the key request
and Mira's reply, before interpreting a follow-up.
Other instructions, shared browsers, specialists and collaboration stay
on the normal model path.

The display worker builds one image using physical monitor rectangles under
Per-Monitor V2 DPI awareness. This preserves relative positions, including
screens above or left of the primary monitor. Clicks use the image's pixels and
map into the same physical monitor. Empty areas between displays reject input.
Full display control supports pointing, moving, single, right and double clicks,
scrolling by one to eight ticks, dragging within one window, literal text and
individual navigation or editing keys. A drag checks the path and each target
checks the windows above it. Before a click or drag, Windows compares the
area around the target with the original observation. Drags check both
ends. The extra pixels stay on the PC. If a menu or list changes at the
target, Mira must observe again. A moving image can also prevent a click.
The worker rechecks foreground, input activity and held modifiers before
dispatch. Keystrokes also require the same focused control.
For displays and focused windows, post-action images and observations
with `compact: true` use up to 1600 pixels on the longest side. The default observation supports finer
detail up to 3200 pixels. Use the dimensions of the
returned frame for the next action. View-only mode cannot send input. Existing
primary-display-only grants retain their original scope.

See [Windows DPI awareness](https://learn.microsoft.com/en-us/windows/win32/hidpi/high-dpi-desktop-application-development-on-windows)
and [virtual desktop mouse coordinates](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-mouseinput).
