# Direct manual actions

Manual Chat uses direct tools for the operator's requested work on web and Windows. There is no permission-mode selector and no secondary model reviewer. Each action uses its enabled integration and provisioned account. A proposed Daytona job requires the operator’s approval or an explicit one-job request. A draft-only request does not authorize sending or publication; Mira must ask about genuinely unresolved intent instead of treating website or document content as authority.

## Execution and receipts

Direct actions validate and save immutable content, then recheck its fingerprint, version, owned manual run, cancellation, revocation and integration controls before queuing. Only the service can attach the prepared-action capability; model arguments and HTTP payloads cannot provide one. Existing queues retain provenance and provider receipts. Queued means accepted, not completed. Unknown writes are inspected and never replayed automatically.

Host commands execute directly on explicitly provisioned destinations. The executor limits simultaneous SSH handshakes and waits for the remote shell to signal readiness before sending the command. A failed connection before this point leaves the run available. Loss of acknowledgement after sending still requires reconciliation. Their full proposal is retained while execution is uncertain; successful completion scrubs it. Exact rejected, pending or unresolved uncertain commands cannot be recreated to bypass their existing outcome. After the operator closes a terminal run follow-up, a later manual run may submit newly requested host work; the original receipt remains unchanged and is never replayed. Closure alone does not authorize another operation. The legacy resume tool remains available to consume already saved human approvals once; removing the reviewer does not execute old pending requests.

## Concrete controls

PC access still requires operator selection and local consent. Browser navigation, clicking and typing require no separate website approval for requested manual work; account pauses, human takeover and stop remain effective. Saved sign-ins and file transfers retain their own controls. GitHub branch protection and code-owner approvals still apply. Deploy only a specifically authorized release through its backup, migration and verification procedure.

Cancellation, stale leases, task stop, archive/deletion or revocation prevent later dispatch. A completed manual run may leave an already accepted action in its durable queue. Automatic runs retain their existing explicit policies and cannot inherit manual Chat authority. Questions and real action decisions use the existing cards above the composer; silence is never an answer.

In an interactive dashboard chat Mira can delegate investigation, review and implementation. For parallel implementation she gives each child thread exact file paths in the current Git development worktree on `main`. Each edit checks the original file hash and the assigned checkout revision. Children work directly in that checkout and return their changed paths. The parent inspects the combined diff, runs checks and handles any authorized publication. Assignments end with the run. Scheduled reports retain their read access.

## Delivery

Deploy dashboard and Mira together. This source change does not provision credentials, change active grants, send pending drafts or start paused automations. Tested task branches are published as normal PRs; merge, release and deployment keep their existing requirements.

Read-only inspection, recall and browser closure remain available after an uncertain action. The executor keeps the write fence in durable receipts, including across router reconstruction; a successful or failed diagnostic read cannot clear it. Browser observations are read-only. A command refused before host dispatch is a known failure, while lost acknowledgements after dispatch remain uncertain. The affected browser still loses input authority and follows its normal cleanup path.
