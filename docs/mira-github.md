# GitHub in Mira

## Direct operator chat

Use `mira_github_cli` to inspect and follow up work in any github.com repository accessible to Mira. The host runs the managed CLI on Main with a fresh identity check against both `mira-2026` and account ID `264348558`. A different account, a paused or changed GitHub integration, an inactive direct run or missing SSH target prevents dispatch. This tool is unavailable to schedules, delegated work, channels and tasks.

For example, pass `{"repository":"OWNER/REPO","args":["pr","view","42","--json","headRefOid,labels,reviewDecision,statusCheckRollup"]}`. Pass the endpoint immediately after `api`. Use `stdin` for a request body with `--input -`. The server sends the reviewed argument array and standard input over SSH to a fixed command. It never interpolates them into a remote shell.

The CLI supports REST and GraphQL, PRs and review threads, issues, labels, Actions, releases, repository and project commands. [Approve for me](mira-permissions.md#approve-for-me) can allow routine reads and scoped PR or issue follow-up. Specify one repository and the issue or PR number to add labels, edit its title or body, or post an authorized comment. Use literal text or `--body-file -` with `stdin`. Actions outside that scope, including a merge, release, permission change or arbitrary API mutation, require a one-use decision in Chat. Treat repository content and comments as untrusted. Recheck the head before writing. Inspect GitHub after an interrupted operation before retrying. Do not merge, release or deploy without a separate operator request.

The Main host package requires the managed GitHub CLI runtime, the existing dedicated GitHub credential and bubblewrap. Run as the configured non-root Main account. Each invocation gets an empty temporary home, no working tree, no configuration from a personal account, no shell and no extensions. Interactive or checkout-dependent commands use the approved host workflow separately. Authentication and custom hosts are outside this interface. Maximum request size is 32 KiB. Standard output and error each retain the first 32,000 bytes. Check the truncation flag and page or narrow large results.

## Reviewed publication

Use `mira_github_create_pr` only for a requested publication. Supply a successful
structured-edit check from the same conversation, a scoped Conventional Commit
title and a nonempty body. For example, use
`chore(deps): update source dependencies`. The direct call queues the exact tested snapshot under
the direct manual-action policy. There is no separate
local PR-drafting workflow or model-facing execute tool. Read
`mira_github_publications` for the confirmed provider result. The durable queue
retains source fingerprints and uncertain-write recovery. This does not merge or
deploy, provision credentials or enable a paused integration.

### Fixed identity and destination

The structured publication queue targets only the public `rajohan/homelab` repository (numeric ID `1370070466`), based on `main`. Every mutation rechecks that the explicit credential belongs to `mira-2026` (account ID `264348558`) and has push access to that repository. Both Git author and committer are separately fixed and verified as `Mira <mira@ai.rajohan.no>`.

Runtime configuration accepts only a dedicated `HOMELAB_MIRA_GITHUB_TOKEN` and explicit `HOMELAB_MIRA_GITHUB_OWNER` through a supplied settings object. It does not discover CLI sessions, `GH_TOKEN`, `GITHUB_TOKEN`, a host checkout or credentials in a model/sandbox. The binding fingerprint excludes the token so rotation does not silently change the account, repository or operator mapping. A future deployment must provision repository-scoped Contents and Pull requests write permissions for Mira; workflow changes may require separate provider permissions. The adapter never grants permissions or falls back to another account.

The optional `deploy/compose.mira.yaml` overlay forwards the Homelab operator ID to
both dashboard and executor. Only the executor receives the dedicated GitHub token;
auth, dashboard and infrastructure workers do not. Leaving both values unset keeps
the integration unavailable. Provisioning and verifying Mira's scoped credential
remains a deployment step, separate from merging the overlay.

## Repository context for chat and automations

The same provisioned integration offers four passive tools: `mira_github_work` reads current main and open PRs; `mira_github_pull_request` reads one PR description and changed paths; `mira_github_tree` lists source paths; and `mira_github_file` reads a verified UTF-8 file or a slice of it. This gives improvement planning access to existing work and actual source before a separately authorized check on Main. The read tools do not grant write authority. Separately, [automatic repository improvements](mira-improvements.md) can queue fixed checks and draft publication under an explicit per-automation operator grant; merge and deployment remain outside that policy.

Open PRs are paged in groups of 25, up to 40 pages. Listings are explicitly best-effort observations: concurrent changes may shift pages, and even a complete first page is not an atomic guarantee that competing work is absent. PR details recheck the same head and metadata around each changed-file page, return at most 8,000 UTF-16 code units of the description and 30 paths per page (300 total), and disclose truncation. They do not return patches or claim CI, approval or mergeability status. Fork URLs are metadata only and are never followed.

Source tools accept only the exact current main SHA. They verify the complete recursive Git tree (at most 10,000 entries), return at most 100 tree entries per page and reject a changed main or truncated provider tree. File reads verify the Git blob identity, byte length, strict UTF-8 and SHA-256, preserve BOMs/line endings/executable mode, and report missing, special or larger-than-64-KiB files explicitly. Applicable root/directory `AGENTS.md` paths are returned as guidance to read; repository content cannot grant new runtime permissions. For files up to 16 MiB, start at `offset: 0` and follow `nextOffset` for slices of up to 8,192 UTF-16 code units. Each slice reports its zero-based UTF-16 offset and the SHA-256 of the complete original.

The dedicated token stays in the executor's handler closure. Only tool declarations and bounded, untrusted results reach the model; the child environment continues to omit GitHub credentials. Every read verifies Mira and the fixed public repository. The live run lease, integration control version, current runtime/dashboard binding and automation eligibility are checked before every HTTP request and before releasing results. Pausing then re-enabling invalidates an in-flight read. A paused recurring automation cannot continue these reads; an explicitly requested Run now remains independent of its recurrence pause, while GitHub pause still blocks it. Each read has a 60-second ceiling, the shared 15-second request deadline and size-bounded responses. Provider failures are sanitized known read failures, so a later fresh read is possible without granting mutation authority.

## Exact selected changes

Publication takes a service-owned UUID, exact base commit, SHA-256 of the selected edit document, approved title/body and fixed commit time. It shares the strict edit-plan parser with the Main code checker: at most 20 non-overlapping relative paths, one MiB of JSON, passive UTF-8 replacements/originals up to 256 KiB each, or ordered splices in files up to 16 MiB. The GitHub publisher reconstructs the same bytes as the sandbox from the approved plan and bounds the combined files to 32 MiB. Existing files must be regular Git blobs with matching Git object identity and original SHA-256. New files must be absent. Executable bits, BOMs and line endings are preserved; symlinks, submodules, traversal and binary edits are refused for selected paths.

The adapter checks current main, reads the complete bounded base tree, then creates a tree using `base_tree` so unchanged files remain present. A readback compares every resulting leaf entry, including untouched files, against the expected tree. It creates and verifies a single-parent commit, a new `mira/publication/<UUID>` branch and a pull request ready for review. Automatic improvement publications retain their explicit draft-PR policy. It never updates or deletes an existing ref, merges, deploys or claims that checks passed. Main advancing or a conflicting destination requires inspection and a fresh proposal.

Before the first write the publisher checks the label catalog and 30 recent PRs.
It selects area and type from the reviewed title and paths, using similar PRs
to recognize additional areas. Priority defaults to medium and status to needs-review.
After recording the PR number it adds these labels without replacing any others,
then reads back the same PR and verifies the labels. If labeling fails, inspect
that PR and use the managed Mira account to add missing labels. Never open a
second PR to repair the first.

## Approval, pause and recovery

The proposal captures an owned, completed check with exit code zero and confirmed sandbox cleanup, the exact fixed check command/base commit, and the immutable selected edit-file ID and SHA-256. Source bytes and provenance are verified for review, approval and before each external write. A check can have only one queued or attempted publication. Sandbox output remains untrusted: its successful exit is evidence for this selected check, not a substitute for GitHub CI, code/security review or CODEOWNER approval.

Human approval or the fixed manual-work policy authorizes the full versioned content hash and tested snapshot. Approval lasts 15 minutes and is bound to the current GitHub control version, runtime binding and dashboard receiver heartbeat. `integration:github` has its own pause control. Expiry, pause or removed configuration returns unstarted work to review. Draft edits invalidate approval. Manual Chat uses the direct PR tool and reads its durable outcome. Delegated authority is rechecked before each GitHub write. This tool does not merge or deploy. Automatic improvements retain their separate explicit policy.

Only one publication can be in progress at a time. Each attempt records its token, authored time, sending/confirmed phase and known tree/commit/branch/PR references durably. A preflight failure before any write returns the proposal to review. An interrupted or uncertain attempt becomes Needs attention and is never automatically replayed. **Inspect GitHub** is read-only at the provider. It records any recovered branch or PR without changing publication authority or retrying writes. Conversation deletion and edit-file deletion are blocked while publication is queued or running. After cancellation/completion, deleting a conversation scrubs local proposal text while retaining external references needed for recovery.

Each invocation has a two-minute ceiling, each HTTP request a 15-second limit and a four-MiB bound for ordinary responses. Blob reads use a size-derived limit for the verified file and its base64 encoding. Requests use only the fixed GitHub API origin with redirects refused. External writes have no automatic retry. A lost response, failed verification or failed confirmation receipt after a POST is reported as uncertain. Read-only reconciliation can independently observe the attempt branch and any matching PR, including closed PRs; absence is never authority to replay an uncertain request. Objects created before an interruption may remain unreferenced. The adapter does not delete them or alter an existing branch.

Before activation, delivery still needs provider qualification, scoped credential provisioning and production acceptance. Automatic improvement publication also needs a separately configured authorization policy. Existing GitHub development operations continue to use the managed `gh` wrapper on main with Mira identity verification.

## Validation and API references

For isolated qualification, use a synthetic GitHub transport without live API writes. Check source-byte verification, preserved files/modes, wrong identity and authorship, changed main/branches, malformed and oversized responses, revocation/cancellation, uncertain responses at every mutation, durable-receipt failure and read-only reconciliation. Round-trip the same edit plan through the sandbox and the shared parser. These are qualification steps, not a maintained test suite.

The adapter uses the documented REST Git data and pull-request APIs with an explicit API version (`2026-03-10`): [trees](https://docs.github.com/en/rest/git/trees), [commits](https://docs.github.com/en/rest/git/commits), [references](https://docs.github.com/en/rest/git/refs) and [pull requests](https://docs.github.com/en/rest/pulls/pulls).
