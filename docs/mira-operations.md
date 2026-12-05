# Homelab administration in Chat

Manual chat and manually started tasks can inspect provisioned hosts, publish fresh inventory and submit the dashboard operations listed below. Main code jobs run in their own workspaces.

## Authority and execution

`mira_homelab_targets` lists the configured SSH targets for the account. `mira_homelab_inspect` supports identity, health, services, disk, containers and managed GitHub identity. On Main, `inspect: "github_pr_status"` and a positive PR number return the reviewed head, check runs and review decision.

In manual chat, describe the problem, for example “What is using the space under /srv on Main?” Mira can select the host and run `mira_homelab_diagnose` for filesystem capacity, directory usage, service state, recent service logs or a package version. The query accepts the path, unit or package found during the investigation. Activity records the command, output and exit status.

The executor uses a dedicated identity and known-host file for each target. It checks the live run, receipt, owner, cancellation and current configuration before and during SSH. Output is untrusted and limited to 32,000 bytes per stream. A fresh inventory capture and a completed collector process are separate outcomes.

For a service restart, Mira reads the current maintenance plan and proposes its target and revision in the chat. **Queue restart** uses the same admission checks and worker or external controller as Restarts. A changed plan requires a fresh review. Open the proposal in Activity and select **View restart** to see the same job or controller result as in Worker activity. Whole-host reboots use their existing dashboard confirmation.

For a pending command saved by an earlier version, **Approve inspection** is available when the exact command matches a built-in inspection or a registered diagnostic for that host. Approval wakes the conversation. The resumed inspection checks the host binding and any approved diagnostic revision, consumes the approval once and returns its exit code and output. The review shows when an old command has no matching operation. Task, calendar and memory proposals apply the reviewed change in the decision transaction.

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
            "user": "rajohan",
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

Replace the synthetic owner with the intended Homelab account. Configure each target with its dedicated identity, pinned host key and the permissions needed for its advertised inspections and inventory service. Mount the configuration read-only. To qualify the deployment, check the reported targets, a fixed inspection on each host, and the GitHub identity on Main.

The optional `inspections` list also accepts `service_state` with a systemd `unit` and `package_version` with a Debian `package`. Mira discovers names in the target's `registeredInspections` and calls `mira_homelab_inspect` with `{"target":"main","inspect":"registered","name":"journal-disk"}`. The executor supplies the configured arguments.

## Dashboard operations in chat

In a manual chat or operator-started task, Mira can discover its granted dashboard views and actions with `mira_dashboard_access`. The executor calls the same `/api/automation` router used by other machine clients. Dashboard checks the machine account, current grants, expiry and revocation on each request.

To connect a deployment, create a dedicated automation account in dashboard Settings. Supply its token as `HOMELAB_MIRA_DASHBOARD_TOKEN` only to the Mira executor. Set `HOMELAB_MIRA_DASHBOARD_OWNER` to the intended Homelab operator ID and `HOMELAB_MIRA_DASHBOARD_ORIGIN` to the canonical HTTPS dashboard origin. Enabling a view takes the corresponding read permission. For example, checking available updates requires both `updates:refresh` and `jobs:run`; it does not require `updates:apply`. Rotate or revoke this credential in Settings.

On the first rollout, confirm the account and its grants in Settings with recent MFA. Store the token in the deployment secret manager and forward all three settings to the `mira` service in the Compose file used by the host. After deploying, call `mira_dashboard_access` from the owner's chat and check that it returns `configured: true` and the expected views. Verify one granted read, such as `backup_protection`, against the dashboard. Later releases reuse the account and its valid token.

The `application_logs` view uses the managed host and full container ID from `applications`. Its range, search and continuation cursor match the dashboard log viewer. Logs reach the selected model provider as untrusted diagnostic text. Manual chat can also queue `clean_expired_history`, which applies the deployment's existing retention policy.

For fresh software inventory, `mira_dashboard_publish_inventory` starts the registered host's `homelab-update-inventory@<source>.service` using Mira's bound SSH access. The source ID must match the SSH target, the host must have the publisher installed, and Mira's dashboard account needs `updates:read` and `updates:publish`. The collector reads the host and submits the measurements with its source-specific credential. Mira compares the capture timestamp with the previous dashboard observation before reporting publication. This action and history cleanup are available only in manually requested work.

| Area                        | Views and actions                                                                                                                                                                                                                 |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dashboard and monitoring    | Read dashboard status, weather, hosts, guests, storage, uptime, resource history, applications, incidents and monitoring rules. Refresh monitoring or queue start, stop and restart of a selected application or Compose project. |
| Backups                     | Read backup protection, groups and snapshots, or request a fresh check.                                                                                                                                                           |
| Updates and releases        | Read software by source, update plans, policies, release status and source dependencies. Submit a version-checked individual update or a reviewed batch.                                                                          |
| Restarts                    | Inspect plans and batch outcomes. Confirming a host reboot or system service restart requires recent human verification in the dashboard.                                                                                         |
| Jobs, workers and schedules | Read jobs and their results, worker activity and capacity, and schedules. Cancel a job, pause or resume workers, or change schedule cadence and enabled state with the current version.                                           |
| Notifications               | Read the machine account's operational inbox and publish an operational notification. Acknowledgement and dismissal belong to the signed-in operator.                                                                             |

Mira returns the dashboard job ID when work is queued. Inspect the corresponding job to verify its terminal outcome. The existing task, calendar, report and integration tools retain their own authorization. Identity, machine credential administration, production deployment and automatic-update policy changes remain operator actions. Morning briefs and daily summaries, including **Run now**, can use the same granted dashboard reads and fixed host inspections as the owner's chat. Their tools permit saving the report and recommending follow-up. Other recurring automations, calendar wakeups and background assessments retain their existing scope. Even without a machine credential, reports and manual chats can read stored host states, installed Homelab container observations, backup task outcomes and their timestamps alongside incidents and jobs. A successful backup and a successful restore test are separate observations.
