# Mira skills

Open **Automations → Skills** to see the release-owned packages. Impeccable and
Intent contain the complete original upstream skill trees at the root-manifest
revisions. Their instructions, references, agent definitions, templates, helper
script sources, licenses and attribution are preserved as exact UTF-8 bytes with
their original repository-relative paths. The other packages contain
Homelab's integration guidance with standard
SKILL.md name/description frontmatter. All packages reach every provider the
same way: Codex installs and discovers them natively, and Mira gives any other provider
the same packages from the compiled release. There is no parallel skill engine.

## Original sources and Mira integration

The upstream entrypoints are
`.agents/skills/impeccable/SKILL.md` and
`skills/intent/SKILL.md`.
There are no replacement summaries of their workflows. Intent includes all 18
skills, their references and its six agent definitions. Impeccable includes all
files in its official agent skill directory, including init, critique, audit and
the accompanying references.

Homelab entrypoints live at `skills/<package-id>/SKILL.md` and are named
`homelab-<package-id>` in native discovery. The normal Mira build installs all skill trees beside the packaged
Codex executable at `runtime/skills/<package-id>/`, preserving their original
relative paths. On each work run, the executor verifies the installed files against
the compiled release and registers only the owner's enabled packages through
Codex's process-local `skills/extraRoots/set`. Native `skills/list` must discover
exactly the expected original names, paths and scopes, alongside the pinned Codex
system skills. Missing, modified, extra and linked entries are rejected.

Codex sees the original skills in its normal skill catalog and can select them for
matching work. Explicit mentions such as `$impeccable critique`, `$intent:intent`
and `$intent:evaluate` are sent as native skill inputs on turns and steering.
`$intent` opens the Intent entrypoint, and `$impeccable:impeccable` is also
recognized when pasting the design skill mention from Codex.
Unknown names or packages paused before the run do not select a native skill. The original entrypoint is
injected by Codex; no shortened replacement is substituted. Use the original
workflow, references and verification steps.

Every run's instructions, on every provider, list the enabled packages the run may
read, with each package's id, title, description and package hash, and point the model
at `mira_skills_read`. A provider without native discovery, such as Claude, gets the
same mentions from Mira. The shared parser in `backend/src/mira/runtime/skills.rs` reads
`$name` in the request and in messages sent while the run works, with the same `$intent`
and `$impeccable:impeccable` aliases. It resolves a skill by the name its SKILL.md front
matter gives it, alone or after its package id, so `$impeccable`, `$intent:evaluate`
and `$homelab-task-tracking` all work; a name two packages share selects neither. Each
named SKILL.md comes with the message as its first 24,000 UTF-16 code units, paged as
`mira_skills_read` pages it, with the package hash and next offset to read on. One
message brings at most four files and lists any further skills it names. Unknown names
and packages paused before the run select nothing.

A separate host integration note maps native paths to `mira_skills_read` for
referenced files. Resolve references relative to the current file, remove its
package root and use the exact repository-relative key and package hash.
The empty workspace and private credential profile stay separate;
installation does not enable unrestricted shell access.

The release also installs Impeccable's original executable launcher and its native
engine at `scripts/bin/<os>-<arch>/impeccable`, the upstream documented sibling
location. The engine version and SHA-256 come from the unchanged upstream
`VERSION` and `engine-checksums.txt`, covered by the root manifest source pin.
Builds download only that artifact and fail on a missing pin, oversized response
or digest mismatch. Native discovery rechecks the installed engine. The existing
updater refreshes these pins with the skill source; there is no separate manual
engine update step or first-use installer.

Bundled helper scripts do not run in this version, on any provider: reading a skill
runs nothing. A skill installation is not a project checkout; running a helper later
means copying its package into the guest workspace. Helpers do not gain credentials,
host access or browser permission from installation. Optional hooks, agents and live
overlays retain their original separate setup and tool requirements. The manual Codex
installation is supported upstream; this build does not run a remote npm installer.
Where a skill relies on a helper, use the original documented fallback and report it.

Existing confirmed project context can be reused. Follow the relevant original
workflow, including its required artifacts and checks, without making the operator
repeat known facts or inventing missing inputs.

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
login and connection checks receive no upstream skills.

Activation and timed resumption require a fresh executor with the matching catalog
digest bound to its process identity. An old executor after rollback cannot inherit
a newer compatibility receipt. An offline or mismatched executor leaves preview
available but activation disabled. Deploy dashboard and executor from the same
reviewed release. Existing enabled controls remain enabled across a matching update;
new package controls start paused.

## Package and read contract

`apps/mira/src/server/skills/packages.json` is compiled into the application.
Each entry records its original entrypoint, complete text sources, version and
revision when pinned, separate integration note and repository-context eligibility.
Historical source links identify where the guidance came from. The installed
entrypoint contains the instructions for this release.

The operator catalog no longer carries static lists of tool names or integration
switches. The active run's tool catalog reflects current grants and capabilities.
A coding specialist can edit the requesting run's checkout when authorized.
Capturing the combined changes, submitting checks and requesting publication
stay with the requesting run. The service checks its authority again on each call.

The root `package.json` under `config.skills` owns upstream version, exact
commit, official update feed, complete directory/file selection and source-content
fingerprint. It is the only dependency manifest. Runtime and the normal repository
check reject a bundle whose version, revision, entrypoint or original-content hash
does not match these pins.

Packages allow up to 256 files, 2 MiB per file and 8 MiB across the catalog. Only
regular losslessly decoded UTF-8 files are synchronized; symlinks and submodules
are unsupported. Keys are bounded relative paths with no traversal segments.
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

## Updates and verification

The existing hourly `homelab.dependencies` job discovers new official upstream
releases and shows current/available/unknown status on Updates. Its snapshot is
bound to the exact root manifest. Discovery does not silently install a release.

To incorporate an upstream release, update its root version and immutable revision,
then run `cargo xtask skills sync`. The command fetches only those explicit Git commits,
reads every file in the configured selections without checking out or executing
upstream code, and regenerates the bundle and its root content fingerprint.
It preserves original paths and bytes, including CRLF/BOM when present. Temporary
Git source directories are cleaned on success or failure. Review the original
content changes and separate integration notes together.

Run `bun run check`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `bun run build`.
The existing check validates bundle bounds and content/pin consistency offline;
it does not depend on GitHub availability. Qualification should also compare the
generated files with the pinned upstream objects and reassemble paged reads. Native qualification uses a credential-free temporary
profile to verify discovery, thread setup, pause selection and rejection of altered
files; actual model work is verified separately after deployment.
There is no separate automated test suite or remote installer.

## Impeccable Live in development

The existing disposable development server supports `cargo xtask dev --live`.
This opt-in allows only `http://localhost:8400` in the dashboard's script and
connection CSP, and keeps the applications on loopback. Ordinary dev
and production keep their existing policy. No production identity or database is
used. The committed `.impeccable/live/config.json` targets the real dashboard HTML
shell; helper tokens, journals and sessions are ignored by Git.

Build Mira normally (`cargo xtask-build build mira`) to install the original pinned helper.
From the repository root, follow the installed Impeccable `live` skill:

```sh
apps/mira/dist/runtime/skills/impeccable/.agents/skills/impeccable/scripts/impeccable live --allow-missing-context --dev-url --auto-config --target apps/dashboard/src/index.html
```

Start `cargo xtask dev --live` if the boot reports no running application, then repeat
the boot as upstream directs. The app URL is `http://localhost:3100`, not the helper
URL. For Main, use the configured browser bridge with
`cargo xtask dev --live --browser-host=<outbound-Docker-bridge-gateway>` and
`HOMELAB_MIRA_BROWSER_DEV_HOST` on the connected browser proxy. This exposes only
3100, 3101 and 8400 on that private bridge for the lifetime of the dev process.
See `docs/mira-browser.md` for provisioning. An SSH tunnel remains optional for
a browser on another PC. Sign in with the [disposable development account](../README.md#develop). The helper
must report port 8400; resolve a port conflict before opening the overlay rather
than broadening the CSP.

Keep the agent turn active and service the original foreground `live-poll` command.
The browser toolbar alone is not an active agent. After accepting or discarding,
follow upstream source cleanup and verification. On exit, run the original
`live-server stop` and stop the dev process this session started. Check that the
HTML injection was removed before committing or building production. Do not leave
a helper or temporary database running after the session. Live is a development
session, not a permanently enabled overlay on the deployed dashboard.
