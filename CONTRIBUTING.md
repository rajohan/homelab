# Contributing to Homelab

Follow [AGENTS.md](AGENTS.md) and the [README](README.md) setup. Code, comments,
documentation and UI are English. Use the pinned Bun build and the root `bun.lock`.

## Keep it small

- Reuse the real app, shared UI and existing workflows. Do not create a second demo app.
- Keep dependencies in the root manifest. Source folders do not need their own manifests.
- Auth remains independently deployable on Edge. Main services share one built image.
- Use the existing Chat approval controls instead of adding another draft workspace.
- Keep shared UI/contracts browser-safe, and preserve existing formatting and lint rules.
- Use synthetic development data; never commit credentials or production records.

Exported functions and public methods need meaningful JSDoc. TypeScript owns types;
document behavior, parameters and return semantics. Each React component has its
own file. Use the shared Rust MCP operations for dashboard data and actions.

## Verify

After a frozen install, run `bun run setup` in your development checkout to install Lefthook. Before commit it checks staged frontend files with Bun. Changes to Rust sources or their configuration trigger the same rustfmt and Clippy commands as CI.

Change shared API types in the Rust operation or transport that owns them. Run `cargo xtask-build contracts` to regenerate the TypeScript declarations and browser validators in `packages/contracts/src/generated`. The commit hook regenerates them from the staged changes. CI checks that they match the Rust sources with `cargo xtask-build contracts --check`.

```sh
bun run check
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --locked
bun run build
```

There is deliberately no automated test suite. Run relevant manual checks for the
changed behavior and state what was actually verified. Do not add test frameworks,
coverage jobs or repeated full verification runs to a small change.

## Review and release

Use a focused branch and a scoped Conventional Commit PR title such as
`fix(dashboard): keep sort controls visible`. Describe the behavior,
validation and relevant rollout implications. Resolve CI and review findings;
never bypass branch protection. The two required Actions checks are `Verify builds and PR title`
(frontend, Rust, Windows package and PR title) and `Verify security scans`. The security
check verifies that GitHub processed each selected CodeQL report for the PR merge commit.
Every PR, including a verified release version bump, must have zero open CodeQL alerts at
every severity. An unavailable or unreadable response fails the check. Ordinary PRs run
JavaScript/TypeScript CodeQL.
PRs run native CodeQL for the affected products. Documentation and frontend-only
changes, including the generated JavaScript HTTP validators, can skip both
native jobs. Server SQL, database baseline signatures and selected configuration
files embedded only by Linux services select Linux. This also applies to the
listed deployment Compose files, including Main's site file. A Windows change
in the same PR still selects Windows. Shared code, build inputs and unclassified
paths select both. Only the release app's verified version bump skips all scans and PR builds.
Code changes merged to `main`, weekly scans and manual runs analyze all platforms.
Editing PR metadata still validates the title. On an ordinary PR an edit
without a base change may reuse the last build gate for that PR and merge SHA.
Missing evidence, a cancelled run or a failed build requires fresh builds.
CodeQL selection is independent. For a PR confined to the documentation paths
listed in CI, the Rust and Windows jobs verify the inputs and finish early.
Formatting, frontend checks, title and security gates still run. Embedded
Markdown, including the Knowledge guides under `docs/` and the agent
instructions, requires the Rust checks. Guide changes alone still skip the
Windows package build. Release tags build and qualify the distributable packages.

Release Please owns version/changelog changes. The release workflow builds the
publishable artifacts directly, without rerunning PR checks or transferring large
images through workflow artifacts. Publication is separate from deployment.
See [releases](docs/releases.md) and [deployment](docs/release-deployment.md).

PRs affecting Windows package inputs compile the installer on a Windows runner.
