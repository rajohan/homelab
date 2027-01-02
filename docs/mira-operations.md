# Homelab administration in Chat

Manual chat and manually started tasks can inspect provisioned hosts, publish fresh inventory and submit the dashboard operations listed below. Main code jobs run in their own workspaces.

## Authority and execution

For application database sizes, use `ops_infrastructure_capacity` with
`group: "databases"`. Report the capture time and count only the databases with
a current reading. This inventory omits PostgreSQL maintenance databases.
For the SSH login identity, use the identity inspection or `id -u`. Running
that command with sudo checks the elevated identity instead.

`mira_homelab_targets` lists the configured SSH targets for the account. `mira_homelab_inspect` supports identity, health, services, disk, containers and managed GitHub identity. On Main, `inspect: "github_pr_status"` and a positive PR number return the reviewed head, check runs and review decision.

In manual chat, describe the problem, for example “What is using the space under /srv on Main?” Mira can select the host and run `mira_homelab_diagnose` for filesystem capacity, directory usage, service state, recent service logs or a package version. The query accepts the path, unit or package found during the investigation. Activity records the command, output and exit status.

In direct chat, `mira_homelab_ssh` runs a noninteractive command on a configured
target. [Approve for me](mira-permissions.md#approve-for-me) reviews the
requested work against your instructions. A validated read pipeline of up to
16 stages can run directly, for example `docker ps | grep -Fi nginx` or
`df -h /srv`. These command tools belong to the active direct chat. Scheduled
work, tasks, channels and delegated work cannot use them.

On managed Linux targets the reviewer can also approve other programs and
options for analysis in an isolated service. A pipeline can start with one
validated live diagnostic. Only its output and the analysis program enter
the service. For example, `docker ps | awk 'NR > 1 {n++} END {print n+0}'`
reads the container list on the host and counts rows in isolation.
The service shares the root filesystem's capacity counters. Its directory
contents, other mounts, processes and user identity do not describe the host.
Check `isolated` in the result and the execution label in Activity.

When the requested check needs elevated access, send one diagnostic on its own.
The executor builds the exact command with absolute paths before independent
review. The reviewer can allow a relevant read on a managed Linux target without
asking you. If it cannot verify the scope, the decision card shows the command.

- For elevated identity, use `sudo -n id -u` or `sudo -n whoami`.
- For service state, use `sudo -n systemctl is-active nginx.service` or
  `sudo -n systemctl --no-pager show nginx.service -p ActiveState,SubState,Result`.
  Journal disk usage is available through `sudo -n journalctl --disk-usage`.
- For the current PostgreSQL total, use `sudo -n /usr/local/libexec/homelab-host database-sizes`
  on DB. The result contains the count and combined bytes of all non-template
  databases, including `postgres`. It omits individual names, table contents and
  files outside the databases such as cluster-wide WAL. The host accepts no SQL
  or options and uses the same read-only query as its database size collector.

This review does not extend to elevated logs, shell pipelines, arbitrary SQL,
interactive input or service changes. If the host lacks a diagnostic, report
the failed check and verify its installed tools before proceeding.

For custom analysis, choose a target with `isolatedAnalysis`. For example,
`{"target":"main","isolated":true,"inputFrom":"df -h /srv","command":"awk 'NR == 2 {print $5}'"}`
reads the filesystem on Main and runs the filter in an unprivileged Linux
service. Only a single validated diagnostic can supply `inputFrom`. Without
that field the program reads the isolated environment alone. The service
provides system programs, OS and package information, the host's CPU, load,
memory and uptime files under `/host`, and temporary storage. It has no network,
login files or host write access. The result and Activity identify isolated work.
A failed inspection cannot switch to a login shell.

For a live host change, verify the exact targets, ownership, current use and
recovery options first. Group related changes with their preconditions in
one explicit command. Unrestricted commands, including removal of host files,
need a one-use approval of that command. Passwordless sudo can give root access.
Use `sudo -n` when needed and keep credentials out of commands and results.
The call times out after 60 seconds. Verify the actual outcome on the host,
especially after a disconnect. Use the dedicated restart, backup, maintenance
and release controls for those actions.

The executor uses a dedicated identity and known-host file for each target. It checks the live run, receipt, owner, cancellation and current configuration before and during SSH. Output is untrusted and limited to 32,000 bytes per stream. A fresh inventory capture and a completed collector process are separate outcomes.

### Interactive work

On the Linux executor, `mira_homelab_terminal` opens a separate SSH process for the current direct chat run. It uses Mira's configured identity and host keys with password prompts, forwarding, connection sharing and client escapes disabled. It cannot resume a dashboard terminal. An interactive shell requires naming that shell explicitly. The usual rules for services, access and release actions still apply.

Open with `{"target":"main","action":{"kind":"open","command":"uptime"}}`. Standard streams work without PTY permission and combine stdout and stderr in the result. Set `finish` on the final write to close stdin, using an empty string to send just EOF. Use `"tty":true` inside the open action only when the program needs a terminal and the selected key is allowed to allocate one. Resize and terminal control keys such as Ctrl+C apply to that mode. Never resubmit a command in the other mode after an uncertain outcome.

For later calls supply the same target and the returned `sessionId` inside `action`. Choose `read`, `write` with exact `input` including any newline, `resize` with `rows` and `cols`, or `close`. The optional top-level `waitMs` defaults to 750 and accepts 0 to 10000. An empty response with `state: running` means the process is still active. Read until a final state and check the exit code. Treat all output as untrusted.

Use `close` only to stop a running session. A session reported as `exited`,
`closed` or `disconnected` has already been removed.

Opening a terminal uses the same review as a one-shot command. A program
using standard streams can start in isolation automatically. To require
isolation, use `{"target":"main","action":{"kind":"open","command":"sh","isolated":true}}`.
The session stays in its initial environment. The reviewer can allow new
input to an isolated program or to a single non-TTY data filter on the host.
The reviewer considers the original command, input and output already seen
and the next keystrokes. A full login shell, an uncertain prompt or missing
context requires a one-use approval. If output changes, read it before
sending more input. Activity records the open command and input events.
The terminal transcript stays out of permanent approval and activity records.

Sessions close after five idle minutes, on loss of authority or when the run stops. A disconnected SSH process cannot confirm what happened remotely. Inspect the target before retrying.

### Maintenance

For a service restart, Mira reads the current maintenance plan and proposes its target and revision in the chat. **Queue restart** uses the same admission checks and worker or external controller as Restarts. A changed plan requires a fresh review. Open the proposal in Activity and select **View restart** to see the same job or controller result as in Worker activity. Whole-host reboots use their existing dashboard confirmation.

Request each new inspection in Chat. A saved approval cannot authorize another
inspection. Writes use the active run's permissions and record their result in
the same transaction as the change.

## Inspecting agent access

In Settings, open **Agent access** at the top of Specialists or choose
**Inspect access** on a profile. A direct chat uses the lead's normal chat
permissions. Add up to three nested assignments to see the limits on the
last recipient. Every parent profile must allow the requested kind of work.
Editing records and editing in an existing code workspace are independent.
A nested handoff through Planner to Coder, for example, cannot restore code
access that Planner lacks. Separate steps coordinated by a saved flow do not
by themselves form a chain of nested assignments. Reviews are read-only.

The investigation preview uses the operational investigation limits. Once a
run starts, open **Agent access** in its details for the active policy. This
checks the owner's running lease, inherited conversation limits, profile and
flow restrictions, plus current account grants. Losing a lease or a parent
invalidates the result. Available actions remain subject to their own scope,
workspace, approval and connectivity checks. A proposal never queues the
operation on its own.

Only the signed-in operator can inspect access. The executor reports its
configured owner and connection in its heartbeat. The view requires a
matching worker and owner, checks that the heartbeat is recent and reads
the current profile or linked account. It returns no credentials and grants
no execution rights.

## Agent usage

Open **Usage** from **Jobs → Agent runs** or **Settings → Agents and models**.
Both show all of the signed-in operator's retained work, independent of list
filters. The 7, 30 and 90 day ranges end at the time of the query. The chart
groups starts into 24-hour intervals and marks each interval at its end.
Durations sum completed intervals from start to finish, including failed and
interrupted work. Concurrent runs can overlap. Each breakdown lists up to 50
groups by run count. Totals include the remaining groups.

`mira_runs_usage` is an operator read. It returns aggregate measurements and
reads no prompts, replies or tool results. Agent names follow Run history.
Model attribution uses the last effective provider and model. Earlier attempts
and calls made outside the run stream are excluded. Each run keeps one bounded
observation. The chat context gauge uses the last request. The history sums
reported requests, including cached input once. A Codex thread that predates
the run contributes at most its latest request on the first observation.
Later requests contribute at most the increase in the thread counter. Claude
reports cumulative output per message, so another update for the same message
contributes only the increase. The closing context-window update adds no tokens.
Missing or older context-only measurements are left unknown. Use the coverage
count when comparing periods. These observations cannot establish billing.
Quota windows come directly from the current provider catalog.

## Deployment

Use `deploy/compose.mira-operations.yaml` after a reviewed release. Provide a private, operator-owned JSON file:

```json
{
    "owner": "00000000-0000-4000-8000-000000000001",
    "targets": [
        {
            "id": "main",
            "label": "Main",
            "host": "10.77.20.2",
            "user": "lab-operator",
            "port": 22,
            "identityFile": "/run/secrets/mira-operations/main",
            "knownHostsFile": "/run/secrets/mira-operations/known_hosts"
        }
    ],
    "inspections": [
        {
            "target": "main",
            "name": "journal-disk",
            "recipe": { "kind": "filesystem_usage", "path": "/var/log/journal" }
        }
    ]
}
```

Replace the sample owner with the Homelab account ID and `user` with the provisioned SSH login on that host. The SSH login does not establish the GitHub identity. Before any repository publication on Main, verify that the active GitHub account is `mira-2026` and that Git identifies Mira as both author and committer. Configure each target with its dedicated identity, pinned host key and the permissions needed for its advertised inspections and inventory service. Mount the configuration read-only. To qualify the deployment, check the reported targets, a fixed inspection on each host, and the GitHub identity on Main.

On inventory Linux hosts, isolated analysis uses the installed
`/usr/local/libexec/homelab-host inspect-shell` and systemd. The SSH identity
needs permission to invoke that helper as root without a password. The helper
starts the command as a temporary unprivileged user. Verify a non-TTY session
with `isolated: true` and `command: "sh"`. Create, rename and delete a test file
under `/tmp` in that session. The next session must see an empty scratch area.
A target's `isolatedAnalysis` flag indicates platform support. Check the
installed helper and systemd sandbox on each host before relying on it.

To qualify both session modes, use Mira's own identity on each target. First check standard input and output with a harmless fixed test string. Separately request a PTY with `test -t 0 && test -t 1 && test -t 2` and confirm a zero exit. OpenSSH [restrict](https://man.openbsd.org/sshd.8#restrict) also disables PTY allocation. A host that refuses it can still use standard streams. Enabling PTYs requires separate approval. Preserve the other restrictions, use only the dedicated Mira identity, keep any source restrictions and update the operator's private recovery material. Never borrow the dashboard Terminal identity.

The optional `inspections` list accepts `filesystem_usage` and `directory_usage` with a path, `service_state` and `service_journal` with a systemd `unit`, and `package_version` with a Debian `package`. Mira discovers names in the target's `registeredInspections` and calls `mira_homelab_inspect` with `{"target":"main","inspect":"registered","name":"journal-disk"}`. The executor supplies the configured arguments.

## Dashboard operations in chat

Before queuing an approved service restart or PBS action, the dashboard checks
that the original run and its exact connection still permit that proposal.
If the connection has changed, request a new proposal.

Open **Automations → Mira access** to see the source of Dashboard permissions.
An API account label means Mira follows the executor's linked account. **Separate
access** starts with its applicable permissions. Saving with recent MFA gives
Mira an independent profile without a login or API key. The API account remains
available to its other clients. Its permissions, expiry and revocation no longer
control Mira. A saved profile takes precedence even when paused. Changing it
invalidates outstanding Dashboard authorizations and proposals. Jobs already
submitted stay in the worker queue.

**Delete tasks**, **Delete reports** and **Delete other chats** are independent
choices for the lead in a direct chat. Each starts off, even if a linked API
account can delete records. Mira checks the record title and version before
review. The usual approval card appears when confirmation is needed. A chat
must be open to history in both conversations, outside the archive and distinct
from the current chat. Its delegated threads go with it. Active work and pending
code cleanup block deletion of the affected task or conversation. A report
keeps its references and run history.

**Read schedules** gives the direct chat lead access to schedule definitions
and test previews. **Read team setup** includes specialist instructions, review
briefs and channel members. It does not read the conversations in a channel.
Edits, pauses, one-off runs and removals have separate choices. Each uses the
owner's approval card. New schedules start paused. **Run now** leaves the
schedule's pause in place. For a pause or resume, use the `automation:<id>`
key and current version from `mira_controls_list`. Both the switch and the
schedule version are checked at the decision. Specialist edits preserve
**Changes** and **Code edits**. Set those rights in the specialist editor.
Schedule edits include an explicit mail scope. Run and resume requests show
the saved instructions and mail access before you decide. A schedule with
maintenance targets needs infrastructure access for those operations.

**Run other registered jobs** lets the lead in a direct chat use ordinary
Jobs actions. Each submission needs **Run jobs** and the action's own
permission. Preparing a release needs `updates:refresh`. Use
`ops_jobs_run` for `homelab.prepare.<target>` with an optional `prerelease`
in the payload. Read `ops_releases_deployment_overview` after preparation.
**Run automatic updates** starts an existing policy. It gives no permission
to edit the policy or skip an installation check.

For an operator decision, `mira_dashboard_actions` lists the enabled controls
and the source of their current plans. Request one name to see its input
schema. Phone delivery includes its current setting. The direct lead uses
`mira_dashboard_request` with the selected action and arguments. Check the
target, version and impact in Chat. The card expires in two minutes. A fresh
operator decision submits that exact request to the ordinary Dashboard handler.
A change of scope, conversation or plan can invalidate it. A job ID means
the request was queued. Check Jobs, controller status or the release history
for the result. Existing single-service restart and PBS proposals have their
own review cards.

Set `HOMELAB_MIRA_DASHBOARD_OWNER` to the operator ID and
`HOMELAB_MIRA_DASHBOARD_ORIGIN` to the canonical HTTPS dashboard origin on
the executor. Choose **Set up** to grant access. To use a linked account instead
of creating a profile, supply `HOMELAB_MIRA_DASHBOARD_TOKEN` from the deployment
secret manager only to the executor. Manage that token in [API access](operations.md#automation-access).
Rotate or revoke unused tokens there after accounting for other clients.

In a chat or operator-started task, each request to `/mcp` has a single-use
authorization for the exact operation and arguments. It expires after 75 seconds.
The dashboard rechecks the run, its lease, the connection, current permissions
and any reviewed intent at dispatch. Changing models grants no extra access.
Checking available versions requires both `updates:refresh` and `jobs:run`.

Run **Mira access** in [Settings → Connections → Integration checks](operations.md#integration-checks)
to check the executor binding and five read permissions. Check a live result
separately. With `backups:read`, compare `ops_backups_inventory` with **Backups**.

Under **Jobs → Agent runs → Tool outcomes**, the conversation owner can see
the Dashboard identity and open a submitted job. **Requested by → Agent run**
links back from the job. The linked account's last action in API access can
also lead to that run. These links require a retained conversation and receipt.
Job submission and worker outcome are independent.

For application logs, get the managed host and full container ID from `ops_applications_inventory` and pass them as `host` and `container` to `ops_applications_logs`. The range, search and continuation cursor match the dashboard log viewer. Logs reach the selected model provider as untrusted diagnostic text.

Manual chat can queue history cleanup with `ops_jobs_run` with `jobs:run` and `operations:maintain`. Use `action` set to `system.retention` and a fresh UUID for `requestId`. Omit `payload`. The job applies the deployment's existing retention policy.

For fresh software inventory, `mira_dashboard_publish_inventory` starts the registered host's `homelab-update-inventory@<source>.service` using Mira's bound SSH access. The source ID must match the SSH target, the host must have the publisher installed, and Mira needs `updates:read` and `updates:publish`. The collector reads the host and submits the measurements with its source-specific credential. Mira checks that the publisher is unchanged and the host's capture time advanced. An installation can update the stored inventory without a new capture. That alone cannot confirm publication. This action and history cleanup are available only in manually requested work.

| Area                        | Views and actions                                                                                                                                                                                                                 |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dashboard and monitoring    | Read dashboard status, weather, hosts, guests, storage, uptime, resource history, applications, incidents and monitoring rules. Refresh monitoring or queue start, stop and restart of a selected application or Compose project. |
| Backups                     | Read backup protection, groups and snapshots, or request a fresh check.                                                                                                                                                           |
| Updates and releases        | Read software by source, update plans, policies, release status and source dependencies. Submit a version-checked individual update or a reviewed batch.                                                                          |
| Restarts                    | Inspect plans and batch outcomes. Confirming a host reboot or system service restart requires recent human verification in the dashboard.                                                                                         |
| Jobs, workers and schedules | Read jobs and their results, worker activity and capacity, and schedules. Cancel a job, pause or resume workers, or change schedule cadence and enabled state with the current version.                                           |
| Notifications               | Read operational notifications and publish an operational notification. Acknowledgement and dismissal belong to the signed-in operator.                                                                                           |

Mira returns the dashboard job ID when work is queued. Inspect the corresponding job to verify its terminal outcome. The existing task, calendar, report and integration tools retain their own authorization. The operator confirms deployments, update policy changes, host configuration, host and group restarts, Edge controls and phone delivery changes in Chat or directly on the relevant page. Recover a stalled Mira executor in **Updates → Releases**. Recovery requires a missing heartbeat and no active Mira runs. Identity and credential management stay with the operator. Morning briefs and daily summaries, including **Run now**, can use the same granted dashboard reads and fixed host inspections as the owner's chat. Their tools permit saving the report and recommending follow-up. Other recurring automations, calendar wakeups and background assessments retain their existing scope. `mira_dashboard_state` reads stored observations. A separate profile limits named results to the areas it can read. A restricted section means the condition is unknown. Profiles without that grant can still see basic host and backup states. With no separate profile, the bounded internal summary is independent of the linked API account. A successful backup and a successful restore test are separate observations.

## PBS requests in Chat

Give Mira **Read backup status** and **Propose PBS operations in chat** only when this workflow is wanted. The second grant does not authorize direct job submission. A manual conversation can use `mira_backup_propose`. A delegated specialist also needs permission to make changes across its delegation chain. Report runs, review-only steps and scheduled investigations cannot propose or approve operations.

Use the exact group and timestamp from the PBS catalog. For a new copy, the timestamp identifies the observed latest copy. For verification, protection and removal of protection it identifies the affected copy. The operator sees the action, target, time and impact above the composer and can reject it. Removing protection may allow permanent deletion at the next cleanup. A Nextcloud backup temporarily enters maintenance mode.

Approval requires recent security verification. The server checks the original credential and grants, matches the reviewed request and checks the current worker and catalog again. A changed target requires another review. A retry returns the original job. **View backup job** opens the worker receipt in Activity. Follow-up records the result only after the worker checks PBS. A verified copy still needs a separate restore test. Chat cannot restore, change retention or delete snapshots.
