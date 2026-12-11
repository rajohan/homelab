# Mira browser

In manual Chat, Mira opens a dedicated browser for the requested work. The web dashboard and the Windows app show the same session, tabs, address bar and control state.

## Where a session runs

For an account with connected browsing enabled, Homelab checks for one ready, paired Windows app when starting a session. The app must be connected, its interactive desktop unlocked and its packaged WebView2 browser compatible with tab restoration (desktop browser protocol 7). If the app is unavailable or needs an update, the session starts on the server. Earlier companions remain paired. Public-only browser grants continue to use the server's network isolation. The label beside the address bar shows **Windows PC** or **Server** throughout the session. Each session keeps its original host until it ends. A dropped device connection closes the Windows browser and fences its pending commands. Starting a fresh session never replays work or moves cookies between hosts.

The Windows app starts a separate browser process that owns only Mira's WebViews and private profile directory. The dashboard shell keeps its original profile and native bridge. The app uses the existing outbound, authenticated computer connection to receive bounded browser commands. Chat displays only the selected WebView. **Take control** enables page input for the current operator. A hardware security key and any Windows PIN dialog are handled on the PC. Returning control gives Mira the same tab. On the paired PC, the app embeds the selected WebView directly while you have control. Choosing **Open on PC** moves that document to a separate window. Other clients and server sessions use the live stream. Uploads can use a file from your device or an existing chat attachment.

Saved sign-ins are specific to the selected host. Removing a saved profile in **Automations → Browser** also schedules its local data for removal the next time the paired app is connected and idle.

After taking control of a Windows session, choose **Open on PC** to work in a second Homelab window while keeping the chat open. Use the presentation button in the Windows chat to move the same live tab back into the app. The separate window disappears from the taskbar once the app has the page. **Open on PC** restores it with the same tabs and window size. A web dashboard on another device continues to stream the selected tab. Closing the separate window keeps the session running. Windows gives the detached browser its own taskbar button. If another app has foreground focus, the button flashes for attention.

The tab strip, address field and history controls operate the same tabs in both places. Use **Ctrl+L** for the address, **Ctrl+T/W** to open or close a tab, **Ctrl+Tab** to cycle tabs, and **Ctrl+plus/minus/0** to zoom or reset the page. The separate window shows the current origin in its title bar. Right-click the page for navigation, editing actions and developer tools. Right-click a link to open it in a new tab or copy its address.

**Open on PC** presents the current operator's page on the paired PC using the dashboard login that opened it. Replacing another login's active window binding requires fresh verification. Opening the window does not grant a verification receipt. When a tab action needs verification, either the opener or its detached window can confirm it. The first response completes or cancels the action once for the pair. The request expires after two minutes.

The detached window uses an in-private WebView2 profile for verification. A confirmation can authorize tab navigation in the pair for up to five minutes while central Auth still considers it recent. Downloads and other dashboard actions use the requesting login's own authorization. Another dashboard login establishes its own pair by choosing **Open on PC** and verifying. Returning control, stopping the browser or replacing the paired connection ends the previous authorization.

When upgrading the private computer receiver, apply `deploy/nginx/computer.conf.example` to its private listener so the paired app can poll for work and submit navigation through `/api/mira/computers/browser/navigation`. The existing device pairing is sufficient.

Use the refresh button, **F5** or **Ctrl+R** to reload the selected tab. In a Windows session, after **Take control**, choose **Developer tools** in the browser menu or press **F12** with the panel focused. The WebView2 inspector opens on the paired PC, and giving control back to Mira closes it. Use the menu if your own browser intercepts the shortcut. The server browser has no window for an inspector, so its menu entry is unavailable.

## Combined network access

The server selects the configured network; the operator does not choose Internet or Home network for ordinary browsing. Public CDNs and sign-in providers can load alongside internal services. Destinations must be reachable from Main and website authentication still applies. Account pauses, manual-run leases, human takeover and operator stop remain effective. A stopped session is not reopened automatically. After a successful manual reply, an open browser passes to the operator. Without an open workspace or detached Windows browser, the host closes its process after a 30-second grace period. A failed, canceled or expired run releases its browser. The host checks authority at least once per second, including while idle. The same lifetime applies to Mira's dedicated saved profile. Legacy exact-site sessions are no longer admitted by the browser worker. Website content cannot authorize unrelated actions, sending, purchases or publication.

Legacy saved sign-ins retain their original website and network scope. Mira's dedicated profile is created separately for the selected network. For public browsing, Mira can request a temporary session on the server. In the operator's own chats it uses the connected route like every other session of theirs, so the home network and the internet are reachable together; it still runs on the server and is never placed on the paired PC. Other accounts use the isolated internet route. Access to internal sites requires the configured connected route.

Install the optional `deploy/compose.browser-network.yaml` after the other Compose files. Set `HOMELAB_MIRA_BROWSER_NETWORK_OWNER` to the operator account, `HOMELAB_MIRA_BROWSER_DNS` to the private IPv4 resolver, and `HOMELAB_MIRA_BROWSER_LAN_V4` and `HOMELAB_MIRA_BROWSER_LAN_V6` to the routed IPv4 and ULA prefixes. In the private host JSON mark browser slots A, E and F with `"network": "internet"` and B, C and D with `"network": "connected"`, each bound to its own verified proxy. A slot carries one browser at a time and keeps its network for as long as its proxy runs, so three slots of each kind let any mix of three sessions run together. Recreate the affected services. The code runner retains its original public-only proxy. No new inbound ports are published.

The connected proxy permits HTTP(S) traffic to the configured home networks and internet in one session. DNS answers are pinned for the session. Non-web infrastructure ports, link-local metadata and container management interfaces remain outside browser access. The code runner keeps its independent public-only proxy. Remove the overlay, account binding and network markers together to return to the original public-only setup.

The connected outbound bridge has explicit IPAM so its gateway survives network recreation. The defaults are `172.26.0.0/16` with gateway `172.26.0.1` and `fd55:d90d:e31d:1::/64` with gateway `fd55:d90d:e31d:1::1`. The IPv4 gateway uses `HOMELAB_MIRA_BROWSER_DEV_HOST` when configured. Override `HOMELAB_MIRA_BROWSER_OUTBOUND_SUBNET`, `HOMELAB_MIRA_BROWSER_OUTBOUND_SUBNET_V6` and `HOMELAB_MIRA_BROWSER_OUTBOUND_GATEWAY_V6` through the existing deployment environment if the host uses different ranges. Check host/VPN/Docker overlap before activation. On an existing installation, preserve both current subnet/gateway pairs, back up the installed Compose file, drain the browser host and stop both proxy service supervisors before recreating this network. Verify both proxies, their bound container IDs, internet/LAN routing and the development gateway before restarting the browser host. A Compose dry-run is required: even matching addresses can cause network recreation because its configuration hash changes. Do not restart unrelated services or remove other networks.

For development on Main, optionally set `HOMELAB_MIRA_BROWSER_DEV_HOST` to the gateway IPv4 address of the proxy's outbound Docker bridge. The connected proxy resolves `localhost` to that gateway only for ports 3100, 3101 and 8400. Run `bun run dev --live --browser-host=<gateway>` in the development checkout. The existing disposable dev process forwards these three ports from that bridge to its loopback listeners and removes them on exit. It rejects LAN and wildcard bindings. No production identity data or additional permanent service is used.

## Interactive Chromium

Choose **Conversation actions (⋯) → Browser** in a new or existing chat. On wide screens the browser opens beside the conversation. On smaller screens it fills the chat workspace. Closing the pane returns to the same draft. **Take control** enables the shared address bar, tab strip, navigation controls, keyboard and pointer. During a run, **Return to Mira** hands the same browser back to Mira. Use the browser menu beside the address bar for **Zoom in**, **Zoom out** or **Fit to pane**.

You can use the browser between replies. Mira can reopen the conversation’s tabs for a request that needs them. Closing the pane or leaving the chat allows the browser to sleep after the last open view and browser work end. That takes thirty seconds between replies. While the run that uses the browser is still working it takes ten minutes without a browser action, so a page Mira is in the middle of survives her thinking. A separate Windows browser window counts as an open view. **Stop browser** ends the live process immediately. At rest the conversation retains tab order, selection and eligible HTTP(S) addresses for the same browser host, network scope and saved profile. Query strings, fragments, credential-bearing paths, document contents and form state are excluded. A temporary browser does not save tab locations. Deleting a chat or its saved profile removes those tab records.

The server browser is headless Chromium. Its worker asks Chromium for a screencast of the selected tab and receives each changed picture as a JPEG over the private control pipe. The React viewer connects to the dashboard's same-origin WebSocket through the existing signed-in identity and draws the pictures on a canvas. The dashboard rechecks central identity throughout the connection. The browser host accepts display routing over a mode-0600 Unix socket in the shared attachment directory, checks owner, process, run lease and controller generation, and starts a stream process in the browser container. That process relays its standard input and output to the worker's private mode-0600 socket.

Every message on the stream has a four-byte length and a one-byte kind. The worker sends pictures and a status: page size, pointer shape, where Mira last pointed, an open page dialog, an open drop-down, the answer to a secondary click and whether the page crashed. A viewer confirms each picture it has drawn. The worker confirms to Chromium at most about thirty times a second and holds a viewer to two unconfirmed pictures, so a slow connection gets fewer pictures instead of a growing queue. A new viewer first gets the latest picture. With no viewer the worker still takes one picture a second, so the latest is at hand for the next viewer and for a page that stops answering. Chromium sends no first frame for a still tab it has drawn before; the worker then takes that picture itself. Only the worker chooses the selected tab, and a tab that a page opens comes to the front.

The view-only stream stays connected across controller changes. A separate input stream carries keyboard, pointer, wheel and composed text during the current control generation. On the server it needs no handover: the operator uses the browser while Mira works. The worker turns them into Chromium input events on the selected tab; pointer positions are fractions of the picture, so they stay right at any zoom. On a touch device the **Show keyboard** button focuses a hidden text field, and what an on-screen keyboard or dictation writes there is sent as text. The host enforces these roles, including on reconnect. Handover closes the previous input process and confirms its exit before model dispatch; the host checks again after command claim while control changes are excluded. Previous model observations are invalidated after human input. Account pause, run cancellation, session logout and operator stop close the display connection. The browser itself has no fixed wall-clock limit.

Mira has no viewer to draw for her. Her click on a closed drop-down gives it the keyboard without opening it, and her next observation names its choices and the selected one in the outline; she changes it with the arrow keys or by typing. Copying reads the selection of the document that has the keyboard, also when that is a frame of another site: such a frame is attached for the question and released again.

Four things a picture of the page cannot show are drawn by the viewer instead. A click on a closed drop-down lists its choices beside the pointer. A secondary click, a long press or the menu key reaches the page as one right click; unless the page handles it with a menu of its own, the viewer opens **Page actions** at the pointer: open or copy a link, copy an image's address, back, forward, reload, copy selection and paste. A streamed Windows tab has the same menu, with **Developer tools**. An alert, confirmation or prompt from the page appears as a small dialog over the picture; the operator answers it, and Mira answers with Return or Escape. The dialog names the site that asks, and only the dialog of the tab on show appears: another tab's waits until its tab is selected, so an answer never reaches a site other than the one in the picture. Space, F4 and Alt with an arrow open a focused drop-down the same way a click does. A page that waits in a dialog answers nothing else, so the worker ends its calls to that page at once, shows Mira the last picture, and dismisses the dialog when the tab is reloaded or sent elsewhere. A crashed page shows a notice while the worker opens its address again in the same tab. HTTP sign-in prompts and a drop-down inside a frame from another site are not shown. A server session has no developer tools window. In both browsers Mira receives what the page reports: each observation lists, once, the console errors and warnings, uncaught exceptions and failed loads since the last one as `diagnostics`. At most twenty lines are kept for a tab, each names its source without the address's query, and they include what the page reported while the operator had control. The stream of either browser also shows where Mira last acted, as a labelled pointer for a few seconds. USB security keys are available in a Windows-hosted session; server sessions have no access to the operator's key.

On the server, **Responsive view** sets the CSS viewport of each tab, and the picture follows it. Phone mode also emulates touch. **Browser default** restores 1280 × 800.

On Windows, **Responsive view** changes the page layout for every tab in the session. Choose Phone, Tablet, Laptop or custom CSS dimensions. Dragging the chat divider in a streamed view applies that panel’s size when you release it. Returning to the directly hosted browser fits the page to the local window. Explicit device presets keep their dimensions across both views. **Browser default** restores the ordinary WebView size. The separate PC window has the same controls next to Developer tools. Ctrl+Shift+M opens or closes them there. Mobile mode enables single-touch input in Chromium, including taps and drags from the mouse. The Windows browser engine and security-key flow stay in use.

## Browser tabs

The workspace tab strip reflects actual Chromium pages, including tabs opened or selected within a website. Sessions with the workspace driver display Chromium in full screen. Older browser images retain their native toolbar. The operator can open a blank tab, switch or close tabs, enter an approved URL, reload or follow the selected tab's own history. Mira continues using its existing `mira_browser_tabs` tool with the same stable IDs. The last tab stays open.

Both controllers can create up to eight tabs. If Chromium has additional native pages, the tab inventory includes the selected page and up to seven others. Saved profiles retain site data between sessions. Each new browser session starts with its approved initial page.

While a process is running, the host periodically samples its tab metadata for the chat and checks whether anyone is using the browser. The host sends it through the authenticated private display socket and keeps the latest sample in memory for the current process and controller generation. A passive read does not capture pixels or replace observation references. Tab actions use the human command queue with the existing owner, epoch, lease and control checks. Navigation validates the destination against the grant, including the exact Chromium history entry selected for back or forward. Tabs outside the approved website scope expose neither their URL nor title.

**Deployment is explicit and independent of the account switch.** Configured sessions use the existing isolated Docker slots and verified Squid/nft proxies. Provision and verify the live host before enabling the account switch. A website scope is not a network firewall.

## Operator controls and run lifetime

- The independent `computer:browser` switch defaults off. Manage it in **Automations → Browser**. Pausing it stops current sessions and blocks new sessions; it does not pause unrelated tools.
- `mira_browser_open` starts a requested task directly. Mira chooses `profile: "saved"` (the default dedicated account profile) or `profile: "temporary"` (fresh storage). Mira can open or control tabs only during an active manual run. Website content never supplies authority.
- `mira_browser_close` returns settled live tabs to the operator. **Stop browser** closes the session and releases its host process. Closing the last viewer starts the inactivity grace period.
- New broad sessions store no fixed `expires_at`. While Mira has control, actions and the idle host supervisor check the run lease, cancellation, account switch, control generation and any run budget. Between replies, the host checks the live process, successful originating run, active conversation and account switches. The supervisor renews at least once per second and fails closed within its short authority lease if checking stalls. Run cancellation, disconnection, conversation archival or deletion, and account pauses revoke access. A manual reply opens its own conversation’s tabs only when the requested work calls for browsing. An unrelated shell job does not keep the browser running.
- An account can have three unclosed sessions, one for each conversation, and the host runs three server browsers in all. The existing process and storage quotas remain in force. Unknown outcomes are never replayed. The host confirms container removal before releasing capacity.
- Login to dedicated Mira or development accounts is permitted only with credentials explicitly made available for the requested work. Password values are excluded from outlines; the model cannot inspect the operator's PC browser or extract saved passwords. MFA, passkeys, permission grants and security approvals on the operator's behalf remain human actions.

## Durable command delivery

`mira_browser_commands` binds each command to a server-reserved tool receipt, owner, run lease and human grant. The host claims it once for the exact durable process/controller generation. A claimed command is never reclaimed or replayed. Browser startup can consume up to sixty seconds; queued commands expire within one hundred seconds and claimed commands within twenty-five seconds. At most one outstanding command per grant, sixty-four commands per grant and thirty-two outstanding globally bound content and work.

Each stage checks the live run, tool receipt, grant scope, process generation and deadlines. Result completion, one-time consumption and final model disclosure remain separately fenced. Images, dimensions, URL origins and element references are validated before delivery. Result content is erased on consumption, cancellation, expiry and conversation deletion; content-free tombstones prevent replay. Provider-independent cleanup also runs in the ordinary Mira executor if the browser host is unavailable.

Navigation invalidates observations. Input delivery remains `unverified`; it is not proof of the website's resulting state. A lost result can mean input happened. Any uncertain input outcome retires access and blocks new changes in that run until reviewed; read-only diagnosis and browser closure remain available. Observation failures do not claim that input happened or block unrelated work. Commands refused before host dispatch are reported as known failures.

## Trusted host lifecycle

`homelab-backend browser-host` runs as a separate host process. It needs the product database and a canonical local Docker Unix socket. The agent, dashboard and browser container receive no socket or general Docker API. The host fixes the installed immutable image and all resource settings. Its only HTTP surface is a loopback health endpoint; commands move through the private database.

The service checks the exact migration set before startup, performs startup/periodic recovery, runs at most three local sessions and drains owned sessions on SIGTERM/SIGINT. Each session independently polls its grant while idle, starting or executing. Authority queries have their own five-second ceilings; a healthy view query cannot extend a hung control query. Cancellation permanently retires the session.

Grant consumption and process reservation commit in one transaction. A crash cannot leave a consumed grant without a recoverable process record. Two global unfinished process slots include unresolved cleanup. A stable host UUID, random process UUID/name/label, immutable image and fifteen-second controller lease bind every lifecycle mutation. No private token is exposed through Chat or human APIs.

Create intent commits before Docker dispatch; the returned ID commits before startup. Settled 400/404/409 rejections are recorded. Cleanup inspects exact ownership and persists any newly discovered ID before deletion, then verifies absence before releasing capacity. Recovery can finish a known-ID deletion after a lost confirmation. Unknown creation plus a not-found name cannot prove absence and retains its slot. Recovery uses the record's original image even after updates. Expired controllers cannot renew, start, execute or confirm cleanup after replacement.

## Fixed runtime boundary

The Rust browser worker controls Chromium over a private pipe. The shared viewer has no dependency of its own. The Windows companion packages the native `@trycua/cua-driver` DLL for its own worker. `deploy/Dockerfile` packages Chromium and Python in the Main image; the browser needs no X server, window manager or VNC server. Packaged browser files explicitly remain readable by UID 1000. `browser-image.json` points its logical `mira-browser` role to the shared `dashboard` registry package and its proxy role to `mira-browser-proxy`; no separate `mira-browser` package is published. Chromium and OS packages refresh through the normal release build; there is no separate driver download or installation during deployment. Browser containers contain no host profiles or model credentials.

The fixed container runs as UID/GID 1000 with a read-only root, no host mounts or published ports, no capabilities, no-new-privileges, bounded temporary filesystems, 1536 MiB RAM, two CPUs and 256 PIDs. Broad sessions use the packaged worker directly under Docker init and the host supervisor; EOF, cancellation and durable recovery clean up its process tree. Automatic container removal and ownership-verified host cleanup remain enabled. Chromium runs with its own sandbox inside this boundary: every renderer gets fresh user, PID and network namespaces, an empty root and Chromium's seccomp filter, so a compromised page process is contained before it reaches the container. The container gets Docker's default seccomp profile plus `clone`, `unshare` and `chroot`, which the default allows only with `CAP_SYS_ADMIN` or `CAP_SYS_CHROOT`. No capability is added, seccomp stays on and the container is not privileged. The host must allow unprivileged user namespaces to a process in a Docker container: `user.max_user_namespaces` above zero, `kernel.unprivileged_userns_clone=1` where that sysctl exists, and no AppArmor rule that denies `userns` to the container's profile (see `kernel.apparmor_restrict_unprivileged_userns` on Ubuntu). Chromium refuses to start when the sandbox cannot be set up; there is no fallback without it. The copy of Docker's default profile is `backend/workspace/src/engine/docker-default-seccomp.json`, taken from the [moby/profiles](https://github.com/moby/profiles) release named by `SECCOMP_VERSION` in `backend/workspace/src/lib.rs`. Updates lists it as Docker seccomp profile and reports a newer upstream release. The profile is Apache-2.0 licensed. Its license is `docker-default-seccomp.LICENSE` beside it and `/usr/share/licenses/moby-profiles/LICENSE` in the images that carry the profile. Do not run the worker outside the container.

The private Docker connection attaches before startup and validates non-TTY framing, UTF-8, increasing request IDs and bounded JSONL. Requests are at most 64 KiB; replies at most 4 MiB. Interactive requests accept initialize, observe, tabs, navigate and act; operator-confirmed uploads use separate bounded begin/part/finish messages. Saved workers additionally accept private profile chunks before initialization; these are unavailable to model tools. The first handshake has sixty seconds for startup; subsequent calls have thirty seconds. These are operation deadlines, not session-duration limits. Invalid output, overlap, EOF or cancellation permanently retires the connection. There is no reconnect or input replay.

The origin ceiling limits observation and input, not subresource requests or page-driven navigation. External egress must be separately enforced before live websites are enabled.

## Confirmed attachment uploads

Browser uploads are private, operator-only operations for a trusted host that has already authorized exact attachment bytes. They require Control, an unused observed main-document file-input ref, and a verified filename, size and SHA-256 digest. In the unified browser, each confirmation binds the transfer to the observed page origin; a separate one-site session is unnecessary. In Chat, select **Take control**, click a file field on the website, then choose **This device** or **Chat attachments**. For manual selection, open **⋯ → Upload file…** and select a current file field. Review the destination and filename, then choose **Send to website**. A local file is added to the current conversation after confirmation. View-only sessions cannot upload. The selected page and file input are rechecked after staging, including the form destination origin. Confirmation is tied to the current controller generation and observation, immutable file ID and SHA-256 digest. Admission and claim recheck ownership, conversation membership and all metadata. The model input schema still rejects uploads and never selects file paths or confirms disclosure.

The browser host alone receives the shared attachment volume with read/write access (`HOMELAB_MIRA_FILES_DIR`), with a 512 MiB memory ceiling for two bounded transfers. Chromium never mounts this store. The host reopens and verifies the selected file, then sends contiguous chunks of up to 24 KiB to the server browser or 192 KiB to the paired Windows browser. Each worker verifies offsets, encoding, size and digest before assigning the file to the approved field. Windows retains assigned files in the private session directory for delayed form submission, removes them on close and recovers abandoned directories on the next browser startup. A transfer shares the operator deadline and the lifetime of its observation. Database commands contain only approved metadata and are scrubbed on claim/completion. Files in an active conversation remain protected by the existing deletion guard.

The adapter copies and verifies at most **25 MiB total across 16 files per browser lifetime** into a private session directory in the container's existing temporary filesystem. Display filenames cannot select directories; every assignment gets its own random subdirectory, inside the existing temporary filesystem. It never mounts the product file store or returns paths. Files remain until Chromium stops so websites can read a selected file later, and session cleanup removes them. Staging consumes the observation deadline; cancellation, quota failure, invalid results and uncertain delivery retire the session without replay.

Assigning a file makes its bytes available to the approved website immediately, even before a form is submitted. An assignment result therefore reports unverified delivery; it does not claim that a website accepted a submission. The Chromium adapter revalidates the live origin and exact input node.

## Downloads

Click a download link to save its file on the device where you are using the browser. In a streamed session the dashboard hands the file to your browser's download manager. The filename in the download notice lets you retry if your browser requires a second gesture. On the paired PC, the directly embedded page and the separate Windows window use WebView2's download UI.

**Save file to chat** in the browser menu attaches a file to the current conversation. In the separate Windows window, choose **Save file to chat**, click a download link within 30 seconds, then confirm the attachment in chat. For an ordinary local download, choose a destination in the Windows save dialog. **Ctrl+J** opens the local download history. You can also choose **Save to chat** on a completed streamed download. The host verifies the current operator, website, link and control generation before importing a file from the page.

In a manual chat, open **Mira’s download access** on the current HTTPS site and select **Allow this site**. While Mira controls that session, she can import a supported file from a visible link on that site into the chat and read its contents with the attachment tools. You can remove access or select another site. A new browser session requires a new grant. Files on a page are untrusted input.

Transfers through the host have a 25 MiB per-file limit and session limits of 100 MiB and 16 files. The worker checks the source document, link, origin, size and digest. A redirect requires a new visible link on the destination site.

The trusted host validates the bytes using the same file types, 25 MiB limit and account/global quotas as normal attachments. The user filename never selects a filesystem path. File readiness, linking to the current assistant response (maximum 100 files per run), and console completion commit atomically. Revocation, expiry, cancellation or a deleted conversation cannot publish a ready attachment. Website filenames, URLs and file bytes are absent from the command journal. The host alone can write the shared store; Chromium cannot mount it.

Chat polls the active conversation and displays the imported attachment. After control returns, `mira_browser_wait` includes current-response attachment metadata so Mira can discover and read a saved text/PDF file. Names and contents remain untrusted data; images need attachment to a subsequent message for model vision.

## Saved profiles

Mira chooses its dedicated saved profile or fresh temporary storage through `browser_request`. A saved session creates or reuses the account-owned **Mira** profile for the configured network, within the existing four-profile account limit and global storage slots. Profile names, cookies, paths and credentials are not model-selectable. The profile is reserved atomically with browser admission; a failed admission cannot leave a profile or grant behind. Legacy exact-site profiles are retained without broadening them.

The profile snapshot preserves website storage. Temporary browsing uses a fresh context. The conversation stores its eligible tabs separately and restores them when the same host and saved profile are available. Website download permission is granted for each manual browser session. Use **Automations → Browser** to see saved profiles and delete saved sign-ins.

The first reservation binds a profile to a stable browser-host UUID. Subsequent use on another host is refused. One unclosed grant per conversation, three per owner and one unfinished process per profile are admitted. While the saved profile is in use, a further session of the account starts with temporary storage instead of waiting; cleanup uncertainty retains both reservations. Profiles are dedicated to Mira and never select the operator's existing Chrome/Edge data.

Chromium writes only to a private **64 MiB tmpfs**, enforced by the kernel with UID 1000, mode 0700 and `nosuid,nodev,noexec`. There are no persistent Docker volumes or host bind mounts. Filling browser cache or site storage reaches `ENOSPC` instead of growing server-disk usage. The existing three-process and 1.5 GiB container-memory limits also apply.

The trusted host restores a private compressed snapshot before initialization. On shutdown, input is revoked immediately and only the output side remains open for a checkpoint. The adapter closes its owned Chromium process before capturing regular profile files. The existing bounded checkpoint and unconditional container removal remain responsible for interrupted shutdown. The worker captures regular files after native cleanup, omitting runtime links. It refuses symlinks, hard links, traversal, conflicting paths, more than 5,000 entries, over 64 MiB of file contents or over 96 MiB of decompressed serialization. Private 32 KiB chunks preserve the ordinary wire limits. The host bounds checkpoint collection/persistence to 4.5 seconds and then removes the container even if saving fails. Interrupted, malformed or oversized checkpoints retain the previous saved snapshot. Browser cleanup completion does not guarantee that its latest changes could be saved.

Each private database snapshot is capped at **25 MiB of encoded payload**, with a database constraint. Profile creation reserves one of **16 unique global slots** before any browser admission, bounding live snapshot payload across all hosts to **400 MiB**. Four profiles per account still applies. Capacity is reclaimed only when an unused profile is deleted. Atomic saves serialize with controller recovery and require the exact current, unexpired process lease; removed or replaced controllers cannot overwrite later data. Snapshot contents never enter public metadata, tool results, receipts or logs.

Deleting an unused profile in Browser settings requires fresh human verification and confirmation. Once every grant and process has closed, deletion atomically clears its snapshot and releases its slot. Deleting a conversation or stopping a run does not delete its saved profile; use Delete profile explicitly.

Profiles contain sensitive site sessions and now belong to the product database's existing backup, access-control and retention boundary. The 400 MiB quota covers live snapshot payload; PostgreSQL indexes, MVCC, WAL and backups require the normal database disk monitoring and retention policy. This feature adds no separate encryption.

## Configuration and qualification

The host reads only explicitly provisioned settings:

- `HOMELAB_DASHBOARD_DATABASE_URL`: private product PostgreSQL connection.
- `HOMELAB_MIRA_BROWSER_CONFIG`: absolute path to a nonsecret JSON file containing `hostId` (stable UUID), `socketPath` (canonical local Unix socket) and `imageId` (`sha256:` configuration digest of the installed image).
- `HOMELAB_MIRA_BROWSER_HEALTH_PORT`: loopback-only health port, default 3441.

Build with `cargo build --locked -p homelab-backend`. Start the host with `homelab-backend browser-host`. This documents the package, not authorization to activate it in production. The host uses no model login or provider credential. Deployment must give only the trusted host its required engine/database access and preserve the host UUID across upgrades.

Use the real development applications for manual browser checks. The repository has no automated test suite; inspect the affected browser operations when changing their implementation.

The release workflow builds Main once and publishes it as `dashboard`. The logical service, browser and code-runtime roles in the release manifests all point to that immutable dashboard reference. `browser-image.json` also identifies the separately published proxy. Host provisioning and updater consumption remain required before production activation.

## One page logic for both hosts

The server's headless Chromium and the WebView2 of the Windows app speak the same DevTools protocol. What is done to a page and read out of one is therefore written once, in `backend/browser/src/page.rs`, and each host supplies the connection plus what only it can know: where Mira's pointer is drawn and which page waits in a dialog. The module holds what Mira is shown of a tab (picture, outline and element references), when that has gone stale, when a tab is hidden from her, her actions with their key table, the handling of closed drop-downs and copying the selection out of the focused document. A host implements three small interfaces for it: the connection, the scene (pointer and dialogs) and the workspace (tabs, pictures and who changed a tab last). The server worker uses it for all of these. The Windows browser still has its own code for them and moves over piece by piece.

## Using the browser together

On the server the operator and Mira use one browser at the same time. Looking at a tab never takes it from Mira, and neither does input: the operator can click, type, switch tabs, use the address bar and the clipboard while she works, in her tab or another one.

Mira works in her own tab, which need not be the one on show. Her opening or selecting a tab moves the view only when nobody watches, or when the view was on her tab and the operator has left the browser alone for ten seconds. A tab her own tab opens behind the view becomes hers and stays there. Her pointer is drawn only for viewers of her tab.

What she observed of a tab holds until the operator changes that tab with a key, a press, the wheel, a tab command or a paste. Her next action there does nothing and is answered as stale, and she observes again. A pointer that only moves, and input in another tab, leave her observation valid.

While the focus of a tab is in a field for a password or a one-time code, and the operator typed there last, Mira gets a blank picture without an outline or diagnostics and cannot act in that tab. Focus inside a frame of another site counts as such a field, because it cannot be looked into. The view says so. Tabs share the profile's sign-ins, so a site the operator signs in to is signed in for Mira too.

**Pause Mira** is the handover described below. It is needed for file uploads and downloads from the page, and whenever the operator wants her out of the browser altogether. **Resume Mira** returns it. A browser on the Windows PC still changes hands: only one of them uses it at a time.

## Human takeover and file controls

The live viewer never requests model observations while displaying frames. Passive status polling carries controller and file-control metadata without repeatedly transferring screenshots. Only the signed-in owner can view or control the session; website HTML never executes in the dashboard document.

Takeover atomically changes the controller generation under the account lock. Queued, claimed, unconsumed and not-yet-finalized model work must settle first. After **Pause Mira**, while the human owns the browser, model tools cannot enqueue actions or read new observations. Returning control requires an idle operator command queue. The host revokes the old input stream, confirms its process exit and invalidates old model references before dispatch. Closing the dialog leaves control with the operator.

Human interaction uses the native page on its paired PC or the private stream in other clients. It is not recorded in Chat, tool receipts, audit content or a React Query mutation cache. Neither stream reconnection nor a control change replays input. Password values remain excluded from model page outlines.

While you control the live page, clicking a file field, its label, or a button that opens Chromium’s file chooser opens the dashboard upload confirmation. A recognized same-site download link starts a device download. Older workers can use the explicit file actions in the browser menu.

The host monitors the selected top-level document only while an authenticated input connection owns it. A click creates one target that expires after 60 seconds. Navigation, tab changes and handing control back invalidate that target. Each transfer checks the live document, controller generation and origin again. A clicked download must still point to the same HTTP address. Cross-origin frames, blob downloads and redirected downloads are outside this transfer path.

### Display and observation retention

Live pictures travel through bounded memory over the private stream socket and
the authenticated WebSocket. The worker keeps only the latest one, at most
2 MiB, and each viewer at most two more in flight. They are neither written to
files nor added to model or product conversation history. Operator file
controls retain only the latest observation metadata for up to 60 seconds,
never a picture.

Model-requested observations remain separate. Their database result is cleared
on consumption or retirement. Existing native Codex compaction bounds visual
context and replaces old image history; the obsolete provider thread is then
deleted, with failed deletions retained for retry. Uploaded and deliberately
saved attachments keep the ordinary conversation-file lifecycle.

When qualifying or reconnecting the pinned outbound bridge, preserve each proxy
endpoint's fixed address, com.docker.network.endpoint.ifname=external and
gw_priority=1. Confirm both proxy routes with real Chromium before declaring
the network healthy; a healthy container alone does not verify external routing.

### Browsing from chat

For work on a new public site, Mira can open a temporary profile on the server, navigate, fill a form and interact with the page without an operator handover. Opening another profile does not replace an active browser window in the chat.

To work on a signed-in page in the paired Windows browser, open the site and use **Return to Mira** when you have control. Mira can then activate visible page controls, edit fields, submit ordinary forms, drag a card between drop zones and scroll the pane under the pointer. Each action uses a fresh observation of the selected tab. Takeover invalidates that observation immediately.

The handover covers the current HTTPS site in this chat run. Another site needs its own handover for these controls. Update the Windows app as well as the dashboard to use them. An earlier client can provide filtered text when supported. New sign-in prompts, security keys and the dashboard's own approval screens stay with the operator.

### Model control on the server

Model observations capture the selected tab through Chromium's own screenshot
call, directly to memory. Tab identities and the current address arrive as separate validated metadata. Native model input is sent as Chromium input events: pointer movement,
single/double/right clicks, dragging, wheel input, key combinations and literal
text at the current caret. Text is inserted directly and never passes a shell or a clipboard; model input never reads the operator's PC clipboard. The viewer shows where Mira last pointed for a few seconds after each action.

Each native action consumes a fresh observation, checks control ownership and
the same selected document, and validates coordinates against the captured
dimensions. Website refs remain available for precise element actions. While a
page dialog is open the observation says so, and only Return and Escape act. The model receives neither a shell nor a
CDP endpoint. Password extraction, operating human security confirmations and
unconfirmed file transfers remain outside the model tool contract.

### Operator clipboard

While the operator has control, Ctrl/Cmd+C and Ctrl/Cmd+V transfer plain text between their PC and Chromium. The browser menu also offers **Paste** and **Copy**. On the server, copy takes the text selected in the page or in its focused field, and paste inserts text at the caret; the remote browser has no clipboard of its own. If the local browser cannot transfer clipboard text, a small text field opens in the viewport. Ctrl/Cmd with + or − magnifies or reduces the local view, and Ctrl/Cmd+0 fits it to the pane. Transfer is limited to 8,192 characters, preserves Unicode, and requires an explicit user gesture. View-only sessions cannot transfer text. The authenticated same-origin endpoint and private host socket recheck owner, process and console epoch. The host serializes clipboard work with browser commands and waits for in-flight input before handing control back. Text is held in memory only: it is not a chat attachment, tool result, database command or log entry. No automatic clipboard synchronization, file transfer or credential extraction is exposed.

Mira, the browser host and the browser worker start with a zero core-file limit. Use `--ulimit core=0` when a diagnostic container overrides these entrypoints, so an abort cannot leave a multi-gigabyte user core dump on the host.
