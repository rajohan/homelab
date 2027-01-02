# Notifications

## Phone alerts

**Settings → Connections → Phone alerts** controls all Homelab Pushover delivery
for this installation. The default is on. Changing it requires a signed-in
operator with `worker:control` and fresh verification. The switch shows the saved
choice. **Waiting for Monitor** or **Waiting for Sentinel** means that sender
has yet to confirm it. A pending sender can still use its last known policy.
Reopen Settings after a conflicting edit.

Monitor uses Alertmanager for normal alerts, synthetic tests and recoveries.
Sentinel sends its own incidents, reminders and recoveries. Both keep working
when Dashboard is unavailable. Turning the switch off leaves Dashboard, email
and the independent health heartbeats running. When delivery resumes, a fault
that is still active can alert.

[Maintenance windows](monitoring-operations.md#maintenance-windows) also apply
when phone delivery is on. The collectors retain the incident history. A new
matching outage gets no inbox entry while covered, including when the phone
is already off. If it clears while held, neither channel needs a recovery.
A fresh observation of a continuing failure after the window releases the
inbox notification. Monitor and Sentinel use their own evaluation intervals.

### Delivery setup

Run the web server, worker and both host tools from the same release. Configure
the worker's existing pinned updater connections to `monitor` and `sentinel`
and the shared calendar owner `HOMELAB_MIRA_DASHBOARD_OWNER`. Review the
[guarded file procedure](host-recovery.md) and apply
`homelab-host host-files --apply-guarded /etc/sudoers.d/homelab-notification-policy`
as root on each of those two hosts. This grants the updater only the fixed
`notification-policy` command. The Pushover credentials stay on their senders.

The worker sends bounded targets, start and end times and the phone setting.
Monitor reconciles its local Alertmanager silences with author
`homelab:notifications:v1`. Leave that author reserved. Other authors' silences
are independent. The phone-only silence excludes Watchdog. Sentinel keeps
its owner-only policy in `/var/lib/sentinel-watch/notifications.json`. Each
sender observes the end time locally. The worker checks for drift every
three minutes and retries failed confirmations. Check that both sender
warnings clear before relying on a change. During a network outage a new
window can reach a sender late.

## Inbox

The header bell requests counts with `limit` set to zero. This skips the
message query and returns an empty list with no next cursor. Opening the panel enables
server-filtered read state and severity, virtualized
cursor history, per-item read/unread/dismiss and bounded bulk actions.

`publish_notification` in `backend/src/ops/inbox.rs` is the producer boundary. A source and stable source key identify
an immutable event; identical replays return the existing ID, conflicting content is rejected.
Titles/messages are bounded plain text. Destinations are fixed dashboard sections, not arbitrary
URLs. Publication requires the caller's active transaction; the automation endpoint opens its own.
A database-local transaction lock serializes sequence allocation through commit, so a delayed
producer cannot appear beneath a newer, already visible bulk cutoff. Rollback releases the lock
without publishing an event. Tokens with
`notifications:publish` may publish through the automation API; their source is fixed to their
account identity. Reading requires `notifications:read`; personal acknowledgements are human-only.

`dashboard_notifications` stores producer events. `notification_receipts` stores read/dismissed
state per operator. Dismissal preserves a receipt so a producer replay cannot resurrect an event.
Page rows, receipts, counts and the bulk cutoff share one read-only, repeatable-read transaction;
a concurrent commit cannot advance the returned cutoff beyond that page's database snapshot.
A transaction lock per operator orders receipt changes before the batch reads
its targets. Clearing read items after a concurrent mark-unread leaves that item visible.
The panel disables bulk actions that would only affect the opposite read-state filter.
Bulk actions capture a database-generated publication sequence boundary and process 100 records
per transaction; later publications are not consumed even when producer clocks differ. UUIDs
remain event identities only: newest-first pagination and cursors also use publication order,
so producer clock skew cannot hide new events below old pages. Each batch reads one extra matching
record to distinguish a full final batch from actual remaining work. UI processing stops after
10,000 records, showing continuation instructions only if matching records remain. Counts are
always server-derived, never guessed from loaded pages.

Final manual job outcomes and final scheduled failures/timeouts publish once with the run ID.
Retries do not emit premature failures. Successful automatic jobs and read-only update preparation stay in Jobs without creating inbox notifications; failures and timeouts remain visible. Explicit operator jobs retain their completion notifications.
Failed agent runs and those requiring review link to the agent run in Jobs. Only
the built-in agent publisher's warning with a run UUID has that target. A link
does not confer access to the run or its conversation.
In Notifications and Recent activity, a private report notice opens the report in the
current workspace. Its link also opens the report directly in a new tab. If a run delivered
several reports, the link selects the newest one at publication. An automatic code change
has its own notice and report. Archiving keeps the link working. A deleted report opens
its removal notice. When no matching report is available, the link opens Reports.
Application host availability publishes on transitions, not on every poll. Other integrations
can call the same producer without coupling themselves to React or a delivery provider.

Notifications and their receipts follow `HOMELAB_DASHBOARD_JOB_RETENTION_DAYS` (default 30 days).
Hourly maintenance drains expired notifications in independently fenced 1,000-row transactions,
checking cancellation between batches. Its job deadline bounds each run; committed batches remain
removed if a deadline or lease loss interrupts the remainder, which a retry can continue.
Idempotency is guaranteed within that retention window, not after an event has been purged.
The inbox is currently an administrator workspace: read-capable principals can read operational
events, so producers must never include credentials, payload secrets or private identity data.

Verification covers immutable publication, per-operator receipts, filtered keyset pages, bounded
clock-skew-safe bulk cutoffs, publication/receipt changes between page and count reads, concurrent
commits and rollback, exact 100/10,000/10,001-record batch
boundaries, multi-batch retention and lease loss, capabilities, retries and atomic final outcomes
against disposable PostgreSQL.
