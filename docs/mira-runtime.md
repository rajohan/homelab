# Mira models and runtime

`backend/src/mira` contains the Codex app-server adapter and the executor. The
`homelab-backend` binary also provides the runtime qualification command. The product core adds authenticated dashboard APIs,
durable state, scheduling and explicit product tools; see [Mira](mira.md). The runtime's stdio connection is private, and auth and dashboard builds remain
independent. This document describes the runtime and its qualification procedure.

The executor reaches a model provider only through the `Runtime` contract in
`backend/src/mira/runtime.rs`: inspect each account it runs on, name the account that
runs a model, advance a requested sign-in, carry one claimed run to an outcome, and
clean up provider state. Queueing, leases, budgets, tool authority and the stored
conversation stay in Mira. A tool call from any provider goes through
`runtime/tools.rs`, which checks the run's authority, records the receipt, dispatches
the call and returns the result in no provider's wire format; a runtime only translates
the call and its result. A chat or task run shows what it is doing through
`runtime/progress.rs`, saves the provider's own tool calls, such as its web searches,
with `tools::receipt`, and takes the operator's messages and task changes from
`runtime/guidance.rs` while it works. Codex and Claude are the two implementations.

A question card leaves the run free to continue independent work. During a
one-use approval the requested action waits. Both providers can submit
independent dashboard reports during this wait. Other changes stay in order.
The action must regain exclusive access and pass the approval, expiry and
lease checks before it can proceed. If the only remaining work depends on
the answer, Mira tells the operator what is waiting.

The first executor heartbeat waits for both configured accounts to report.
Subsequent checks run independently, 30 seconds after the previous check
finishes or on a login update. The dashboard and queue require a fresh executor
heartbeat and a connected account checked less than 90 seconds ago. They allow
up to five seconds of forward clock skew on account checks. The executor can
accept work when at least one connected account offers a model, unless a
deployment is draining it.

A further provider implements `Runtime` with an `Account` of its own: its inspection
with its models, the models it runs, and a run that translates its stream into
`Progress`, its own tool calls into receipts and each `Guidance` into its own way of
reaching a running turn. The executor's `Providers` routes to it, and the dashboard
lists it without changes.

## Operator workspaces on Main

Chat and operator-initiated tasks use the provider's native web search. When repository work needs a terminal or file edits, Mira opens the conversation's isolated checkout with `mira_code_workspace_open`, on either provider, and works in it through Mira's checkout tools, in the same turn: `mira_checkout_exec` runs a bash command, `mira_checkout_read`, `mira_checkout_write` and `mira_checkout_edit` read, write and change a text file, and `mira_checkout_search` searches the files with ripgrep. Each call runs a small helper in the guest, confined to `/workspace/repo`: a path may not leave it through `..` or a link. A command runs for 120 seconds unless the call asks for up to 600 and returns its exit code and the start and end of its output. Everything it started ends with it, also processes that left its process group or session, and the same happens when the call is given up, for example when a delegated agent loses access. The command runs as the same user as the helper and could kill it first, so the host checks how the helper ended. The helper also fails when what the command started keeps starting other processes faster than it ends them. When it did not finish or failed, the host ends every process in the guest but the ones that hold it open before the call's slot is free again, and closes the workspace without saving when even that fails. The same cleanup runs before a workspace is saved. A snapshot is refused as busy while a call still runs or is being settled, and no call starts while one is taken, so a snapshot never reads what a command changes during its cleanup. A search reports when its output was cut short. A command's or search's output keeps its first 16 KiB and last 48 KiB, and a read at most 100,000 bytes, measured as the JSON the result is returned in, so control characters cannot make a result larger than the 256 KiB the host takes. Files of up to 4 MiB are read and edited, and binary files are refused. A read returns up to 2,000 numbered lines; it cuts a line at 2,000 characters and lists the lines it cut, which a command reads whole. One call carries at most 1 MiB, measured as the JSON it is sent in, so a larger file is written in parts; Claude's endpoint takes a call of that size with its MCP envelope. Deleting files and anything else a command can do in the checkout is allowed; the snapshot records deletions and new files as edits. A delegated coding agent works in the same isolated checkout, with the same tools, while the operator's run the work came from and every run that passed it on still work. That run checks the combined result and keeps the credentials and publication tools. Ordinary messages and read-only reports leave the workspace asleep. The host prepares the repository and its dependencies before disconnecting the guest from the network. Official-source readers can supply additional upstream release material.

The editable checkout stays offline after setup. In direct chat, use
`mira_checkout_network` with the workspace open for a command that needs
public HTTP or HTTPS, such as checking public dependency metadata. The
[reviewer](mira-permissions.md#approve-for-me) assesses the exact command.
The broker checks the run, owner, command and current conversation and
consumes the authorization once. A separate guest starts in an empty directory
with the public proxy and a 90-second command limit. It has no access to
the checkout, saved edits, credentials or private network. Only command
output and status return. Keep private data out of the command itself.
If the network slot is busy, the command cannot start. If the result is
uncertain, check the outcome before sending anything again.

The Main host verifies the run lease and owner for every call. Dashboard credentials, the Docker socket and the run lease stay outside the workspace. On completion the host saves the conversation's changes and removes its container. The workspace belongs to the run, so a run stopped while its workspace was opening leaves nothing to review: that open counts as failed, not as an action with an unknown outcome. Publication uses `mira_code_workspace_snapshot` and the existing check and GitHub integration.

Main keeps up to three workspaces open at once, one for each operator run that opened one, so three chats or tasks can work in code at the same time. Each has its own container, named for the host and the run, and the agents a run delegates to work in that run's workspace and take none of their own. A conversation has one workspace at a time, because its edits are saved when the workspace closes and the next run starts from them. Main keeps at most twelve sets of saved edits, each for a week after its last save: one for a conversation and one for a task's source preparation, whatever commit of `main` that preparation started from. An open workspace takes its place before its container starts and holds it until it has saved. When all twelve are taken, the least recently saved edits that no open workspace holds are removed to make room, so old saved work never keeps a new workspace from opening. A task's edits saved on an earlier `main` are not carried over: its next workspace starts from the current `main` and its save replaces them. When a workspace cannot open, the host's log names the step that failed. A workspace closes when its run releases it at the end of the run, and otherwise within about 12 seconds of the run's lease ending, the run being cancelled or Mira losing access; a call it cannot settle closes it without saving. When the host process starts, it removes every workspace container left on the host. Bootstrap is the one step with network access, so a workspace's preparation and the Main code check take the code network in turn, in the order they asked for it, and neither waits behind a stream of the other. A workspace waits at most two minutes for the network before its preparation starts.

When no workspace can open, `mira_code_workspace_open` says why, in the tool result and on the run's activity row. With all three held it names who holds each, the agent or Mira, the conversation and for how long, for example `All 3 Main code workspaces are in use: Mira in "Fix the login" for 6 min; Coder in "Update Bun" for 2 min; Mira in "Release notes" for 40 s.` The activity row names every conversation. The model reads a title only for its own conversation, or when the run may read the operator's conversations and search their history and that conversation allows history; otherwise it reads `Mira for 6 min`. It also says when an earlier run in the same conversation still holds or saves its workspace, when a code check or another preparation kept the network for two minutes, when a release or Proxmox maintenance is under way, and, for a delegated agent, when the run that asked has no workspace open. A tool call or snapshot refused because another call in the same workspace is under way still reads "Another Main workspace operation is in progress."

## ChatGPT model selection

Chat and Automations use the shared catalog of models and their capabilities.
Changes to model, thinking level and speed apply to the next run. Existing runs keep their frozen model settings. Code jobs record their own execution target.
Display preferences apply immediately. Permission changes revoke delegated approvals
and apply to new actions in the current run. Recall restrictions prevent further
retrieval but cannot withdraw context already sent to the model.

The executor refreshes Codex's native model catalog and reported quota, and adds the
Claude models while Claude's subscription is accepted, whether or not ChatGPT is signed
in ([Claude through Claude Code](#claude-through-claude-code)). When an account check fails, the executor
keeps its last catalog for display. A cached entry cannot authorize a run.
An unavailable default can stay selected. Scheduled work can proceed on
any available model in its configured lead, fallback and partner choices.
Without one, an automation waits before consuming its occurrence.

The executor binds a run to the account selected at claim time. A catalog
change during dispatch does not redirect the request to a different provider.
Only the configured fallback or partner can take over. See
[model selection](mira-chat.md#models-and-fallback) for the order of overrides,
deadlines and limits on retrying work.

[Collaboration](mira-chat.md#collaboration) runs under the same lease, time
budget and cancellation as the lead. The two initial proposals have no tools.
The lead can use `mira_collaborate` for up to eight follow-ups, with one
background investigation at a time. It collects a pending answer with an empty
request. A synchronous request may name up to eight exact repository paths.
The checkout rejects links in an assigned path and files with multiple hard links.
Each private turn reuses the lead's current permission checks with a smaller
tool set and separate call identifiers. The partner has no persistent provider
thread, personal history, shell, publication tools or access to operator prompts
for approval. The lead's context indicator measures its own provider window.

Inference uses the ChatGPT and Claude subscriptions only. The executor's OpenAI API key
is used for [Memory and Knowledge embeddings](knowledge.md#search-and-embeddings) only.

The [official app-server protocol](https://learn.chatgpt.com/docs/app-server) provides
authentication, streaming, thread restoration, host tools and interruption over a
private child connection. Its experimental status remains a production-readiness
gate. This pilot uses the documented native login for a personal self-hosted setup.
Evaluate [Sign in with ChatGPT](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server)
before broadening distribution or hosting scope. Never extract another client's
credentials or rely on undocumented endpoints.

## Set up and check the Codex runtime

Use Bun from `.bun-version` and install the root lockfile with `bun install --frozen-lockfile --ignore-scripts`. Mira pins the official
`@openai/codex` package, including its native platform package, in the root manifest.
Run `bun run build mira`. Use the generated `apps/mira/dist/runtime/codex`
(`codex.exe` on Windows) or `/app/mira/runtime/codex` in the Main image.
The build extracts system-skill fingerprints and installs the complete release-owned upstream
skill trees beside the executable. Work runs register only enabled packages with
native Codex discovery; see [Mira skills](mira-skills.md). System wrappers may change the user
or discard `CODEX_HOME`. Scripted launchers are rejected. Regenerate schemas and
repeat the protocol checks if a runtime update changes that contract. Use the
connected provider's catalog for model IDs and effort values. Listing a model
offline cannot establish whether a signed-in account can use it.

Create an empty model workspace and a separate private Codex home outside the source
checkout. Protect the latter with owner-only permissions; on Windows use an
equivalent owner-only ACL. The pilot command does not install services or set ACLs.
Keep this profile separate from any existing login.

Example nonsecret external configuration (replace paths for the selected host):

```json
{
    "command": "/app/mira/runtime/codex",
    "codexHome": "/var/lib/homelab-mira-pilot/codex",
    "workspace": "/var/lib/homelab-mira-pilot/workspace"
}
```

The dashboard's Chat connection status lists every provider account with the same
states: connected, signed out, sign-in expired, or unavailable when it could not be
checked recently. It verifies the stored ChatGPT login with a
managed-authentication refresh during periodic inspection and after login. Expired or
revoked credentials are shown separately from connection failures. Quota telemetry is
optional: a quota-service error alone does not block model discovery or inference.
Turn preparation reuses the periodic authentication check and refreshes again only
if the provider rejects authorization.

An operator with Run jobs and Worker control permission can select **Sign in again**.
The existing native device-code flow supplies an OpenAI link and one-time code directly
in the chat's attention slot on the composer. Only the initiating operator sees that code. Complete the login on OpenAI's
page; the dashboard confirms verified success and refreshes the model catalog.
The code is cleared after completion, cancellation, expiry or executor restart.
Provider credentials stay in the existing private Codex home.

In Chat, open **Connections** and find **ChatGPT**. **Sign out** disconnects the
shared subscription for Mira and all specialists. **Switch account** also requests
a new device code. Cancelling the code leaves ChatGPT signed out. Use **Sign in**
to reconnect. Claude, voice billing and the operator's Homelab session stay in place.

Both actions require a fresh operator verification and an idle executor. A
specialist can use ChatGPT even if its parent uses another provider. The executor
checks that the same account is still connected before calling `account/logout`.
It checks `account/read` again before starting a new login. A restart interrupts
an outstanding switch. Check Connections before trying again. The executor keeps
queued work and conversation history. It rebuilds context on the next ChatGPT
turn and drops quota information from the previous account.

In the Linux deployment, mount `/var/lib/mira/codex/skills` as a private tmpfs using
the settings in `deploy/compose.mira.yaml`. Codex regenerates its system skills on
startup. The builder records both the complete file tree and the system skills
returned by `skills/list` in an empty workspace. Mira checks both against the
running image. Check every file, including files in folders absent from the
exposed catalog. Package the backend and the runtime together. The rest of the profile
persists across releases. Apply the same mount to separately managed Compose files.

Messages waiting for their account's authentication display the reason and retain
their existing queue identity. The normal Stop control cancels them. Reconnecting resumes unstarted
messages automatically; failed or uncertain turns that already reached the provider
are not replayed. Connection failures retry automatically without requiring a new login.

For initial host setup, the native executable with the same explicit `CODEX_HOME`
also supports `login --device-auth`. For the optional runtime qualification, run:

```sh
homelab-backend codex qualify /absolute/path/to/pilot.json
```

This makes real synthetic model calls using that login's allowance. CI never invokes
it or needs provider credentials. An optional `model` field selects an advertised
model; otherwise use the catalog default. Catalog presence alone is not entitlement.
The command succeeds only after a completed response and all lifecycle checks.
The workspace must be empty, outside a repository and without ancestor project
configuration. Validation returns canonical paths used unchanged by the child.
The dedicated home cannot contain custom configuration, instructions or skills;
Codex's own generated `.system` skills are permitted. Project document loading is
also disabled. Effective configuration, including system layers, is checked before
creating a thread: any configured MCP server fails closed, even if disabled. An
empty `mcp_servers={}` CLI override does not remove existing server entries in this
runtime version and is not used as an isolation guarantee.

## Claude through Claude Code

Claude is an optional second provider. It is off unless `HOMELAB_MIRA_CLAUDE_COMMAND`
names the Claude Code executable by absolute path. The root `package.json` and
`bun.lock` select the Claude Code version, as they do for Codex, and the Mira image
carries that executable at `/app/mira/runtime/claude`. The image's root file system is
read-only, so `HOMELAB_MIRA_CLAUDE_HOME` must be writable there; a directory under
`/tmp` is enough, because the process keeps no session and gets its token from the
environment. With it set, two more are required:
`HOMELAB_MIRA_CLAUDE_HOME`, a private writable directory for the process's state, and
`HOMELAB_MIRA_CLAUDE_OAUTH_TOKEN`, the subscription token that `claude setup-token`
prints. Claude Code documents no sign-in that a remote page can drive, so the operator
runs that command on their own machine and stores the token as a secret; the dashboard
has no Claude sign-in. `HOMELAB_MIRA_CLAUDE_MODELS` optionally limits the offered
model IDs, comma-separated.

The models come from Claude Code itself: Mira sends the `initialize` control request
the Agent SDK sends, which makes no model request, and offers each selectable model
under the ID its row resolves to, with the thinking levels Claude Code lists for it
(low, medium, high, xhigh, max). A newer Claude Code therefore brings its models and
levels with it. The list is read at start and then hourly; a listing that fails is
tried again after five minutes and keeps the models offered so far. Until the first
listing, and when no listing has succeeded, the default IDs (or the deployment's) are
offered with low, medium and high. Fast mode is not offered: it is billed as extra
usage, outside the subscription.

Each run starts one `claude -p` process with a cleared environment, its own state
directory, an empty working directory, no built-in tools, no session persistence and a
replaced system prompt. The conversation comes from the dashboard's own record on every
run, so no provider session is kept and nothing has to be resumed. The run's tools are
served to the process by a loopback MCP endpoint that exists only for that run and
requires a random bearer token; each call goes through the same authority check and
receipt as a Codex tool call. The dashboard's report-only readers, such as inventories,
logs and status, are declared read-only, so Claude Code may send several such calls at
once. They run alongside each other; any other call, including the browser, the screen
and Mira's own tools, waits for the run to itself. Claude Code names the
model's call in the request's `_meta`, and Mira keys the receipt on it, so a call it
sends again is refused instead of run twice; without that name the call gets an ID of
its own. Like Codex, a run takes at most 16,384 calls. Claude Code gives a call 16
minutes, longer than the ten minutes `mira_wait` waits and image generation's 5, so
Mira's own limits end a call first. The reply is read from the relayed model stream. The tools are fitted to what Claude takes: every input is declared as one object, alternatives at the top of an input are merged into it with the valid field sets named in its description, and output shapes are left out because a call is answered with text.

Manual work and eligible summary reports get Claude Code's `WebSearch` tool
under the same rule as Codex web search. The morning brief and its specialist
steps run without either search tool. Claude searches run at Anthropic and
are covered by the subscription.
`WebFetch` stays off: it fetches from the Mira host, which would let a page's text
steer requests at the private network.

Attached images go to the process as image content in its one user message: PNG, JPEG,
GIF and WebP up to 5 MB each. Claude models are therefore offered as reading images,
which also offers them the screen and browser observation tools; a picture a tool
returns reaches the model as image content. The thinking level chosen for the run is
passed on as Claude Code names it.

Claude makes no images itself. A chat run on Claude is offered `mira_images_generate`
instead: the tool starts a short Codex turn of its own with only image generation
enabled, so the image is made through the ChatGPT subscription and not the API key, and
the finished image is attached to the Claude run's reply like any generated image. That
turn gets the description and nothing else of the conversation, keeps no thread, and is
given five minutes. It runs on `HOMELAB_MIRA_IMAGE_MODEL` when that is set, otherwise on
the pinned Codex model or the subscription's default. The tool is not offered to Codex
runs, which generate natively, to delegated assignments, or where generated files have
no directory.

Claude is ready on its own: its models are offered, and its runs start, while
`claude auth status` accepts the token, whether or not ChatGPT is signed in. The
Connections menu and the chat's attention slot show it like ChatGPT, without a
sign-in action. Image generation still goes through Codex and fails while ChatGPT is
signed out.

A chat or task run on Claude shows its work like a Codex run. Claude Code is started
with `--include-partial-messages` and `--thinking-display summarized`, so the run's
activity follows its thinking summaries, its replies, its Homelab tool calls and its
web searches, and each finished search is saved among the run's receipts. The Agent SDK
passes `--thinking-display` in the same way, but Claude Code leaves it out of `--help`;
without it a session that has no terminal omits thinking text. Claude Code compacts a
long conversation within a turn by itself, and the activity shows it while it does.

The process reads its input with `--input-format stream-json` and the input stays open,
so a message the operator sends while the run works reaches it like a Codex steer. Mira
writes the message with an identifier of its own, and `--replay-user-messages` makes
Claude Code repeat it once taken, between model requests, or name it among the messages
its turn consumed. Only then is the message marked delivered, so it is not also queued
as a new run. Claude Code repeats the run's first message as well, attached images
included; a repeated message longer than a line Mira reads is passed over. A message the
turn did not take starts the next turn in the same process, which carries the run to its
outcome; when Claude Code takes it neither way within 30 seconds of the turn ending, the
run fails and the message is not replayed. A task run takes changes to its task the same
way.

Installed skills reach Claude as they reach Codex. Every run's instructions list the
enabled packages the run may read, each with its id, title, description and package
hash, and the model reads a skill with `mira_skills_read`. A `$name` mention in the
request, or in a message sent while the run works, brings the named skill's SKILL.md
along: Codex gets its own skill items for the names it discovered, and Claude gets the
first 24,000 characters of each file, paged as `mira_skills_read` pages it, and reads on
from there. Claude Code's own bundled skills stay off, and no skill's bundled scripts
run. See [Mira skills](mira-skills.md).

Both providers get the same delegation instructions when the run may delegate.
For a named assignment, `mira_agents_delegate` returns the specialist and conversation
ID. To verify their answer, match that ID to a completed entry from `mira_wait`.
A wait can also return other results or wake on an operator message. A flow still
needs its remaining steps and checks. The Assignments panel shows the recorded work
independently of what the model says in a reply.

Claude Code and Codex also share the screenshot budget and continued
computer assistance (see below): when a run's images fill the budget, Mira ends the
Claude Code process and starts a new one in the same session. It gets the run's request
again, the updates the operator sent while the run worked, what the run has written so
far and its 64 most recent tool outcomes, and goes on with a fresh observation. A `compact_boundary` from Claude Code drops the earlier images
as well. Continued assistance writes its next turn into the same process.

Claude's allowance comes from the `rate_limit_event` messages Claude Code streams during
runs; nothing is read from its credentials or asked of the API outside a run. Claude
Code reads the account's windows from every response and reports them when they
change, so each run reports them with its first response. An event's `unifiedWindows`
give the session (5 hours), the week and, for accounts that have one, Fable's own week,
each with its share used and reset, whatever its status. These three are the windows
the quota shows. The event also names the window that limits the account at the time;
it carries a share used only once a warning threshold is passed, and a refused request
leaves none. When it is one of the three it is applied last, so a refusal shows at
once; other limits Claude Code names, such as a model's own week or extra usage, are
left out. A share used becomes the share left. A window keeps its last reading, marked with when it was reported,
until the window resets, or for a week when it names no reset, across checks and
restarts. Windows Claude Code has not reported are unknown, never full. Running a conversation on Claude retires its stored Codex thread, so
a later Codex turn starts a new thread from the dashboard's record and the old one is
deleted by cleanup.

A run removes its copies of attached images and its instructions file when it ends.
What a run the executor did not see to its end leaves behind is swept for every
provider, from each one's private directory, once the run is no longer queued or
running and the leftover is a day old.

## Protocol checks

1. Initialize a fresh private stdio connection and inspect authentication without
   logging email, account IDs or tokens.
2. Stream a response and call a registered synthetic echo tool with validated input.
3. Stop/reap the process, reopen it and recover the random marker through stored
   conversation history.
4. Interrupt an active synthetic tool call and require an interrupted terminal event.
5. Complete another turn after interruption.

Verify the effective home before counting a run as isolated. Repeat with the
pinned executable and a dedicated, separately approved account.

## Streamed replies

Message deltas are provisional. Each completed provider message replaces that item's
provisional text, including missing final chunks and corrections. Reply IDs and Unicode
code-point offsets remain stable as earlier parts change; duplicate completion events
and late deltas do not duplicate text. A part without confirmed completion is marked
as interrupted once later replies or run completion close it. It is not promoted to
successful recall merely because the overall run completes.

## Failure behavior

The transport limits frame size, queued requests and concurrent host calls. It drains
stderr without copying provider diagnostics into reports, validates protocol
boundaries, and rejects pending calls on EOF, malformed input and timeouts. Timeouts
retire the connection; potentially started work is not automatically replayed.

One active turn is allowed per adapter. Host tools must be explicitly registered for
the restored thread, validate inputs and honor cancellation. Unknown tools, unrelated
thread/turn calls and repeated call IDs are refused. Command/file approval requests
are declined; permission requests receive no grants. Native shell, connectors,
plugins, browsing and computer features are disabled for this synthetic pilot.

The child receives a minimal OS environment and an explicit Codex home; its user-home
environment also points to that directory. Ambient API
keys and GitHub tokens are not forwarded. This environment filtering is not an OS
security sandbox: production execution still needs its planned service identity,
filesystem/network restrictions and scoped service adapters.

## Deployment qualification

- The product core now persists conversations, turns, outcomes and tool receipts
  separately from provider IDs. Authenticated dashboard operations and scoped product
  tools are implemented. Retain the reconciliation rules when adding external effects;
  an uncertain receipt must not become an automatic retry.
- Enforce service-owned directories and process/resource restrictions. A configured
  executable/path is operator authority, not user chat input.
- Check replacement and drain coordination during a release rehearsal. The
  executor records a drained window after active work and logins settle.
  Its pinned dependencies follow reviewed Homelab releases.
- Qualify the Windows companion and bounded driver, including the actual desktop
  acceptance in [computer control acceptance](mira.md#computer-control-acceptance). No desktop readiness is implied here.
- Verify API funding for calls, dictation, read-aloud and embeddings separately from
  the connected accounts used for background work.

## Effective runtime isolation

Initialization must return the canonical dedicated `codexHome` before account inspection. Effective configuration must retain every disabled capability, web search disabled by default, file-only credentials, the OpenAI provider and no custom provider definitions or MCP servers. The run's authority enables live search for manual work and eligible summary reports. Thread start and resume must also report `modelProvider: openai`.

The root `package.json` and `bun.lock` select the Codex version. The Mira build starts that exact native executable in a temporary unauthenticated profile, extracts its bundled system skills and writes their SHA-256 fingerprints beside the packaged executable. No second version or hand-maintained hash list is committed. The native runtime refreshes its own generated cache during initialization; Mira checks its contents and effective catalog before creating a thread. Extra, missing, altered or linked entries still fail closed. Dependency PRs update the package and lockfile; the build regenerates the skill metadata automatically.

Check initialization, effective settings, skill integrity, model discovery
and isolated thread creation without credentials. Then exercise streaming,
tool calls, resumption, interruption and recovery in the separately approved
[protocol checks](#protocol-checks).

Effective configuration must also preserve the supported official OpenAI/ChatGPT
base URLs. Endpoint overrides, notification commands, instruction/compaction/catalog overrides, external telemetry
and alternate thread-storage paths fail initialization. The adapter force-reloads
the complete skill catalog for its empty workspace and accepts only the exact
pinned system skill paths; administrator skills and discovery errors fail closed.
The echo qualification validates its input nonce and returns a different random
receipt, proving both argument delivery and tool-output propagation.

The native executable must report the exact pinned Codex version under the scrubbed
child environment. The version probe has a time and output limit. Thread start and
resume also validate the effective canonical workspace, empty instruction sources,
the `on-request` approval policy, the `auto_review` reviewer and a read-only
sandbox without direct network access. Host, GitHub and workspace actions go
through Homelab's own tools and [approval policy](mira-permissions.md#approve-for-me).
The default sleep tool is disabled with the other ambient capabilities.

Resume qualification requires the exact earlier receipt without another echo-tool
call. Recovery requires exactly `MIRA_READY`; a refusal that merely contains the
marker fails. Cancellation is rechecked after listener registration to close the
abort race. Record results against the runtime version being qualified.

## Visual tool output

The [visual adapter](../backend/src/mira/runtime/visual.rs) turns a browser or
computer observation with pixels into text and one validated PNG or JPEG.
Windows controls-only reads and local comparisons return text alone.
Text that resembles JSON stays text. The [Codex adapter](../backend/src/mira/codex/mod.rs)
passes images as `inputImage` data URLs. It never fetches a URL or reads a
caller-supplied file to assemble a tool result.

Each image can be up to two MiB, 8192 pixels per side and 16,777,216 pixels in total. The Rust adapter bounds metadata to 256 KiB and the serialized result to three MiB. The `imagesize` crate checks the format and dimensions from image headers. This is a metadata
and resource boundary, not a guarantee that every compressed image can decode.
Invalid output produces a fixed failure response without returning input bytes.
Cancellation is checked after the host tool completes, before images are emitted.
The pinned runtime uses explicitly enabled code mode and code-mode interruption
so its image helper can display returned images. Code-mode tool search discovers the tools registered for that run. These settings are checked
against the effective runtime configuration before a thread can start.
Existing run ownership, tool registration and cancellation rules still apply.
An interrupted turn retires the native process and its code host. Resume the
conversation through a fresh connection, as the executor already does between
product runs; the runtime qualification exercises this same recovery path.

Run the real vision qualification separately from ordinary CI:

```sh
homelab-backend codex qualify-visual /absolute/path/to/pilot.json
```

It uses Mira's isolated ChatGPT login and the model catalog, so it consumes plan
usage. Two fresh six-digit PNG challenges are generated in memory. Their answers
are absent from the prompts and text tool output. The model must call the normal
tool router, display the returned data URL with the code-mode image helper, and
read each exact answer from the image. Commentary may precede the answer, but
the final line must contain the one correct six-digit code, with no conflicting
codes elsewhere. The command prints the selected model and capability results. The visual probe uses an ephemeral thread. The text probe deletes its synthetic thread after the recovery check. CI does not exercise these signed-in paths.

This qualifies the visual return channel only. Browser/desktop drivers, paired
hosts, session authority, takeover and live computer acceptance remain separate
requirements. No computer control, shell access, plugins or native browser tools are enabled
by this support.

Protocol reference: [Codex App Server](https://learn.chatgpt.com/docs/app-server).

## Packaged executor verification

Main bundles `codex` and its sibling `codex-code-mode-host` from the same root-pinned
native package. Build it with:

```sh
docker build -f deploy/Dockerfile --target native-backend -t homelab-main:local .
```

A successful build
alone does not establish provider login or tool readiness. After an authorized
release deployment, use the normal Chat interface to complete a response with a
read-only product tool, continue the same conversation, and confirm the recorded
outcome and service readiness. Use the established deployment procedure for
backup, migration and recovery; do not mount a live profile into a second executor.

For a separately authorized protocol check with a dedicated profile, the supported
manual commands are `homelab-backend codex qualify CONFIG` and `homelab-backend codex qualify-visual CONFIG`,
described above. They consume provider allowance and are never run by CI. They
check the adapter protocol, not the full packaged service or Windows access.

### Chat run duration

Ordinary direct Chat has no elapsed-time deadline: it runs until provider completion,
operator Stop, or an actual execution/connection failure. A zero `mira_runs.budget_seconds`
records this policy; the executor and browser/computer authority checks share it.
Codex receives `timeoutMs: null` for these runs. Transport requests,
individual commands, leases and local access grants retain their own deadlines.
Explicit automation/task budgets and timed live-assistance choices still apply.

### Long conversations and screenshot expiry

Visual history has a separate transport budget from the model's token window, kept
the same way for every provider. After twelve image results or eight MiB of encoded
images, the tool result asks for a completed model turn and the next screen observation
is refused until then. The executor continues the same product run once the provider
has dropped the earlier images: Codex compacts its thread, and Claude starts a new
process. No existing action is replayed. Maintenance never starts while a tool or
provider turn is active. Both providers can request [a bounded watch](mira-computer.md#computer-access-protocol)
after an observation. A watch compares content on the PC. The operator's next
message, a change or the deadline can resume the model. Keeping the PC shared
between replies does not schedule another turn.

Chat distinguishes connection setup, context preparation and native compaction. `Compacting context…` is reported only after maintenance selects a compaction path or Codex emits a `contextCompaction` item; completion returns the status to ordinary work. Both pre-turn maintenance and automatic compaction during a model turn feed the same persisted activity used by web and Windows.

Codex owns summarization through `thread/compact/start`. Mira copies the latest
native checkpoint and subsequent text into an independent provider thread using
`thread/inject_items`, removes expired image copies, and verifies native compaction
before switching the owned conversation reference under its existing run lease.
Opaque compaction items remain unchanged during transfer. The pinned runtime's
read-only rollout format is validated; unsupported, changed or incomplete history
fails without replacing the original. Preserve the checkpoint and later text
without resending a rejected image body.
Facts visible only in an old, unrecorded screenshot cannot be recovered after expiry.

Before the next run starts its first model turn, remaining image copies from the
previous reply are retired. A completed reply is recorded immediately instead of
waiting for another provider compaction under a misleading working status. The
predecessor is permanently deleted through the native API after the replacement is committed.
Failed replacements and unacknowledged deletions remain in the durable retirement
queue; cleanup retries only while that conversation is idle. Failed or interrupted
runs preserve the source for the next safe maintenance attempt. User-uploaded files,
product messages, memories and tool receipts are not deleted by this mechanism.
Backups retain their existing retention policy; this does not rewrite old backups.

Check that a transfer without images retains recognized data, the task
reference and completed actions. Retired threads are tracked in
`provider_retired_threads` until cleanup.

## Voice

Set `HOMELAB_MIRA_OPENAI_API_KEY` in the scoped Doppler dashboard configuration.
The dashboard exchanges WebRTC offers with OpenAI. The browser connects to the media
session without receiving the API key. Microphone and camera access require HTTPS or
localhost and permission on the calling device. **Settings → Sounds → Mira’s voice**
selects the speaking voice for calls and spoken replies on all devices. Preview opens
a playback-only Realtime connection. Voice and embeddings use the configured API
project. Background chat work uses the conversation's connected provider account.

### Call Mira

The authenticated dashboard tab owns one Live call in an active top-level chat.
**Settings → Sounds → Mira’s voice** selects the call model and voice for new calls
across devices. The call model defaults to `gpt-live-1.2`. The picker lists versioned
GPT-Live models available to the configured OpenAI API project. Homelab verifies the
model when you save it and when the call starts. If access changes, choose another
available model. Calls never switch models automatically. Dictation, voice previews
and read-aloud use Realtime.

Press **Call Mira with chat and tool access** in that chat to authorize this
call. The dashboard requires a direct gesture and a fresh sign-in. The call cannot
identify speakers. Anyone within earshot can ask for information the chat can access,
including private records. Use a private space and mute the microphone when needed.
When **Use conversation history**
is on, Live receives up to eight completed messages from that chat at connection
time, up to 1,200 characters per entry. Files,
tool traces, private memory and other chats are outside this initial context.
The dashboard withholds excerpts and spoken results that match its credential filters.
Camera and screen sharing are opt-in and use one H.264 video sender. Changing the
source replaces the previous stream. Minimizing the panel or navigating within the
dashboard keeps the call and any sharing active. The floating control shows sharing
and can stop it. Hanging up or leaving the dashboard releases all capture tracks.
The dashboard keeps checking the signed-in session in hidden tabs without extending
its lifetime. A sign-in change, a frozen page or 30 seconds without a verified
session ends the call and discards unsent speech.

Live answers directly or delegates to the selected chat model when it needs tools
or missing context. The model checks relevant earlier messages and preferences
as questions arise during work, without waiting for an explicit request to search.
Searching other conversations requires
history to be enabled on both sides. Memory and Knowledge follow the chat's context
settings. A client delegation uses
recent caller words from the input transcript. When Live delegates parts of an
uninterrupted sentence, Chat waits for the rest of that turn. Only a delegation
can extend the submitted text. Live allows extra time for short pauses. If speech recognition joins terms in a status question, Mira can report
separate totals from the same authorized observation or ask for clarification.
It follows the chat's model, partner,
fallback, specialist and permission settings. External actions such as sending mail
require a one-use decision even in channels, task chats and delegated work.
Mira asks one question at a time. Both tap and voice use the chat's pending
request, argument hash, permissions and existing verification requirements.
Only a single recent request from the current call's work is eligible for speech.
The browser waits for the spoken question and a separate caller turn. It sends the
caller's own words as answers. If Live asks about an explicit choice of format
just before the first matching card arrives, a recent answer can fill that one
question. The two named formats must match in the request, prompt and card.
Approvals always require a fresh answer. To decide a change, Mira's question must match the
pending action. A clear yes or no in Norwegian or English within 30 seconds answers
that question. If the wording is ambiguous, use the card. For commands and other
private arguments, the standard **Review** dialog opens automatically. The relevant
details must be fully visible in the active tab for a spoken decision. Closing the
dialog, a change of request or muting invalidates that question. Starting to answer by hand takes precedence.

The microphone does not identify speakers. A nearby voice can answer or approve
an action. A confirmed decision applies only to that request. Speech grants no
lasting permission and never counts as a verified Knowledge decision.
The call follows the original request and its question continuations. Live gets
the current phase, active plan step and recent operation names and states.
These status changes stay silent. For longer tasks, Mira writes a short update
at the start and at meaningful milestones. Live reads completed public updates
and the final answer aloud, each linked to its chat message.
A pending decision takes precedence over narration. Mira can continue independent
work and must wait for an answer before proceeding with the affected step.
If a question is missed or the answer is unclear, use the same card in Chat.
No tool arguments, raw results or private reasoning are forwarded as progress.
Hanging up leaves accepted work in Chat. Use **Stop** there to cancel it.

Live, **Read aloud** and automatic spoken replies prepare the speaker while
a reply is being generated. After silence a quiet local signal gives the audio
device time to wake up. The browser buffers up to 720 milliseconds of incoming
speech while the output starts and plays ordinary warm replies immediately.
The signal stays out of the microphone, transcript and level meter. Stop drops
the buffer. Browsers without audio worklets use direct WebRTC playback.

A phone icon after the time marks spoken messages. When Live presents a
chat update or final answer, the bubble shows the formatted reply. Select
the phone icon to switch between the written and spoken versions. Each
link uses the original reply ID. Questions, independent speech and captions
without a link keep their own bubbles. Search can open the original caption.
You can copy either version and use **Read aloud** after the call.
**Chat settings → Save calls as chat messages** is on by default and applies
to new calls in that chat across devices. Saved speech is searchable history
subject to the chat’s context settings.
Saving a transcript never queues work or generates unread replies. Each utterance has a
stable identifier shared by the saved message and any delegated request. Sending a
spoken request seals the caller's words independently of Mira's reply. During a pause
in an unfinished reply the browser holds the text for up to 24 seconds before its
next save. It batches completed messages and flushes remaining text on hang-up. After a
connection failure, retry unsaved text before dismissing the call. Abruptly closing
the tab can lose the last unsent words. Turning saving off still keeps submitted work
and its answers in the thread. Homelab stores no call audio or video.

### Dictation and spoken replies

The chat’s Realtime model controls dictation and playback in this browser.
Server voice activity detection and `gpt-transcribe` produce messages through
the ordinary send and steering path. A failed send leaves text available to
retry or discard. Spoken replies and **Read aloud** use explicit text in a
playback-only response. They do not run tools or answer the microphone themselves.
Stopping playback leaves the chat task running. Leaving the chat releases this
connection. During a Live call, the call owns the microphone and playback controls.

## Native images

Direct manual Chat enables Codex's native `image_generation` when the attachment
store is configured. It remains disabled for connection probes, tasks, automations
and delegated assignments. Codex's own subagents and `sleep_tool` stay disabled
everywhere: delegated work goes through `mira_agents_delegate`, and Mira waits for
it, or pauses, with `mira_wait`, the same for every provider. The current pinned Codex
runtime supports these features; image generation uses the existing ChatGPT login
and allowance. `HOMELAB_MIRA_OPENAI_API_KEY` serves voice and the Memory and Knowledge
embedding worker. The executor uses it for embeddings only; it is never forwarded
to the Codex child or used as an image fallback.

Matching completed image items are imported through the normal owner-scoped
attachment store before a turn is marked complete. Images are limited to eight
per turn and 25 MiB each, validated as PNG, JPEG or WebP, and subject to the normal
file quotas, message limits, cancellation and lease checks. Provider file references
are confined to the private `generated_images` directory; arbitrary host paths are
rejected. Failed or interrupted image calls are never automatically replayed.
Native base64 image results count toward the existing visual-history budget.
History records allow the bounded image frame plus its envelope; recovery expires
the copied pixels into an explicit text marker before importing context, preserving
the original provider file and any saved attachment.

Outside the dedicated Main workspace native shell and exec are disabled. Other restricted capabilities include browser,
computer, remote control, connectors/plugins, hooks, workspace installation,
memory and delegation. Mira already owns the relevant permission and execution
paths. Native `view_image` would expose local service files outside the attachment
interface. Mira enables and checks `code_mode_tool_search` with code mode
and interruption support. The tool router still enforces the permissions of the run.
