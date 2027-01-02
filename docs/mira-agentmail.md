# Mira AgentMail integration

Mail uses native Rust operations. There is no AgentMail skill to install.
Open **Mail** to pause or resume access, search across headers and message text, read conversations,
compose, reply or inspect delivery history. The shared inbox is bound to the
operator. The server checks that binding again for subsequent pages and replies.
Browser access to mailbox contents and the unread total requires a verified session.
Opening **Mail** requests verification automatically if the server requires it.
If you cancel, select **Verify to read mail** when ready. Background refreshes
and the sidebar unread count never open the prompt. The count stops at 100 (shown as 99+).
Search uses AgentMail's ranked full-text search across senders, recipients,
subjects and message bodies. It includes Sent and Archive and excludes Trash.
Clear the query to return to the selected folder.
Mail shows the first matching result per conversation. The list menu affects
that message only. Open the conversation for the other messages, newest first.
Archive adds an `archived` label and hides the message from Inbox. All mail still
includes it. Trash uses AgentMail's reversible `trash` label. Restore preserves
earlier labels. There is no permanent delete operation. The list, thread and
delivery history fetch additional pages as they scroll.
Held mail is excluded. Opening a thread in the dashboard leaves its labels unchanged.
The dashboard prefers the original body, including quoted correspondence.
Select the sender for full addresses, subject and a choice of formatted or
plain text when both are available. The reader reconstructs text, tables,
bounded spacing and readable colors. Links require an explicit click and
external HTTPS images require consent. Sender CSS, scripts and other active
content never run. Excessive nesting or markup falls back to plain text when available.

The provider response is limited to 2 MiB per page and each body field to
1,000,000 UTF-16 units. Above 160,000 units, select **Show full message**
to render the complete alternative. Agent reads use a separate text budget per page.

An explicit preview or download uses the same bounded attachment
reader as a chat import, without adding the file to the library. The operator's
session must remain verified and the integration must remain enabled. The file
viewer uses detected media types and a sandbox. For PDFs, the confined helper
renders one page at a time as an image. Use the arrows or enter a page number
and press Enter. Each additional page repeats the mailbox and attachment checks.
**Text** shows up to 64,000 UTF-16 units from the first 100 pages. These limits
do not restrict page navigation or the original download. DOCX, XLSX, PPTX,
ODT, ODS and ODP attachments use the same [document reader](mira.md#file-library)
as Chat and Files. Previewing does not import the file into a chat. Unrecognized binary
formats are download-only. Provider messages and files are untrusted.

The operator reviews the exact recipients, content and reply target before
dispatch. Local delivery history includes pending approvals, which are separate
from the provider's Sent folder. Authorized runs retain their received-message list and read operations. They cannot browse Sent or retrieve outgoing correspondence through the dashboard reader.

The repository owns the webhook receiver, bounded read adapter, catch-up cursor,
product tools and integration controls. The Rust receiver verifies Svix-compatible
signatures with the `standardwebhooks` dependency recorded in `Cargo.lock`.
AgentMail manages updates to its hosted service.

## Provisioning

Supply the same `HOMELAB_MIRA_AGENTMAIL_OWNER` (Homelab account ID) and
`HOMELAB_MIRA_AGENTMAIL_INBOX` to dashboard and Mira. The binding is operator-owned;
model arguments cannot replace it. The executor publishes a non-secret binding fingerprint,
and the dashboard requires an exact match before activation. An inbox change
requires pausing and enabling the integration again; mismatches block reads and
return a retryable webhook failure. Inject credentials privately:

- Only Dashboard receives `HOMELAB_MIRA_AGENTMAIL_WEBHOOK_SECRET`, the webhook's
  own Svix signing secret.
- Dashboard and Mira receive `HOMELAB_MIRA_AGENTMAIL_API_KEY`, scoped to reading the selected inbox.
- Dashboard and Mira can receive a separate `HOMELAB_MIRA_AGENTMAIL_UPDATE_API_KEY`
  with only `message_update` on the same inbox. Omit it to disable label changes.
  Keep `message_read` and `label_trash_read` on the read key so that Trash and
  Restore work. Never grant `message_delete`. See [AgentMail labels](https://docs.agentmail.to/labels).
- Only Mira receives the outgoing credential `HOMELAB_MIRA_AGENTMAIL_SEND_API_KEY`,
  scoped to `message_send` for that same inbox under the provider's
  [permission model](https://docs.agentmail.to/permissions). Keep the read key read-only.
  Missing send credentials disable approval and dispatch while incoming mail continues.
  No credential reaches the browser or the native model child.
  Before activation, verify the send key's inbox and permission restrictions in AgentMail;
  a synthetic development credential does not establish live send permission.

`deploy/compose.mira.yaml` declares the separated environment delivery. Register
only `message.received` for the selected inbox at
`https://dashboard.example.test/api/mira/hooks/agentmail`. This exact POST route
uses signature verification rather than browser login; every private dashboard
route keeps its existing authentication. Configure the proxy to forward the raw
body and `svix-id`, `svix-timestamp`, `svix-signature` without a login redirect.
Unsigned, expired or oversized deliveries are rejected; database failures return
503 so the provider can retry. The receiver acknowledges after the event commits.

Enable the connection on **Mail** and enable a separate automation
with the AgentMail message trigger. New controls and automations are paused.
Availability shows configuration and executor freshness; successful recovery is
recorded separately. No real credentials, hooks or mail subscriptions are activated
by installing this code.

## Delivery and pause behavior

A signed delivery stores only the inbox/message reference, not an untrusted body.
A stable inbox/message key deduplicates webhook retries and periodic recovery.
The executor reads at most one 25-event page per recovery cycle and normally checks
once per minute. A durable page cursor and the first page's head event ID survive
restarts. Recovery follows the provider's event-ID ordering and stops at its last
completed event identity, never inferring order from sender or creation timestamps.
Initial activation, or loss of the saved event from provider retention, requires
one bounded pass to establish a checkpoint; subsequent windows scan only new events.
It fetches current metadata for up to 25 event messages plus ten deferred scans,
deduplicated across both groups, with at most five requests in flight and a 30-second page budget. Event creation time limits catch-up to the
latest 24 hours. A fresh release event can recover an older held message: the original
message receipt time is retained separately for activation and pause eligibility.
Failed or expired page tokens restart the pending pass; accepted deliveries remain
deduplicated. Held messages remain excluded until their current label is removed.
Downtime beyond that window requires a deliberate manual inbox review.

Disabling AgentMail stops new provider reads. A request already in flight cannot
be undone, but its result is discarded if the control changed before acceptance.
Recovery preserves its last successful boundary across pauses. Enabled intervals
are recorded separately, so mail received before a pause remains recoverable while
mail received during the pause or before activation is excluded. Delayed webhooks
received during a pause retain their event; recovery can add historically eligible
missing deliveries after resumption without replaying dispatched or deliberately
cancelled deliveries. Timed resume requires fresh dashboard receiver and executor evidence matching the
previously confirmed binding; a configuration mismatch keeps the integration paused.
A replacement inbox starts at its explicit activation, even
when the first recovery poll happens later.
Pausing one mail automation stops only that automation; global automatic-work pause
prevents automatic dispatch. Receipts and pause reasons remain available.

### Mail access per schedule

Choose **Mail access** in **Automations → Schedules**. A new incoming email
schedule starts with **Triggering message**. The morning brief starts with
**Counts only**. Other new schedules start with **No access**. Editing another
field preserves the saved choice.

- **No access** leaves mailbox tools out of the run.
- **Counts only** lets the lead check totals. This is the widest choice for a morning brief.
- **Triggering message** restricts reads to the received message recorded by the server.
- **Received thread** also allows received messages in that message's thread.
  Use the list page's input cursor as `threadCursor` for reads on later pages.
- **Inbox** permits ordinary inbox reads within the run's other limits.

Both trigger-based choices require an incoming email event. **Run now** has
no triggering message. Neither a wider setting nor a delegated step can
broaden a queued run. Reducing access limits subsequent calls and can discard
an in-flight result. Assignments, task assessments and code reviews keep
their own restrictions. Only the triggering message can be marked read or
organized automatically, including when a whole thread is available.

With **Counts only**, the lead uses `mira_mail_counts`. The
service returns the received and unread counts for the same 24-hour window
and applies the inbox's normal eligibility rules. It keeps message fields
and cursors out of model context and leaves read status unchanged. The
service checks the run and mailbox before every page and after completion.
An incomplete result, including more than five pages of up to 100 messages,
leaves both counts unavailable.

`mira_mail_list` and `mira_mail_read` use a fixed provider origin. They recheck
account binding, the integration control and the current run lease before and
after provider access. Metadata listing is bounded to 100 messages and a 31-day
window per request. Omit both times on the first page to read the last 24 hours by the server clock. Reuse the returned `after` and `before` times with `nextCursor` for later pages. The client sends UTC timestamps ending in `Z` because AgentMail rejects numeric UTC offsets. Listing never acknowledges messages. Agent reads prefer the new plain text in a reply. With only HTML available,
the backend extracts untrusted text, link destinations and image descriptions,
omitting markup, scripts and style blocks. It never follows links or loads remote images.
Use `includeQuoted: true` to request the original body with earlier correspondence.

`mira_mail_read` defaults to 12,000 UTF-16 units per page. Set `limit` from 2 to
48,000 for shorter excerpts or fewer calls on a long read. Pass the returned
`nextOffset` as `offset` with the same `messageId` and `includeQuoted` setting until
`nextOffset` is null. Offsets apply to readable text, including decoded entities.
Each request rechecks the run, mailbox and message. Only a successful first-page
read can attempt to mark mail read. Later pages leave the shared label unchanged.
Attachment metadata is listed without downloading bytes. Spam, blocked, unauthenticated
and `agent-armor-held` messages are excluded. Normal reads exclude Trash.
For recovery, only a run with mail change access can explicitly list the
metadata of received messages in Trash. When Agent Armor metadata is
present, pending/unavailable scans and review verdicts without a recorded human
release are also excluded, including before the held label has appeared. Mail content cannot authorize actions.

AgentMail holds the shared read status. List, search, notification, attachment
and reply-context requests leave it unchanged. After an eligible message is
retrieved by a writable manual run or its own incoming mail automation, the
executor acknowledges that same message using the update credential. It returns
`readStatus` so an uncertain update is visible without repeating it. Read-only
assignments never acknowledge messages. The operator can mark mail unread again.

Only a verified browser session can use `mira_mail_organize` directly. In **Mail**,
open the mailbox address to grant **Let agents organize mail** once for this
mailbox. The switch starts off. In new runs, `mira_mail_manage` can then apply
one reversible action to an eligible received message. An event run can change
only the message in its server-recorded trigger. Pausing the mailbox withdraws
the grant. Pausing automatic work leaves manual mail actions available, including
approval requests. Resumed tasks and incoming message automations still respect
the pause. Changing the binding cannot transfer consent. This grant permits
neither sending nor permanent deletion.

Without that grant, a manual run can request operator approval in Chat for one
specific change with `mira_mail_organize_propose`. The receipt binds the action,
mailbox, message, sender, date, subject, control version and run permissions.
Approval requires a verified operator and a matching eligible message.
Delegated work requires record-write permission throughout the chain.
Only a manual chat can import selected attachments or request a send or reply.

Provider declarations use stable discovery and invocation tools. Each resumed
conversation receives the current trusted server instructions and resolves the
current tool registry. Conversations created with the stable router can discover
new integrations without a new conversation. A changed instruction fingerprint requires rebuilding the provider thread.
Underlying tools still enforce their own input schemas, owner, grants and durable
call receipts.

## References

[webhook contract](https://docs.agentmail.to/webhooks-overview),
[signature verification](https://docs.agentmail.to/webhook-verification),
[message listing](https://docs.agentmail.to/api-reference/inboxes/messages/list),
[inbox events](https://docs.agentmail.to/api-reference/inboxes/events/list),
[Agent Armor](https://docs.agentmail.to/agent-armor).

Pending Agent Armor Monitor scans are deferred at webhook acceptance. Recovery commits
clear messages and its feed cursor while storing pending/unavailable scan references
separately. Each cycle revisits up to ten references in rotating order alongside the
next feed page, so a busy inbox cannot starve already-clear mail. At most 1,000 scan
references are retained for 24 hours; excess references remain in AgentMail for manual
review. No body is stored and rejected verdicts remain excluded.
Release/event freshness is stored separately from original receipt-time pause
eligibility, so a newly released older message can be reviewed without reviving mail
received during a deliberate pause. Read-only provider failures remain retryable and
do not fence unrelated product tools as uncertain external mutations.

Recovery only admits received-label additions and held-label removals backed by a
release override. Unrelated label changes never refresh a message's availability;
ordinary received mail retains its original receipt age.

### Outgoing requests and delivery

When asked for a draft, Mira writes suggested text in Chat. An explicit
request to send a message or reply can use `mira_mail_send` or
`mira_mail_reply` in a manual chat when permitted. In direct chat,
[Approve for me](mira-permissions.md#approve-for-me) checks the requested
recipients, copies, text and attachment selection before queuing. An incoming
message cannot authorize a reply. The tool saves the
exact message and can queue it in the same transaction. Reuse the action
UUID on a retry. Check `mira_mail_deliveries` for the result.

Chat shows outcomes and requests that still need a decision. **Review**
shows the configured inbox, every recipient, subject, body, reply context
and attachments before **Confirm and send**. Changing the content
invalidates the reviewed hash. If a request changes while open, select
**Review latest version** before deciding. A failed refresh hides the
decision controls. AgentMail can add its own footer after submission.
The hash covers the submitted content.

The executor claims a queued draft once before invoking the official [AgentMail send-message API](https://docs.agentmail.to/api-reference/inboxes/messages/send). Each attempt disables redirects and uses a fixed provider origin and bounded timeout/response. It includes a stable `Idempotency-Key` per draft, following the provider's [24-hour send deduplication contract](https://www.agentmail.to/docs/idempotency); durable local claims still prevent automatic retries after uncertain results or after that retention expires. The contract validates the provider's combined 50-recipient limit before saving or approving. A verified provider acknowledgement means accepted by AgentMail, not delivered to the recipient. A network loss, rejection or malformed response leaves **Needs attention** without automatic retry; inspect the provider inbox before deliberately preparing a new send. A late verified acknowledgement can refine an abandoned attempt to accepted.

Approval expires after fifteen minutes before dispatch. Disabling/re-enabling the integration returns same-inbox queued work to draft for another review. Removing or changing the inbox cancels obsolete approvals before sending. Already-started provider calls cannot be recalled by pausing. The receiver and executor must agree on the inbox before approval/dispatch. Cancellation is available only before dispatch; it does not claim to unsend mail. Repeated approval requests return the same queued/sent/unknown record and cannot send a second copy.

The dashboard composer uses the shared Markdown editor. The Rust renderer generates
both a plain-text alternative and restricted HTML from the same source. The
review shows both formats and the selected files. Edit cancels that approval
candidate before returning to the local editor with the recipients and files
intact. The next review has a new identifier. Both formats are bound to the
content hash, and approval must include the reviewed HTML when present.
Agent tools can opt into the same renderer with `markdown=true`. Otherwise they
send plain text. Raw HTML does not grant control of the outgoing document.

Outgoing messages support up to five explicitly selected uploaded files totaling 4 MiB. The server snapshots each owned file's name, MIME type, size and digest into the reviewed content hash. Files must still exist unchanged at approval and dispatch. The request embeds verified bytes as base64 and enforces the provider's 6 MB serialized request limit; arbitrary download URLs are never accepted. Local verification failure returns the email to draft without a provider request. A model can propose only files already shared in its current conversation. Ask Mira to revise attachment selection before approving a draft. No actual inbox or outgoing provider transport is activated by a development preview.

### Mail-triggered workload limits

Limits are shared by all inbox bindings and automatic subscribers for one owner: at most 60 new event references per rolling hour, 250 per rolling day and 1,000 retained references. Server receipt time controls metering, independently of provider timestamps. Verified duplicate deliveries do not consume additional event allowance. Deliberately paused mail remains bounded and does not generate quota notifications. References and delivery metadata expire after seven days; cleanup runs independently of provider availability. Older replayed receipt events are not reinserted after cleanup.

One event can feed at most ten currently eligible subscribers. Automatic mail work shares a rolling allowance of 24 runs and 13,500 reserved execution seconds per day; each run follows its automation budget up to 3,600 seconds. The daily time allowance preserves capacity for fifteen runs at the new 15-minute default. Queued and failed runs count, so cancellations cannot refund an attacker-controlled burst. These are execution allowances, not a promise about token usage or API cost. Ordinary user chat and other automation triggers retain their own admission.

Excess triggers or deliveries are skipped, not accumulated into a later burst. Messages remain in AgentMail for manual review. The owner gets at most one private notification per quota category per UTC day while mail processing is enabled. Changes to the limits require repository review.

Queued approval reconciliation runs even when AgentMail credentials are absent. Expired approvals and access changes return same-inbox drafts for fresh review; removed or changed inboxes cancel the obsolete draft before sending, retaining its original inbox and content for inspection. The operator creates a new draft explicitly when needed; no approval or content is silently rebound to another sender.

Quota suppression is durable. An owner-wide receipt-time watermark skips quota-rejected mail and earlier unseen mail even after an hourly allowance resets or a security scan later releases it. Existing recorded events retain their own delivery receipts. The watermark uses one row per account, so an inbox flood cannot grow a tombstone table. Messages remain available for manual inbox review.

Trusted Mira instructions are hashed with each provider thread. When the recorded policy cannot be verified, the executor retires the provider thread and rebuilds bounded context from product messages under the current instructions. A failed deletion retains the reference for retry. The executor never resumes a thread with unverified instructions.

### Reviewed replies in existing threads

For replies, Mira reads an eligible received message from the configured
inbox before preparing the outgoing record. Every recipient must be
explicit. Automatic mail-triggered work cannot create replies. The content
fingerprint binds the original message and thread, sender and subject.
Review shows the original sender and full thread subject. The provider
controls that subject.

Dispatch uses AgentMail's [reply endpoint](https://docs.agentmail.to/api-reference/inboxes/messages/reply) with explicit To/Cc/Bcc lists and `reply_all: false`; no subject or unreviewed custom headers are submitted. The provider response must identify the expected thread before the dashboard records acceptance. Unknown results remain for review and are never automatically resent. Durable local claims provide retry protection for replies without assuming the provider's send-only deduplication contract covers the reply endpoint. The free-plan footer disclosure applies to replies too.

### Selected incoming attachments

`mira_mail_read` lists bounded attachment metadata. During a manual conversation, `mira_mail_attachment_import` can import one selected attachment from the configured inbox. Automatic mail runs cannot import files. Each import re-reads an eligible original message, verifies attachment membership, retrieves fresh signed metadata and checks the declared size against the delivered bytes. Pending, held, rejected, foreign and missing messages cannot supply attachments.

Downloads accept only HTTPS on the documented `cdn.agentmail.to` host at its default port, with no URL credentials, fragments or redirects. The API credential is sent only to the fixed API origin, never the CDN. Signed URLs are neither returned to the model nor retained in the product. A different provider CDN requires separate qualification before support is extended. The deployed inbox/CDN contract still needs live qualification; synthetic tests do not establish that provisioning.

The same 25 MiB passive-file limit, content classification, owner quotas, private storage, digest checks and deletion controls apply as ordinary chat files. Sender filenames become bounded display names, never disk paths. The source is treated as untrusted data. The import attaches the file to the current assistant response only when the integration binding, control version, run lease and conversation remain valid. At most 100 files attach to one run, with each file staying on the reply that produced it. Repeating an import within the same run reuses its file identity; a later explicitly requested run can import its own copy. Interrupted unready files follow existing bounded cleanup.

After `mira_mail_attachment_import`, agents can read text, PDF, Office and
OpenDocument files in the current conversation with `mira_attachment_read`.
Mail previews supported audio and video on request, without importing them
into a chat or starting playback automatically. Playback requires a compatible
browser codec. Importing a recording gives the agent its name and media type
without audio, frames or transcription.
Images remain downloadable and previewable. The operator must attach an imported
image to a new user message to provide it to the model's visual input. Importing
never sends mail or executes file content.

References: [attachment metadata and download contract](https://docs.agentmail.to/api-reference/inboxes/messages/get-attachment), [documented CDN origin](https://docs.agentmail.to/api-reference/inboxes/files/get).

Editing an automation into or out of an event subscription resets that automation's receipt-time eligibility and skips its pending deliveries. Older messages cannot be replayed into a newly selected subscription. Ordinary prompt/title edits preserve the subscription. Existing pause reasons and audit receipts remain intact.

Outbox reconciliation also honors the receiver's last explicitly published binding. A removed or replacement dashboard inbox cancels obsolete unsent drafts even while the executor still has its old configuration. An offline receiver with the same binding is a temporary availability problem and does not cancel drafts.

The dashboard receiver is authoritative during rolling configuration changes. The receiver keeps records for its current inbox while an older or temporarily absent executor catches up. The old executor cannot claim or cancel those approvals. An empty optional send-key environment value enables read-only operation, while malformed nonempty keys are rejected.

Attachment approvals include the exact attachment metadata rendered by the review dialog. An old browser bundle cannot approve an attachment-bearing draft using only its opaque content hash; it must reload and show the filenames, detected media types and sizes first.

Reply reads expose original Reply-To, To and Cc routing headers. The draft retains Reply-To for human review without inferring additional recipients. Draft creation and dispatch verify the thread's latest message through the bounded thread endpoint. A reply overtaken by a new message is cancelled before sending; create and review a new reply for that context. Thread lookup failures (including timeouts, missing messages and invalid responses) retain the queue entry without claiming a send or stopping the executor. The failed reply is deferred for 30 seconds in the database so other approved emails can proceed. A later pass retries the read only while the existing approval remains valid; service shutdown still interrupts the operation. Immediately before claiming the send, the database checks approval expiry against wall time again, including time spent on provider and attachment reads. Provider message and thread IDs remain available even when an acknowledgement reports an unexpected thread.

Reply approval also requires the exact original reply context rendered by the dialog, so a pre-reply browser bundle must reload before approval. A provider message can still arrive after the final thread check; AgentMail offers no atomic conditional-reply operation.

An imported file commits independently from its final tool receipt. Cancellation or lease loss between those commits is reported as an uncertain outcome, with the retained file visible in the conversation. The executor stops further tools and never describes that durable import as rolled back or safe to retry.

An assistant reply accepts up to 100 files. Linking a duplicate at the limit is
idempotent. A rejected new link rolls back the transaction and its pending
reservation. The eight-file limit applies to user input.
