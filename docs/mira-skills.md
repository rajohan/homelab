# Mira skills

Open **Automations → Skills** to inspect the three Homelab guides for tracking
tasks, GitHub and frontend improvement. Mail uses the
[built-in mailbox](mira-agentmail.md). Each guide ships with the application.

## Discovery

Codex discovers the verified SKILL.md files for the current run.
Every run's instructions, on every provider, list the enabled packages the run may
read, with each package's id, title, description and package hash, and point the model
at `mira_skills_read`. A provider without native discovery, such as Claude, gets the
same mentions from Mira. The shared parser in `backend/src/mira/runtime/skills.rs` reads
`$name` in the request and in messages sent while the run works.
It resolves the name in SKILL.md alone or after its package id.
For example, `$homelab-task-tracking` selects the task guide. If two packages
share a name, neither is selected. Each
named SKILL.md comes with the message as its first 24,000 UTF-16 code units, paged as
`mira_skills_read` pages it, with the package hash and next offset to read on. One
message brings at most four files and lists any further skills it names. Unknown names
and packages paused before the run select nothing.

Read the main instructions with `mira_skills_read` using only the skill ID
and package hash. A request for `SKILL.md` also opens the main instructions
unless a file with that name exists at the package root. Resolve references
relative to the current file and use the exact package-relative path and hash.

## Operator controls and access

View opens the original entrypoint and lets the operator inspect every bundled
file using the shared Markdown/code preview. Large files have explicit previous
and next sections; no source is silently shortened or reformatted in storage.

Each package has its own pause reason and optional timed resumption. Every reader
call rechecks the current pause. Native discovery is selected per run; a pause
removes that package from the next run. A pause cannot erase instructions already
loaded in an active model turn. Changing enabled packages or release contents
rotates the provider thread before resuming so a stale native catalog is not reused.
Loading or enabling a package never enables integrations, expands tool access or
approves an external action. Native pinned Codex system-skill verification remains
unchanged. Native roots are process-local and never written into a shared profile;
login and connection checks receive no project skills.

Activation and timed resumption require a fresh executor with the matching catalog
digest bound to its process identity. An old executor after rollback cannot inherit
a newer compatibility receipt. An offline or mismatched executor leaves preview
available but activation disabled. Deploy dashboard and executor from the same
reviewed release. Existing enabled controls remain enabled across a matching update;
new package controls start paused.

## Package and read contract

`apps/mira/src/server/skills/packages.json` is compiled into the application.
Each entry records its original entrypoint, complete text sources, version, separate integration note and repository-context eligibility.
Source links identify where the guidance came from. Read the installed
entrypoint for this release and check the active run's tool catalog for
current grants and capabilities.
A coding specialist can edit the requesting run's checkout when authorized.
Capturing the combined changes, submitting checks and requesting publication
stay with the requesting run. The service checks its authority again on each call.

Packages allow up to 256 files, 2 MiB per file and 8 MiB across the catalog. Only
regular UTF-8 text files are installed. Keys are bounded relative paths with no traversal segments.
The API describes complete file sizes and SHA-256 digests and fingerprints the
original sources together with the separate integration metadata.

For the operator, `mira_skills_list` returns entrypoints, file keys and the
current pause control. A run or external MCP client receives only permitted
package IDs, descriptions, entrypoints and hashes. Paused packages disappear
from both external discovery paths, including their pause reasons.
`mira_skills_read` defaults to the original entrypoint and returns at most
24,000 UTF-16 code units. Follow `nextOffset` until null before treating a
document as fully read; the returned hash always describes the entire file.
Every segment rechecks the exact package hash, owner's pause, original run scope
and lease. Loading remains passive: no filesystem discovery or code execution.

## Verification

Run `cargo xtask skills verify` to validate the catalog, metadata and paths.
The normal build packages the guides as read-only text alongside the pinned
model clients. Native discovery checks the installed files against the compiled
bundle and rejects extra files inside a selected package.
