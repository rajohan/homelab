# Dependency updates

Dependabot keeps the repository's update conventions: weekly Monday checks in `Europe/Oslo`, dependency labels, scoped Conventional Commit prefixes, and separate groups for major and minor/patch updates. Grouping reduces PR noise; it does not enable automatic merging. Review and merge updates through the normal repository checks.

GitHub Actions are checked at 06:30 in workflows and in the composite actions under `.github/actions`. Updates use the `type: dependencies` and `area: ci` labels and the `ci(deps)` prefix.

Dependabot checks root frontend dependencies at 06:00 on Monday. It opens up to five version-update PRs, with the `type: dependencies` label and the `chore(deps)` prefix. The root `bun.lock` records the exact dependency tree for Linux and Windows. CI installs it with `bun install --frozen-lockfile --ignore-scripts`.

Dependabot checks the root Cargo workspace at 06:15. It checks the development
Compose definition at 06:45, the application, Home Assistant Alloy and browser
proxy Dockerfiles at 07:00, 07:10 and 07:15 respectively, and the PVE exporter's
Python requirements at 07:20. See the [schedule and groups](../.github/dependabot.yml).

The source updater tracks official Bun and Rust releases. The Bun build uses `.bun-version` and `.bun-revision`. The Rust toolchain selected in `rust-toolchain.toml` supplies Cargo, rustfmt and Clippy. Each release pulls the official Rust base image for that toolchain. The build and code-check images receive a newer rustup when that base includes one. A separate Bun installation on a host is maintained from that host's Software inventory.

Both frontend policies live in `bunfig.toml`. Stable Bun formats the source. The linter uses the separately pinned `bun-lint-runtime` npm alias. Dependabot skips this alias, so Homelab checks the official Canary channel for it under Source dependencies. Rust uses rustfmt and Clippy.

Use `bun outdated` to review pinned packages and `bun add --exact <package>@<version>` for selected updates. For React, Lexical and their types, review the group together. Run a frozen install, `bun audit`, `bun run check` and `bun run build` before submitting the lockfile.

Release Please includes `chore(deps)` in the Dependencies changelog section. Ordinary chores remain hidden. GitHub Actions use `ci(deps)`.

`CHANGELOG.md` is generated and maintained by Release Please. It is excluded from formatting so every generated release PR does not require a separate manual formatting commit. Source, configuration and manually maintained documentation remain checked.

## Current audit follow-up

The root override pins `postcss-selector-parser` to 7.2.1 while
`@tailwindcss/typography` still requests vulnerable 6.0.10. This addresses
[GHSA-rj75-hqrm-r3gf](https://github.com/advisories/GHSA-rj75-hqrm-r3gf);
remove the override when typography accepts a fixed parser. The application build checks the override against our actual typography stylesheet.

## Prerelease channels

Audit packages already on alpha, beta or RC channels separately from `latest`. Compare the maintained upstream channel, release notes and publication dates; a commit-suffixed prerelease can sort above a newer official RC in SemVer. Do not move stable dependencies onto experimental channels just to maximize version numbers.

## Native and system dependencies

The Rust worker talks directly to Chromium. The web viewer of the server browser has no dependency of its own. Dependabot covers the terminal's `@xterm/xterm` and `@xterm/addon-fit`. The terminal host uses the Debian `openssh-client` already in the Main image. Windows input retains `@trycua/cua-driver` and its platform libraries. There is no separate browser CLI download or unmanaged installer.
Chromium comes from a Debian package in the Main Dockerfile. The existing release job refreshes that package layer using `PACKAGES_WEEK`; the weekly cache key takes effect when a release is built, rather than scheduling an independent deployment. The development Compose check covers the PostgreSQL image shared by local development and CI. Installed Homelab images update through releases.
Windows build-tool pins are centralized in `package.json` under `config.windows`,
including their checksum, publisher and official update feed. Skill source versions,
revisions and source paths live under `config.skills`. The updater checks all these
entries, the pinned Bun release and Rust toolchain feeds and the moby/profiles release behind the
vendored Docker seccomp profile every hour. The installed companion
continues to use the standard Homelab release updater; no locally installed helper is introduced.

## Source dependency checks

The existing worker scheduler runs `homelab.dependencies` hourly alongside release
checks. Updates shows each manifest pin, upstream version, freshness and unavailable
feeds. The read-only Check updates action uses the same job and permissions. An
individual feed failure stays unknown without hiding successful checks or blocking
Homelab release verification. The snapshot is bound to the exact manifest, so a new
release or rollback cannot show another version's pins as current.

Impeccable and Intent use their official stable GitHub releases. Inno Setup uses its
official GitHub release tags. The WebView2 Runtime uses Microsoft's fixed-version
feed and the SDK uses NuGet. All reads are bounded, and GitHub uses the existing
release credential, cache and backoff.

New source entries in `config.windows` or `config.skills` must include a supported
official update feed; the offline repository check validates this metadata. Skill
source links are generated from the same root revision instead of carrying another
pin in the bundled catalog. Internal Homelab guidance follows this repository, while
Codex's system skills follow the root Codex dependency and generated build manifest.

For a task opened from Updates, `mira_skill_update_plan` resolves the selected
official release tag, verifies the original file contents against its Git tree,
and prepares a compact edit plan against the selected Homelab commit. The same
plan feeds the code checks and PR publication. A mixed batch can include the
other dependencies’ edit plan in this step.

An available source update still needs the appropriate code/content/checksum change,
review and Homelab release. For skills, `cargo xtask skills sync` imports the complete original source trees at the
root pins and updates their content fingerprint. Normal checks reject metadata-only
version/revision bumps or changed original text. See [Mira skills](mira-skills.md).
No remote skill installer or upstream executable runs during discovery. Existing
schedule pauses and installation policies remain separate.
