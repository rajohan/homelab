# Automatic Homelab improvements

An improvement automation can submit one small repository change through an explicit, per-automation coding permission. The durable server workflow verifies the current source and competing PRs, queues the fixed check on Main, waits for successful results and confirmed sandbox deletion, then queues one draft PR with Mira. The model turn can finish, fail or lose its lease while these accepted steps continue. Explicit cancellation still revokes the workflow. Outcome reports link back to the originating run and the recorded jobs. Durable completion publishes one private dashboard notification in the same transaction, independently of the model-turn notification. Silent delivery, intentional pauses, revoked permission and cancellation remain quiet.

Deployment requires a qualified Main host and dedicated Mira GitHub credentials. Existing automations receive no coding permission automatically.

## Operator workflow

In **Automations**, open the improvement automation's actions and choose **Code permissions**. Review the scope and Main resource use before allowing it. Both qualified integrations must be enabled and current. Granting or renewing permission and enabling a schedule require recent verification. You can revoke permission without a new verification. **Code permissions** alone leaves the schedule and **Automatic work** unchanged. Permission applies only to runs created after the grant.

In **Automations → New automation → Custom**, select **Code changes** for a timed schedule. Task events remain assessments. The Cloudflare trigger requires permission and accepts only the exact changes to the [two Edge range lists](identity-security.md#cloudflare-range-review). The [Approved documentation trigger](knowledge.md#propose-a-documentation-change)
also requires permission. Each request covers one verified release file. The
agent supplies only the current main commit. The service derives the file,
its original digest, replacement text and PR metadata from the approved edit.
An edit or release conflict invalidates approval. Neither event supports **Run now**.

The timed option is also available when editing custom work. Code changes run with repository and task access. They cannot open a maintenance window, consume private mail or access personal memory or Knowledge. Saving creates a paused schedule or preserves an existing schedule's state. Every edit invalidates the previous permission.

**Save and review** opens the permission review. On a paused schedule, **Allow and enable** grants the reviewed scope and enables that revision together. A changed definition, permission or pause rolls both actions back. **Keep paused** leaves the new schedule saved without enabling it. Choosing **Enable** later opens the same review. If permission is still current, **Enable schedule** suffices. To authorize a paused schedule without starting it, use **Code permissions**. Without approval, the timed preset can report a blocker and a Cloudflare event waits for permission.

Policy version 2 covers the whole repository: web, Windows app, backend, shared packages, tests, CI workflows, deployment configuration and documentation. Plans contain at most ten UTF-8 text files. The previous frontend-only grant cannot silently authorize this broader scope; the operator must review the new permission. Each original and replacement is limited to 64 KiB, with a 256 KiB complete edit-plan limit. Existing files require exact original SHA-256 fingerprints; the plan is bound to current main. There is one fixed ten-minute check per submitted run, at most two accepted attempts per rolling 24 hours, and one globally active or unresolved automatic workflow. Failed preflight attempts count. Main runs the fixed check in an isolated container limited to four CPUs and 18 GiB of memory, including up to 10 GiB for temporary files. The grant dialog shows these limits.

The automation inspects tasks, current source, applicable repository instructions and open PRs using passive tools, then calls `mira_improvement_submit`. Submission only means queued. A changed main, incomplete inventory, existing open Mira PR, invalid source, failed check or unconfirmed cleanup prevents publication. PR listings are observations and cannot atomically exclude a competing PR opened after the final check. GitHub publication uses the existing exact-content outbox, fixed repository/account, verified author and committer, and uncertain-write protections. The workflow never merges or deploys.

Improvement runs have a restricted tool surface for repository, task and operational context. Private memory, inbox and unrelated integration tools are denied. The automation kind is captured when the run is queued; later definition edits cannot widen that run's tool access. No GitHub credential is passed to the model or sandbox. Repository content cannot grant new authority or change the fixed command. Other automation kinds and ordinary Chat cannot submit an automatic improvement.

## Specialist review of the checked change

When a schedule uses a flow with review steps, specialists first assess
the proposal. Only the lead can submit the edit plan. After the isolated
check succeeds, every review step runs again without tools on the exact plan,
the Git diff from `changes.txt` and the results from `check-result.json`.
The server checks the base commit and both file digests. A reviewer must
be different from the submitting lead. A preference for another provider
uses the account that submitted the change as the comparison.

An unavailable provider can be replaced by a connected one. A finding,
an inconclusive or malformed decision, or missing evidence stops publication.
Split a change if the complete review request exceeds 192 KiB. A changed
flow or changed edits require a new check and review. This final pass never
creates another coding attempt or bypasses approval for workflow files.

## Untrusted code and CI

A model-generated draft is untrusted executable code. The scheduled policy permits changes to workflows and local actions. For edits under `.github/workflows/` or `.github/actions/`, the checked proposal waits in **Needs your attention** for the operator to review and approve it before GitHub receives the branch or draft PR. Changes to these files can affect CI as soon as a PR opens. Other checked changes use the automatic draft-PR route. PR verification runs formatting, lint, types, migration metadata and builds with a read-only repository token. See the [CodeQL policy](../CONTRIBUTING.md#review-and-release) for PR and full-platform scans. Container publication remains release-only. There is no automated test or coverage pipeline.

Keep this CI boundary when adding automation or new credentials: draft status and a successful sandbox test do not make generated code trusted. Human review and branch protection still control merge and release. See [GitHub's untrusted-code guidance](https://securitylab.github.com/resources/github-actions-preventing-pwn-requests/).

## Pause, changes and recovery

Pause the individual automation, Automatic work, Main code execution or GitHub to revoke the workflow's captured control versions. Re-enabling does not revive old work. Revoking the coding permission, editing the automation, changing the mapped host, cancellation, deletion of the conversation or the one-hour workflow lifetime also stop further steps. Definition/provider changes need a fresh coding grant. Existing frontend-only grants require renewed permission for repository-wide work. Whole-sandbox cleanup continues independently of permission, and an already-issued external request may still finish.

The coordinator and outboxes hold separate durable leases. Restarting the executor resumes recorded local phases without starting a second provider mutation. A failed check is not automatically retried. An uncertain publication remains blocked and is never resent. Open the result from the report or select **Code runs and PRs** in **Jobs → Job history**. Confirm or resolve sandbox cleanup first; an uncertain GitHub result needs a successful **Inspect GitHub** observation within fifteen minutes. Then the automation's Code permissions dialog accepts a review note and **Close reviewed attempt**. This records the operator decision and releases the automatic-work block; it does not change the external outcome, erase the proposal or retry a write. Existing open Mira PRs still block the next attempt.

Queued and active attempts protect their conversations and input files from deletion. Active and unresolved attempts also prevent automation deletion or type changes and conversation deletion, keeping the operator recovery dialog reachable. The generated edit file stays protected across coordinator phases and while an outcome needs review. After completion, conversation deletion scrubs the retained edit payload and message while preserving bounded operational identifiers. Existing automations require explicit grants.

## Validation

Run the shared repository checks and builds for implementation changes. Manually
inspect affected admission, cancellation, cleanup and review flows with a temporary
development database. Live publication and changes to the Main host require separate approval.
