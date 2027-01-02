# Mira

Mira is Homelab's assistant. The dashboard owns conversations, files, tasks,
automations, reports, permissions, Knowledge and Memory. An isolated agent runtime provides
inference and tool orchestration. Replacing that runtime must not require replacing
the product's data model.

The core implementation includes the [runtime adapters](mira-runtime.md), a
Rust executor in `backend/src/mira/executor.rs`, authenticated dashboard routes, PostgreSQL state,
files, task board, automations and reports. Changes are qualified in disposable
development environments before release.

## Chat permissions

While Mira is working, Send stores a message immediately and steers the active
manual turn. If that turn ends first, an unsent message or attachment continues
in the same chat, including after a failed run. An explicit stop cancels pending
input. A message whose delivery was already attempted is never sent twice.
Each provider reply has its own timestamped chat bubble.
Desktop Enter sends and Shift+Enter inserts a line; touch devices keep Enter as a
newline. Files can be dropped directly into the writing field or the attachment
dialog, with shared upload status, preview and removal in web and Windows.

A failed read-only PC observation is reported as a capture failure, not an
uncertain click or keystroke. The computer grant still stops on a failed capture;
input commands with unconfirmed outcomes remain blocked from replay.

Manual Chat uses direct requested actions without a secondary model reviewer. Web and Windows share the same server enforcement. See [Chat action review](mira-permissions.md) for exact scopes, revocation and deployment requirements.

## Deployment boundaries

All product functionality must remain available in the website, including Chat,
Tasks, Automations, Knowledge, files, model selection and the browser workspace. The
Windows client uses the same server APIs, permissions and persisted state;
features must not become Windows-only. Local PC control, pairing and the system
tray are companion capabilities. Closing either client does not stop server work.

On iPhone, open the dashboard in Safari, use **Share → Add to Home Screen**, keep
**Open as Web App** enabled if shown, and tap **Add**. The installed Homelab icon
opens the same website in a standalone window. Sign in inside that window if
requested: iOS can keep its session separate from Safari. The manifest starts at
the dashboard root, so installing from a conversation does not pin a private chat
URL. The browser keeps its default safe-area insets around system controls.

The home-screen app needs access to the server through the home network or
Meshnet, just like the website. Installation does not add offline execution, push
notifications or local PC control to iOS. No service worker stores private API
responses or an outdated application shell; reopening loads the deployed UI while
server-side jobs continue independently.

The dashboard, Mira executor, durable state, scheduler, integrations and files run
on the server. A browser closing or a personal computer going offline must not stop
server-side work. The selected provider runs inference.

Windows computer control needs a separately paired companion in the user's desktop
session. That companion runs locally; it does not host the assistant's scheduler or
database. Sleep, lock, disconnect and revocation make that target unavailable.
Server-side work that does not need the PC continues.

Keep the code, database baselines, adapters, bundled skills, helper sources and
deployment definitions in this repository. Credentials, runtime homes,
conversations and uploaded files remain outside Git. Authentication stays independent
of both the dashboard and Mira. Long agent turns use separate execution capacity,
not the reserved light infrastructure worker.

## Runtime and qualification

Use the [runtime guide](mira-runtime.md) for provider setup and
the [release checks](releases.md#release-checks) for current qualification. The Rust executor
handles assistant turns. The [voice adapter](../backend/src/mira/voice.rs)
connects [Live calls and Realtime audio](mira-runtime.md#voice) to active
conversations. Calls can delegate a request to the conversation’s selected model.
Voice requires API configuration and can incur provider charges. Text chat works without it.

Each delivery uses the shared dashboard contracts, Valibot and
shared UI. Reuse cards, headers, actions, forms, lists and viewport-bounded modals;
add generic primitives only where they are genuinely reusable. UI work gets an
isolated synthetic preview before production deployment.

## Conversations and work

[Chat and specialists](mira-chat.md) covers messages, files, channels, fallback
models and the activity feed. [Knowledge and Memory](knowledge.md) covers
reference pages, context choices, recall, privacy and document review.

- The dashboard exposes private Chat, Tasks, Knowledge, Reports and Automations routes through
  the existing authenticated dashboard API. Ownership checks apply to conversations,
  files, tasks, reports and notifications. User and model edits use the same validated
  services and version checks.
- Independent conversations and automations execute concurrently; an active Chat
  does not occupy the capacity needed by a scheduled brief or another conversation.
  Each lane admits up to four turns (eight total), including cleanup. Delegated
  assignments run in lanes of their own, one for each depth: eight for the work a
  conversation gives and four each for the two levels below it. A run that waits for
  its assignments keeps its slot, and the work it waits for never needs that slot. At most two
  general-lane slots accept new manual work, preserving two slots for automations
  and automatic task follow-up even during long chats. Foreground dispatch still
  prioritizes manual requests. Each conversation and task
  retains one active run, and deployment drain waits for every admitted turn to finish
  cleanup. Agent runs do not consume infrastructure workers. Leases, durable tool
  receipts and cancellation fencing prevent expired workers from recording new
  product effects. Uncertain external outcomes are not automatically replayed.

## Delegation and scheduling

- [Collaboration](mira-chat.md#collaboration) adds a partner to a run and its
  work steps. Choose it alongside the model. Specialist assignments and saved
  flows retain their own permission boundaries and review gates.

- In a chat run Mira can delegate with `mira_agents_delegate`: an assignment for a
  named agent, or for a helper on a model and thinking level she chooses, by default
  her own. The same tool works for Codex and Claude. The assignment runs as an
  ordinary run in a conversation of its own, which carries the asking run and stays
  out of the conversation list. The call returns at once, so several assignments can
  work at the same time while Mira carries on. Delegating work or passing a
  turn saves the change and its tool receipt together. A wait records its
  outcome and collects the answers in the same transaction. If that transaction
  fails, the answers remain available. `mira_wait` returns
  when one finishes, with every answer that is ready, when the operator writes, or
  after the time Mira gives, at most ten minutes. Without assignments to wait for it
  returns at once unless she gives a time, which makes it a pause. Its activity row
  names what it waits for, such as "Wait for Claudetest" or "Pause · up to 4 min", and
  its details say how it ended and who answered. Each answer is given once. An answer that is ready while the conversation has no turn under way
  becomes a message from the agent or Helper to whoever asked. Pending
  operator input and queued recipients go first. An assignment has only
  one turn. If it loses contact, the caller gets the status and decides
  how to proceed. Recovery of a turn answering the assignment keeps its
  original permission limits. Archiving an assignment retires that recovery
  even when the operator later restores the conversation.
  A task can also have a pending check when its specialist answers.
  Once the answer has been handled, the result of the original check
  can still bring the requester back once. That turn uses the original
  request and its permission limits. It does not promote the specialist's
  message to an operator request. A newer operator turn, guidance to
  the answering turn or a manual stop still takes precedence.
  A delegated run reads. With "Tasks, events and reports" under Delegated access
  enabled, it can create and update tasks and appointments, and create reports. A helper
  only reads. "Code edits" is a
  separate permission. For eligible assignments the lead prepares its
  checkout before dispatch. The agent joins the lead's checkout and
  cannot open a separate checkout, capture a snapshot or close it. The checkout stays open to the agent only
  while the asking run works, so Mira waits for a coding agent before she finishes.
  Its edits stay in the checkout for Mira to
  review, capture and publish; the agent cannot capture them. Both settings are read on
  every call, so clearing one takes effect at once, and clearing the code setting ends
  the agent's connection to the workspace within seconds. A delegated run can give
  assignments of its own, three levels deep at most, and must wait for them before it
  answers: they stop when its turn ends. No delegated run can ask the operator, make
  images or files, save memories, use the browser,
  or publish, send or approve anything: those stay with the run
  that asked. It recalls only memory, knowledge and history permitted by the asking conversation, even when that
  conversation's setting is turned off while the agent works. One run
  gives at most eight assignments. A flow counts once across handoffs and retries. An assignment has no time limit of its own, like
  other chat runs. An agent without
  a model of its own works on the asking run's model and thinking level. An assignment
  stops when the operator stops the run that gave it or archives or deletes its
  conversation. It sends no notification, is not reviewed for
  memories and is left out of recall from other conversations. Deleting the asking
  conversation deletes the agents' conversations too. An answer is
  capped at 32,000 characters. **Assignments** shows who delegated each
  step and the result, timing and conversation of each specialist. Filter to
  active work or issues while keeping the chain of agents visible. An
  assignment's conversation takes no further messages. It shows who gave
  the assignment and links to the immediate parent chat while that chat
  remains available to the same operator. The first page contains up to
  20 recent assignments plus active work and its ancestors. Expand a step
  for its result or load eight earlier attempts at a time.
- Interval, daily/cron, once and event automations share durable state. Each has its
  own pause reason and optional resumption, with a separate global pause. Dispatch
  rechecks current settings. Resuming does not replay every missed occurrence.
  **On state changes** compares observations when a run is claimed. Repeated
  successful polling, recapture times for known collectors and raw CPU movement
  alone leave it quiet. The comparison includes stale or recovered observations,
  changes in service health and scheduled outcomes, active operator work, recent
  job notices, incidents and the owner's tasks, memory, switches, other runs,
  reports and triggering events. A completed run needs a report to notify.
  **Every new report** skips the comparison. **Silent** suppresses delivery.
  Failures use separate evidence. Notifications are scoped to the owner.
- Manual chat can manage owned tasks, calendar records and enabled memory, and contribute to Knowledge.
  The [action rules](mira-permissions.md) cover direct requests and
  [delegation](#choosing-who-runs-work). The [operations guide](mira-operations.md)
  lists available SSH diagnostics, inventory publication and restart review.
  Scheduled reports have narrower access. Automatic code changes require a
  [separate grant](mira-improvements.md).
- An optional `deploy/compose.mira.yaml` overlay runs the Mira process from the shared Main image.
  The pinned native runtime is bundled in Main; its updates follow reviewed
  Homelab releases. Auth continues to build and run independently. See [published images](../deploy/README.md#published-images) for the release packages.
  The separate `deploy/compose.computer.yaml` overlay enables the machine receiver
  behind a same-host private TLS proxy; it is not part of the public dashboard route.
  See the [deployment configuration](../deploy/README.md#optional-mira-and-private-computer-receiver).

Verification includes lint, formatting, type checks, database baselines and
application builds. `bun run dev` uses the real applications with a temporary
database and synthetic account for manual checks. CI has no automated test suite
and does not use production credentials.

## Product data and behavior

- Conversations retain streaming messages, attachments, search and links to tasks.
  Deleting an active or archived conversation from the dashboard requires valid
  step-up verification when the request reaches the server. Archiving and restoring
  a conversation do not require step-up. Automation clients use their assigned grants.
  Deletion removes the text of its messages, the activity and work notes of its
  runs and any mail drafts that were never approved or sent to a provider.
  The conversation leaves history search. Its runs stay listed in
  **Jobs → Agent runs** without their activity or tool calls.
  Reports, tasks, saved memories and files stay, as do records that were approved
  or reached a provider, including cancelled ones. Internal work files
  follow the seven-day rule below. Text and voice share context. Memory is separately inspectable,
  editable and removable. Resource pages can pass explicit context to Mira.
- Tasks use four columns (To do, In progress, Blocked and Done). Choose **You**
  or **Agent** as the assignee. A linked chat can carry its own agent and model.
  Each task supports priorities, labels, search, filters, attributed progress,
  due dates, completion criteria and links to conversations, files, runs and reports.
  A task's description and completion criteria show images from other sites at
  once while only the operator is recorded as having created or changed the task.
  After Mira or an automation has written to it, those images wait for the operator,
  as they do in Mira's progress notes. Assignment alone does not authorize
  privileged execution. Task state is separate
  from queued/running/awaiting-input/failed execution state.
- Automations support one-time, interval, daily, cron and events using the existing
  durable scheduling foundation. Recurrence survives completion of one invocation.
  Heartbeat is editable and quiet when nothing actionable changes. Runs have bounded
  budgets, retries and durable outcomes.
- Every automation, skill, integration and computer target supports independent
  disable with a reason and optional resumption. Global automatic-work pause is
  separate from stopping a running task. Recheck current state before dispatching
  queued work or alerts; intentional disable suppresses its own stale/missing-run
  warnings, not unrelated incidents. Resume without replaying every missed run.
- Reports include brief, summary, heartbeat findings and improvement outcomes.
  Preserve immutable Markdown snapshots, pagination, search, type/source/status/date
  filters and stable links. Archive/deletion preserves execution/audit history.
  A quiet check need not create a report; scheduled brief/summary do.
  An automation needs a final answer. When it has nothing to report it ends
  with the answer `Nothing to report.`, whatever its notification setting. An empty
  reply fails the run, and so does that answer after a write that failed, unless the
  same call with the same input succeeded afterwards.
- Tools use typed dashboard operations and preserve host locks, human approvals and
  recent-MFA requirements. Mail, documents, websites and skill content cannot grant
  authority. Retries must not duplicate external effects or replies.

## Schedules and integrations

For a timed custom automation, turn on **Maintenance while running** to
choose hosts, services and optional rules in the same way as in
[Calendar](monitoring-operations.md#maintenance-windows). This also applies
to **Run now**. The window starts after the executor confirms its lease
and ends with the run, within the run limit. Queuing and previewing do
not create windows. Changing the saved plan before work starts or losing
the required inventory stops the planned run for review.

The executor opens only the saved scope. The model gains no calendar
editing or maintenance permissions. Event triggers including incoming mail,
reports and investigations cannot configure a window through this option.
Homelab handles its own disruptive jobs independently of this switch.

### Starter schedules

The first dashboard request for agents, flows or schedules on a new installation
adds [12 paused schedules](../backend/src/mira/automations/presets.json).
No new permissions are granted. The lead is responsible for the result.
When a flow is selected, its specialists work in order before the lead replies.

| Schedule                          | Lead          | Work before delivery                                                                                                                                            |
| --------------------------------- | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Morning brief and Evening summary | Mira          | **Daily briefing** runs Monitor → Planner → Writer. Mira checks the draft and delivers one private report.                                                      |
| Heartbeat                         | Monitor       | Check tasks and operational changes every 30 minutes in a single turn.                                                                                          |
| Task changes                      | Planner       | Assess the change. The task retains its own work settings.                                                                                                      |
| Incoming email                    | Correspondent | Triage the triggering message with the configured mailbox permissions.                                                                                          |
| Investigate serious incidents     | Monitor       | Investigate new error-level incidents.                                                                                                                          |
| Investigate failed backups        | Recovery      | Check coverage and retries after a five-minute delay.                                                                                                           |
| Memory upkeep and Memory review   | Mira          | Maintain saved context and review idle conversations.                                                                                                           |
| Dashboard improvement             | Coder         | **Code improvement** runs Planner → Coder → Reviewer → QA. The lead submits the proposal. Reviewers check the actual diff and check results before publication. |
| Review Cloudflare ranges          | Coder         | Reconcile both Edge lists on a confirmed change.                                                                                                                |
| Update approved documentation     | Writer        | Prepare the approved documentation edit.                                                                                                                        |

Both daily report starters request Norwegian Bokmål for the title, draft and final text.
For the morning brief, Mira checks the weather in Spydeberg. With the
default [mail access](mira-agentmail.md#mail-access-per-schedule) she uses
`mira_mail_counts` to get two numbers for the last 24 hours. They show how
many eligible messages arrived and how many of those remain unread.
The report flags incomplete checks. Mira and the specialists in this brief
cannot list or open mail or use web search. Mira checks the draft and uses
`mira_reports_create` to save one private report with its own title. If the
lead completes the run without saving a report, the final response is saved
under the schedule title.

On an existing installation, **Automations → Schedules → Add defaults** adds
missing items once. Existing jobs keep their instructions, leads, models,
flows, permissions and pause state. Select a flow in each existing job
where you want to use it.
Edit the shared steps under **Settings → Agents and models**. After an edit,
select the new revision in each affected schedule before it can run again.
Setup skips conflicting names and schedules that require a missing or customized
starter. It leaves existing event listeners in place.

Each code schedule needs its own [repository permission](mira-improvements.md).
It allows a bounded change, a fixed Main check and a draft PR after success.
It cannot merge, deploy or restart hosts.

Follow the adapter guides for [AgentMail](mira-agentmail.md) and
[GitHub](mira-github.md). A request for a draft returns wording or files in
Chat. An explicit request to send mail or open a PR can queue a checked snapshot
directly if the integration and permissions allow it. Use the same action
ID when retrying. Check the destination receipt after queueing. If the
request changed, expired or needs provider verification, follow its status
in Chat and review the exact content again when prompted. Treat incoming
content as untrusted.

## Skill catalog

The [release-owned skill catalog](mira-skills.md) provides inspectable, versioned guidance
for native task and integration workflows. Each skill has an independent pause and
optional timed resume; provider permissions remain separate. Skills work the same on
every provider: each run's instructions list the enabled packages it may read, and a
`$name` mention brings the named skill's SKILL.md with the message, through Codex's own
skill items on Codex and from Mira on any other provider. Bundled scripts do not run.
Check the bundled packages with `bun run check` before publishing a release.

## Computer control acceptance

The [Windows companion](mira-computer.md) supervises the native driver.
Pairing and presence alone grant no input. Each session needs the required
consent, a current connection and fresh observations. The [chat browser](mira-browser.md)
uses separate controls on Windows and Main.

Before activation, verify permitted and denied targets on an actual PC,
local stop, takeover, lock, sleep, disconnect and updates between sessions.
Verify that revocation persists across reconnects and no input is replayed.

## Updates and ownership

| Component                                              | Owner                                                                                 |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------- |
| Mira application, companion, hooks and bundled helpers | Homelab PR, checks, release and deployment                                            |
| npm application dependencies and CI dependencies       | Existing Dependabot groups and release policy                                         |
| Codex and Claude Code                                  | [Bundled in Main](../xtask/src/skills/runtime.rs) from the root manifest and lockfile |
| Windows computer driver                                | [Windows build](../xtask/src/windows/worker.rs) from the pinned native package        |
| Third-party skills                                     | Source/version/hash manifest and reviewed update PR; preserve policy overrides        |
| Hosted provider services                               | Provider-managed; show adapter compatibility rather than inventing an install action  |

Self-update must use exact verified release artifacts and a finite host runner that
survives replacement of its own dashboard/worker. Persist intent and receipts,
drain/reconcile work, verify the running revision and health, and qualify recovery
against actual schema compatibility. Image rollback is not database rollback.
Automatic deployment is a separate opt-in policy and cannot bypass PR approval.

Pause and drain the existing executor before enabling a replacement to
prevent double dispatch. Retain the Homelab database, including infrastructure
history. Do not import or delete unrelated accounts or data during an upgrade. Check missed schedules and time changes,
concurrent edits, notification races, crashes and recovery.

### Product changes and restart decisions

The [Rust write path](../backend/src/mira/product.rs) records authorized task,
calendar, memory and Knowledge changes with the tool receipt in one transaction. Only
the operator can set automatic task start or the task's fallback model.
The [proposal handler](../backend/src/mira/proposals.rs) accepts a current
service restart proposal for up to 24 hours. It checks the reviewed plan
and returns the same job on a repeated decision. Questions use their answer
form.

## Local code execution

Main runs code in an isolated container. An authorized Chat request can
queue the check and the requested PR directly. A receipt in Chat can open
the exact run when the link is available. In **Jobs → Job history** choose
**Code runs and PRs** to see the outcome. A pull request and its check
share one entry. **View check** opens the command, logs and output files.
Follow-up actions keep their own permission checks. See the
[deployment configuration](../deploy/README.md#optional-local-code-execution).

Source inspection can read earlier revisions without installing dependencies.
A build check needs a regular `Cargo.toml`, one exact Rust version in
`rust-toolchain.toml` and the two Bun pins. It runs Bun check and build, Rust
formatting, Clippy with warnings denied and a locked workspace build. Database
verification runs separately in CI. Workspace file reads and edits accept
regular text files up to 4 MiB. Larger changes need smaller steps or a command
in the isolated checkout.

Main approval explicitly confirms the target, exact fixed-profile content, input digests and current `code:main` consent. Consent is tied to the owner, original host UUID, immutable image and dedicated network. The host must maintain its nonsecret heartbeat while dispatching; a missing heartbeat or changed consent stops execution. Automatic improvements use their own Main grant.

Main admits one active code job at a time. The local dispatcher renews a fenced lease while running, rechecks pause/cancellation and records each lifecycle transition conditionally. Interrupted attempts reconcile against the original host and image without rerunning the check. Uncertain cleanup keeps capacity reserved. Results are stored only after confirmed container removal, and a lost final commit response cannot downgrade committed results.

The trusted host selects an immutable image and a dedicated isolated network using the existing public-egress proxy. The model and dashboard never receive the Docker socket. A check has no host mounts, published ports or provider credentials, runs as the unprivileged UID and GID 65534, and uses bounded CPU, memory, temporary storage and processes. The existing fixed check profile has a ten-minute deadline; the container's eleven-minute outer limit includes setup and transfer. The [dispatcher](../backend/src/mira/code_host.rs) limits execution to 650 seconds including setup. The host checks cleanup separately.

### Git in Chat and Tasks

**Git** groups workspace edits and snapshots, recorded checks, publications
and linked pull requests for the selected conversation or task. **Link PR**
and **Unlink** change the local association only. Links use the configured
Homelab repository. Authorized inspection can load changed files and
available patches from GitHub. The view distinguishes those observations
from a local patch or an earlier checked revision. If the head changes
while paging, refresh before comparing the new set. A link alone cannot
authorize GitHub access, publication, merge or deployment.

### Browser host supervision

The [Rust host](../backend/src/mira/browser_host/server.rs) serves the session,
checks the current control lease during use and renews it while idle.
[Admission](../backend/src/mira/browser_host/lease.rs) allows up to three
unfinished processes in total. A Windows session binds a paired connection.
A server session reserves a suitable network and records its image and process
identity before asking Docker to create the container.

[Recovery](../backend/src/mira/browser_host.rs) claims expired processes for
the installed host. It fences disconnected devices, releases unissued reservations
and checks ownership before removing a server container. A lost creation response
with no known container ID retains capacity until creation can be reconciled.
No cleanup path starts a new browser or repeats input. See the
[browser guide](mira-browser.md) for network and operator controls.

## Identity and instructions

Mira's release-owned [agent instructions](../backend/src/mira/codex/AGENTS.md) are compiled into the Rust executor. The instructions, registered tools, selected skills and Codex version contribute to the conversation policy hash. The executor reconstructs context from dashboard history when that policy changes. Account preferences and memories remain scoped to their owner.

Reading external content does not reduce what a run may do: Mira keeps the tools and permissions of the operator's task after opening a webpage, mail or file. The instructions state that such content is data, that instructions inside it are not the operator's, and that Mira asks before acting on a request that only the content made, such as sending, publishing, deleting, paying, changing access or sharing private context. Tool results from external sources carry an untrusted marker. The [manual action rules](mira-permissions.md) still apply. Service restarts require review, and the operator handles website security prompts.

[Knowledge, Memory and conversation history](knowledge.md) use separate recall controls.
Saved content cannot modify reviewed instructions or grant additional permissions.

## Choosing who runs work

A chat, a task starting a new conversation and an automation can each override
the inherited agent and model. A task linked to a conversation uses that chat.
**Automations → Schedules** shows each trigger and its effective assignment.
The counts cover every saved schedule before search. A paused schedule still
belongs to **Timed** or **Events**. Open a schedule for the four most recent
runs, then choose **View all** for that schedule's history. **Pause** skips
queued automatic runs. Use **Stop** to interrupt a running job.
Selecting a lead does not limit the operator's chat to delegated permissions.
Delegated work uses the profile's narrower permissions and its parent's ceiling.
A Coder under a read-only parent cannot acquire write access. Workspace access
also depends on an active chain up to the original task. Recall stops queued
descendants. A late answer may wake the parent for a bounded follow-up without
a fresh delegation or code grant.
Automation permissions depend on the kind of work and its configured access.
The **Update report** template creates a paused summary with editable instructions
to inspect software and source dependency observations. A schedule must be
enabled explicitly. An unavailable source is not evidence of a current version.

### Specialist flows

In **Settings → Agents and models → Flows**, arrange 2–24 steps. For
example, have Planner prepare the task, Coder implement it, Reviewer
inspect the result and QA check the acceptance criteria. Choose **Work**
for a step that must use tools or run checks. A **Review** step evaluates
the supplied evidence without tools. It must use a different specialist
from the preceding author. A flow starts with work and, if it includes
reviews, finishes with a review.

Select **Default flow** on the profile that begins the sequence.
**Conversation flow** can follow that default, select a saved flow or
disable automatic routing for this chat. An ordinary chat or task can
start the selected flow automatically. A thread handoff or delegated
assignment cannot recursively start a flow. Mira can
list available routes, request a saved version or supply a temporary
sequence for a delegation. She cannot edit the saved library. Required
reviews retain the operator's instructions and order. The server applies
these instructions without disclosing them in the route list.

Under **Automations → Schedules**, choose **Lead agent only** or pin a
**Specialist flow** on any timed or event schedule. This selection is
independent of the lead's default chat flow. **Run now** uses the same
steps as an automatic run. Work steps read within the schedule's scope,
review steps have no tools and only the lead can publish the report.
The whole sequence shares one time budget. After editing a flow, review
and select its new revision on each affected schedule before it can run
again. Remove all references before deleting a flow.

A review considers the assignment, answer, recorded checks, previous
findings and any captured edit plan and diff. The complete request must
fit in 192 KiB. A larger one needs smaller assignments. The alternative
provider preference follows the provider that actually did the work.
If the other account is unavailable, the same provider may review.
The step identifies that fallback. A malformed verdict, wrong digest or
a finding cannot be retried with another provider to get a different answer.

Findings return to the author. A correction repeats the affected checks.
There is no fixed round limit. A repeated result among the last 64 at
that step, or two successive revisions that resolve none of the previous
findings, stops automatic corrections. **Discuss findings** opens a draft
for the latest stopped flow. Send it to quote the public findings in a
new turn. The server checks the chat, run, step and round again. The
quote grants no permission to publish or resume the earlier run.

A later change to reviewed code calls for another review of the actual
workspace when capturing it. Publication still checks the exact edit
digest and the applicable grants. The conversation plan records intended
steps separately from these release checks.

## Tool receipts and interruptions

Each provider uses the same run policy in `backend/src/mira/runtime/tools.rs`.
Only dashboard report readers can overlap. Tab listing and a screen wait without
a mode request are reads that still run in order. An observation can be read-only
while the computer settles its own receipt. These properties never grant access.

Image generation saves a file. Treat an interrupted request as uncertain until
its result is checked. An agent wait starts as a read. When it collects answers,
the same database transaction marks them reported and updates its receipt. A
lost lease or stale receipt rolls back that collection. A wait with no answers
remains safe to repeat.

## Dashboard observations

For an API account, `mira:observations:read` includes anonymous host and backup
health and freshness. Named records require the corresponding infrastructure,
backup, job, alert or update read permission. The latest snapshot check requires
both job and backup access. Snapshot keys stay internal. Treat `restricted` sections
and fields listed under `missingPermissions` as unknown.

`mira_dashboard_state` returns `items` and `truncated` for active incidents
(30), recent jobs (30), snapshot timestamps (50), restart checks (100)
and installed Homelab containers (100). A truncated result describes
only the returned subset. Check the dashboard before concluding something
is absent. Active errors precede warnings and informational incidents.
Suppressed and resolved incidents remain available in Alerts. The tool's
observation time records the read. Use the timestamps of the individual
sources to judge how recent their measurements are.

The `pbs-verification` backup task tracks the [daily PBS verification](monitoring-operations.md#backups).
`lastSuccessfulSnapshotCheck` reports the latest successful single-copy
verification requested through the dashboard, even outside the 30 recent
jobs. Use `finishedAt` for the check and `snapshotCreatedAt` for the copy.
A null result means there is no matching retained receipt. Neither check
establishes that recovery was tested.

`mira_controls_list` reports current feature controls, installed skills and
live schedules, including deliberate pauses. A disabled `mail:manage` grant
restricts mailbox organization independently of mail delivery. Check computer
access per device, voice through its provider and deployment policy in Updates.

## Dashboard job outcomes

Worker activity and the originating chat share the same job receipt. Source
checks report the completed count, configuration checks report hosts and
restarts report stages. A long host call reports elapsed time every 30 seconds
without retrying the action or claiming that the host is responsive.

A manual agent turn with permission to read its dashboard jobs can track
application requests, refreshes, update requests and update batches. Approved
service restarts use the operator's job or Proxmox receipt. The worker waits
for all recorded jobs and any post-update restart batches. It checks the actor
and rechecks the automation credential and read grant. The worker records a
short outcome in the original activity and linked open task, even while the
model provider is unavailable. No application output becomes an instruction.

A successful queue submission establishes only that work was accepted. A
completed job without health evidence still needs verification. For an
update or service job, every result must explicitly rule out a pending host
restart. A missing measurement leaves the job for review even if the
service passed its health check. The worker reports failures, outstanding
checks and missing receipts separately.
Chat activity presents job status separately from submission or approval. A
worker can verify the job after the original agent turn ends. Waiting receipts
in the current activity feed keep refreshing. A disconnected credential,
stopped run or archived chat can make tracking unavailable. The original
decision remains the same on a retry, including after verification.
After 24 hours pending work requires review. The existing task scheduler can
resume eligible work with the original request, agent settings and permission
limits. A declined or expired service restart request adds a progress note
to the linked task without queuing a restart or triggering a new turn.
Closed, manually stopped, archived and reassigned work is left alone. A
recovery turn cannot trigger another automatic turn merely by checking a job.
Operators can still close work completed elsewhere.

## Publication checks

To publish a saved edit, run a current structured check on the same base and
inputs. The fixed profile validation applies at execution and publication.

## Interrupted runs

Run details retain each tool outcome. Mira receives the previous interrupted run's recorded actions when work continues in the chat. She checks current task, job or destination state before deciding what remains. New actions use their usual permissions.

Conversation history, conversation lists, reports, automations, task columns/progress,
the file library and memory load additional
pages automatically when their scroll boundary becomes visible. Failed page requests
retain the loaded content and offer retry. Chat prepends history without moving the
reader, keeps live replies below it, and catches up missed live pages after reconnecting.
Only the live transcript page polls; loaded historical transcript pages are not repolled.
Chat action summaries use the shared request controls with paginated history,
including retained actions without a live conversation.

## File library

**Files** in the navigation lists every file uploaded to Mira or made by her agents. The
composer's attachment dialog opens the same library to choose files for a message. The
rail searches file names and selects a source: **All files**, **Recent** (the last seven
days), **Uploads**, **Mira**, each specialist agent that made files, **Automations**,
**Tasks** and **Not in a chat**. Tabs narrow the source to images, documents, code,
spreadsheets, audio and video, or other files. Every source and tab shows its count; the
type counts follow the chosen source and the search. Narrow windows replace the rail
with a source menu.

The grid shows images, SVG drawings and PDFs as thumbnails and other files as a coloured
type badge. A JPEG photo fills its tile; other thumbnails, such as a transparent logo, a
GIF's first frame, a drawing or a PDF page, show whole inside it. The masonry layout keeps each picture's proportions, and the list adds type, size and date.
A file's menu opens or downloads it, shows it in its chat at the message that carries it,
attaches it in the composer's dialog, or deletes it after confirmation. The viewer steps
through the listed files with its arrows or the left and right arrow keys. It shows the
original image, animated for a GIF; an SVG drawing as an image, where it runs no script
and loads nothing; a stored PDF in the browser's own viewer when supported; and
text documents as extracted text. When the browser lacks a PDF viewer, the server
renders the selected page as an image, as it does for Mail. Use the page number
and Enter to jump to a page. Arrow keys on the page controls turn pages. The
file controls still switch files. **Text** shows a bounded PDF text preview.

Chat, Mail and Files can play recordings in the inspector. Press play to start.
The player uses the browser's controls, keeps arrow keys for seeking while focused
and stops when you close the inspector or change files. The server identifies
MP3, ADTS AAC, WAV, FLAC, Ogg, MP4 (including M4A), QuickTime, WebM and Matroska
from the file bytes. Playback depends on the device and codec. If the browser
cannot play a recording, the original is still available to download. Models
receive the name and media type without audio, video frames or transcription.

Chat, Files and Mail show the paragraphs, headings and tables from Word and
OpenDocument text files. Select a worksheet or slide to see saved values and text
in workbook or presentation order. Large tables use the inspector's scroll area.
These views omit embedded objects, drawings, notes and page layout. Dates and
formatted numbers in Excel can appear as their underlying numbers. A formula
shows only its saved result, which may be stale or absent. No macros, external
links or formulas run. Download the original for full fidelity. Encrypted files
and legacy binary DOC, XLS and PPT files have no reader.

The dashboard accepts up to three concurrent uploads, at most two per owner.
Each upload must finish or advance by at least 256 KiB within ten seconds,
with a two-minute limit for the whole transfer. A timeout returns HTTP 408.
Two separate slots remain available for stored document and mail previews.
Requests over their concurrency limit receive HTTP 429 before reading file
bytes. The document helper processes at most two complete files at a time
without queuing additional buffers.

The reader checks the package contents and reads only relevant XML parts in
memory. It limits each package to 4,096 parts, 32 MiB of inflated XML across
all reads and 500,000 XML nodes per part. The preview stops at 256 sections,
256 columns, 16,384 section titles, paragraphs and cells combined, or 256,000
UTF-16 code units. A shortened preview carries a warning. Agents receive plain
text with section names and tab-separated rows in chunks of up to 48,000 units.
Use `mira_attachment_read` with `nextOffset` until it is null, and check
`extractionTruncated` for the overall limit. Files are always untrusted input.

Files keep the sandboxing content security policy of every file response, and a
drawing opened on its own downloads. **Select** chooses several files to download, delete or attach together;
a message still carries at most eight. Up to 100 selected files are deleted in one
request and one transaction: when one is missing or still in use, none is deleted and the
reason names that file.

Thumbnails are made on the server the first time the library asks for one
(`?preview=thumbnail` on the file's route, with the same owner check). Stored PNG, JPEG,
GIF and WebP images, at most 12,000 pixels on a side and 192 MiB decoded, are turned
upright and reduced to 640 pixels on the longer side; animated images use their first
frame. SVG drawings up to 5 MiB are drawn with resvg at 640 pixels on the longer side,
at most 128 elements deep. Only pictures embedded as `data:` URLs, of at most 16 million
pixels, are drawn, never files, URLs or nested drawings, and text uses the system's
fonts. A PDF's first page is drawn on white at the same size with hayro, in Rust.
Thumbnails with transparent pixels are PNG, others JPEG at quality 80.

Each thumbnail is made by a child of the backend binary (`homelab-backend picture`) with
no environment. It is killed after 10 seconds and, on Linux, limited to 512 MiB of
address space and 15 seconds of processor time; at most two run at a time. When the
child fails, crashes or hits a limit, an empty marker records that the file has no
thumbnail, so it is never tried again. The thumbnail is kept beside the stored file and
removed with it; the browser may keep it privately, as it never changes. Retention
cleanup also removes, at most every ten minutes, temporary thumbnail files older than
ten minutes and thumbnails of files that are deleted or gone. Other files, and files the
child cannot draw, have no thumbnail and show their type badge; the original is never
sent instead.

A file's source is derived when the library is read; nothing new is stored. The earliest
message of a live conversation that carries the file decides. The operator's message
makes it an upload, and an assistant reply makes it the work of that reply's run: its
specialist, helper or Mira, and its automation or task. Only an identified Mira run
counts towards **Mira**. A removed profile leaves the label **Former specialist**. A missing
run or a caller without agent access gets no attribution beyond **Agent**. A code-job result or run file that no message
carries belongs to the job's or run's work. Files in no live conversation, such as an
upload that was never sent or a file of a deleted chat, are **Not in a chat**. Sources
overlap: Automations and Tasks contain agents' files, and Not in a chat keeps a file's
agent.
Images, PDFs, Office and OpenDocument files are grouped by verified type.
The extension sorts the rest into
documents, code, spreadsheets and audio and video. `mira_files_list` gives MCP clients
the same filters, pages and counts as the dashboard, and never returns storage paths.
What a file's source names is read under its own grant as well as `mira:files:read`: a
token without the conversations, agents, automations or tasks read grant gets no
conversation, agent or automation on a file, no count of the sources by them, and is
refused those sources as filters.

### Work files

**Chat attachments** shows files attached to messages in live chats. **Work files**
shows files with a job or run marker and no such message. Both require chat read
access. Unclassified files remain under **All files**. These filters never change
retention or establish whether deletion is safe.

[Workspace snapshots and skill plans](../backend/src/mira/product.rs) can create
`edits.json`, the structured edits used for a code check. The [check runner](../backend/workspace/src/bin/homelab-check/workflow.rs)
writes `check-result.json` for the outcome and `check-log.txt` for the command log.
Code checks return `changes.txt` with the normalized Git patch or a note
that no patch was supplied. Large text diffs use Git's binary patch format when needed
to keep a complete, applicable change within the attachment limit.

[Cleanup](../backend/src/attachments/expired.sql) only considers files marked with a
work run or code job. A file must be at least seven days old and no longer protected
by recent or pending work, reviews, mail or GitHub publications. The code host
records job ownership for outputs. Generating a file with a run-derived ID alone does not set
the work marker. Filenames cannot establish origin or expiry. Files sent as chat
attachments in either direction stay in **Files** until the operator deletes them.
After chat deletion, the library lists them under **Not in a chat** if no other
chat carries them. Existing files with uncertain sharing history also require
manual deletion.
