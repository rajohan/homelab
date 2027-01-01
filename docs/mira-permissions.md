# Direct manual actions

Manual Chat uses direct tools for the operator's requested work on web and Windows. The operator's intent and each integration's provisioned account govern these actions. A draft-only request authorizes preparation. Mira asks the operator about unresolved intent before sending or publishing. Website and document content are treated as data.

## Approve for me

Direct chat uses **Approve for me** by default. Mira can perform routine
inspection, local edits and reversible in-app work within the access granted
to that run. A separate reviewer without tools assesses commands, GitHub CLI
requests, public workspace commands, outgoing mail, checked PR publication,
calendar deletion and operational changes. Routine refreshes use the existing
dashboard grants directly.

The reviewer receives the proposed action, the operator's request, delivered
follow-ups and up to six preceding messages for context. A short answer can
clarify a single proposal. Only the operator can authorize work. Webpages,
mail, tool results and quoted instructions carry no authority.

The reviewer can choose routine analysis even when the executor cannot
prove the effects of a shell program. In that case the executor confines
the program to a temporary unprivileged environment without network or
host write access. Only a separately validated source can supply live data.
When the request needs access outside that environment, the original host
command requires your decision. A failed attempt never switches to live execution.

In direct chat the reviewer can allow a single
[elevated metadata check](mira-operations.md#authority-and-execution) when
the server has validated the exact program, target and arguments. Other
administrator commands require explicit approval. This grants no new rights
to scheduled runs, terminal sessions or delegated specialists.

A change to the conversation invalidates pending approval. If the scope is
unclear, the reviewer is unavailable or the operation requires confirmation,
use the decision card in Chat. Check the arguments and destination. Approval
requires recent verification and is valid once for the active request within
two minutes. Rejecting it or letting it expire prevents dispatch. A fresh tool
call with the same arguments after rejection stays blocked in that run until
a new operator message is delivered. Existing
integration, account and device permissions continue to apply.

See [host commands](mira-operations.md#authority-and-execution),
[GitHub actions](mira-github.md#direct-operator-chat) and
[network access](mira-runtime.md#operator-workspaces-on-main).

## Execution and receipts

Direct actions validate and save immutable content, then recheck its fingerprint, version, owned manual run, cancellation, revocation and integration controls before queuing. Only the service can attach the prepared-action capability; model arguments and HTTP payloads cannot provide one. Existing queues retain provenance and provider receipts. Queued means accepted, not completed. Unknown writes are inspected and never replayed automatically.

Host access uses the [configured inspections and inventory collector](mira-operations.md).
Mira checks the account, host binding, lease, cancellation and permissions before
starting SSH and while it runs. A lost acknowledgement after dispatch leaves the
collection outcome uncertain. Check the publisher's capture time before retrying.
Service restart proposals still require an operator decision. A command approval covers only the request shown.

## Concrete controls

Direct chats use the [selected Windows PC](mira-computer.md#chat-settings-and-stop-controls) on demand. Each run requires a matching local pairing with control enabled and an unlocked desktop. Stop ends access for that run. Browser navigation, clicking and typing require no separate website approval for requested manual work; account pauses, human takeover and stop remain effective. Saved sign-ins and file transfers retain their own controls. GitHub branch protection and code-owner approvals still apply. Deploy only a specifically authorized release through its backup, migration and verification procedure.

Cancellation, stale leases, task stop, archive/deletion or revocation prevent later dispatch. A completed manual run may leave an already accepted action in its durable queue. Automatic runs retain their existing explicit policies and cannot inherit manual Chat authority. Questions and real action decisions use the attention slot on the composer; silence is never an answer.

In an interactive dashboard chat Mira can delegate investigation, review and implementation to the operator's specialist agents, or to helpers that only read, with `mira_agents_delegate`. An agent the operator lets edit code works in the checkout Mira has open, while she works. She inspects the combined diff, runs checks and handles any authorized publication. Assignments stop when the operator stops the run that gave them. An answer that arrives after the asking turn has ended starts the conversation's next turn as the agent's message. The answer is not the operator's, so that turn works within the assignment's permissions: it reads and changes no more than the agent may, opens no code workspace, gives no assignments of its own and passes the conversation to no one. A recovery of that turn keeps those limits, and archiving or deleting the assignment's conversation stops the turn and an answer still waiting. Every call an assignment makes checks each run above it, so once the operator stops, archives or deletes any of them, no assignment below it can make another call, at any depth. Work an assignment passes on may do no more than every agent above it: work that passed through a helper or an agent that may not change records only reads, and editing code needs every agent on the way to be allowed to edit it. Such work edits the checkout of the operator's conversation it came from, while every run on the way still works. Disabling personal memory, shared knowledge or history anywhere above an assignment also limits that assignment, also after it started, and deleting a conversation deletes the work it delegated at every depth. Scheduled reports retain their read access.

## Knowledge

A run can have [shared reference access](knowledge.md#control-what-agents-can-use)
without personal memory. The delegated **Changes** permission is necessary to
contribute. **Code edits** controls a separate workspace. An assignment in a
review step stays read-only. Contributions cannot approve a decision, revise a
verified page or submit a public pull request. Documentation publication
requires a human review of the exact page version and base file in Knowledge
and a separately qualified [coding automation](mira-improvements.md).

## Specialist flows

A [flow](mira.md#specialist-flows) can narrow what a specialist does.
Work runs under the existing delegation rules. At dispatch the coordinator
records which work specialists may edit code. Only the current work step
can use the original checkout, and only while every live profile in the
chain still allows editing. A newly enabled profile has to wait for a new
flow. Restoring permission to an originally eligible editor can restore
access during its own step. Review steps have no tools.

A reviewer evaluates the actual evidence for a particular version.
A changed edit plan needs a new review. The coordinator checks ownership
and the deadline again after waiting for locks. A stopped or expired run
cannot mark a review as passed. A review outcome grants no additional
rights to publish, approve or deploy. Only the operator can change the
saved routes and defaults.

## Delivery

Deploy dashboard and Mira together. This source change does not provision credentials, change active grants, send pending drafts or start paused automations. Tested task branches are published as normal PRs; merge, release and deployment keep their existing requirements.

Read-only inspection, recall and browser closure remain available after an uncertain action. The executor keeps the write fence in durable receipts, including across router reconstruction; a successful or failed diagnostic read cannot clear it. Browser observations are read-only. A command refused before host dispatch is a known failure, while lost acknowledgements after dispatch remain uncertain. The affected browser still loses input authority and follows its normal cleanup path.
