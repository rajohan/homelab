# Homelab

[![Pull request checks](https://github.com/rajohan/homelab/actions/workflows/ci.yml/badge.svg?event=pull_request)](https://github.com/rajohan/homelab/actions/workflows/ci.yml?query=event%3Apull_request)
[![CodeQL on main](https://github.com/rajohan/homelab/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/rajohan/homelab/actions/workflows/codeql.yml?query=branch%3Amain)
[![Latest release](https://img.shields.io/github/v/release/rajohan/homelab)](https://github.com/rajohan/homelab/releases/latest)
[![Bun](https://img.shields.io/badge/toolchain-Bun-14151a?logo=bun)](.bun-version)
[![License](https://img.shields.io/github/license/rajohan/homelab)](LICENSE)

A home infrastructure dashboard, independent Auth service and Mira assistant.
The web app and Windows client share the same React UI and server workflows.

See [architecture](docs/architecture.md) for operating principles,
[host recovery](docs/host-recovery.md) for rebuilding a machine and
[releases](docs/releases.md#release-checks) for the checks before a rollout.

## Develop

Install the Bun build pinned in `.bun-version` and `.bun-revision`. From the
repository root, run

```sh
bun install --frozen-lockfile --ignore-scripts
bun run setup
bun run dev
```

`bun run setup` installs the Git hooks that check formatting, lint and contracts at
commit. A checkout without hooks also gets them from its first `bun run dev`, `check`,
`lint` or `build`.

Open `http://localhost:3100`. Sign in as **developer** with
**Development-only-password-123!**. For the temporary authenticator, run
`bun run dev --code`. The preview starts a disposable PostgreSQL container with Docker. To use local PostgreSQL binaries, pass `bun run dev --postgres-bin=<absolute-bin-directory>`.
The Rust launcher (`cargo xtask dev`) builds the services with the repository toolchain and serves the existing Auth and dashboard interfaces.
Restart the preview after editing either application. Rspack reuses the dashboard build cache between runs.
Ctrl+C stops the processes and removes the temporary database.
No production credentials or data are needed, and there are no mock service APIs.
The disposable dashboard includes example tasks and five fictional update sources.
Preview A is current, B has an unknown version, C has an update, D has a security
update and E has no report. The preview defines no installation targets for them.
Use the [local walkthrough](#local-walkthrough) to check these examples.

When developing on Main, forward both application ports:

```sh
ssh -N -L localhost:3100:127.0.0.1:3100 -L localhost:3101:127.0.0.1:3101 main
```

For an already configured development database, `bun run dev:services`
starts the Rust identity service and the dashboard. Pass `auth`, `dashboard`,
`mira` or `worker` to select services. Configuration is described in
[identity operations](docs/identity-operations.md).

## Local walkthrough

Use only the disposable development account above. Restart with a fresh
cluster if the examples have aged out.

1. Follow a blocked task from Overview. Move a sample card to Done by drag
   and drop, inspect Progress and test the equivalent keyboard action.
2. Inspect agents, delegated permissions and model defaults in Settings.
   Check schedule details, recent runs and full history. Leave test schedules paused.
3. Inspect the five example inventories in Updates. Check their status and
   batch exclusions. Verify the results in Jobs. Change viewport size and
   check that the section and sort survive.
4. Follow a file back to its message in Chat. Switch among attachments,
   navigate a wide diff with the keyboard and inspect the example report.
5. For an external MCP check, set `HOMELAB_PREVIEW_MCP_TOKEN_FILE` to a new
   absolute path in a private directory before starting the preview. Read a
   synthetic task or event through the machine account, edit it in the UI
   and check the same ID. An empty sibling file with the suffix `.stop`
   shuts down this preview and removes its token and temporary database.

## Component preview

For a local component preview, run `bun run preview` and open the printed
loopback URL. Choose a component, a single state or **All states**, and a
viewport size. Turn off **Fit** to inspect full-size pixels. **Reset**
remounts the selected example. Stop the preview with Ctrl+C.

Add named JSX examples to [examples.tsx](xtask/preview/examples.tsx) and
restart the command. Import the real component and pass synthetic props.
Keep one-off examples local. The preview has no API or database and is
separate from the deployed bundles. Use `bun run dev` for live interactions.

## Check and build

```sh
bun run check
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --locked
bun run build
```

`check` uses the existing formatting, lint and TypeScript rules. There is no
automated test suite or coverage pipeline. Review behavior manually where needed,
particularly when changing authentication, external actions or deployment.

The root `package.json` and `bun.lock` own all JavaScript dependencies. Shared
source directories use TypeScript aliases; they are not separately installed packages.

```text
apps/auth/          Identity UI, sign-in and sign-out presentation
backend/auth/       Rust identity API, OIDC issuer and ForwardAuth
backend/database/   Native database initialization and conversion
apps/dashboard/     Dashboard frontend and typed MCP client
backend/src/        Dashboard MCP, events, workers and Mira executor
backend/computer/   PC pairing, presence and update client
backend/windows/    Windows app, WebView2 host and screen access
apps/mira/          Mira runtime configuration and bundled skills
packages/           Shared UI, types, browser contracts and frontend lint rules
xtask/              Rust commands for development, checks, builds and packaging
deploy/             Container definitions and deployment configuration
```

## Release and deployment

PRs run formatting, lint, types, native PostgreSQL baseline checks and application builds.
Release Please manages the version and changelog. The release workflow builds
four images, the Windows installer and Linux host tools. Dashboard, worker,
Mira and the browser host share the `dashboard` image with separate permissions
and configuration. Auth, the network proxy and the isolated code guest each
have their own image.

Release publication does not deploy. Use the existing backup, migration and health
verification procedure. See [releases](docs/releases.md),
[deployment](docs/release-deployment.md) and [dependencies](docs/dependencies.md).

See [contributing](CONTRIBUTING.md), [architecture](docs/architecture.md),
[security](SECURITY.md), [Mira](docs/mira.md), [Knowledge](docs/knowledge.md),
[operations](docs/operations.md),
[application controls](docs/applications.md) and the [operator terminal](docs/terminal.md).

English code, documentation and UI. Developed with AI assistance. MIT licensed.

Every pull request runs the required Windows package check. Changes confined
to independent server, deployment or documentation files finish after comparison
with the PR base. Other changes build the installer and verify the extracted
package and native driver. Stable releases always build and qualify their own assets.
