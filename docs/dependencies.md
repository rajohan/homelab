# Dependency updates

Dependabot keeps the update conventions from Mira-Dashboard: weekly Monday checks in `Europe/Oslo`, dependency labels, scoped Conventional Commit prefixes, and separate groups for major and minor/patch updates. Grouping reduces PR noise; it does not enable automatic merging. Review and merge updates through the normal repository checks.

GitHub Actions are checked at 06:30, with at most four open version-update PRs, the `type: dependencies` and `area: ci` labels, and the `ci(deps)` prefix.

Dependabot checks root npm dependencies at 06:00 on Monday. It opens up to five version-update PRs, with the `type: dependencies` label and the `chore(deps)` prefix. The root `package-lock.json` records the exact dependency tree for Linux and Windows. CI installs it with `npm ci --ignore-scripts`.

The Homelab source updater discovers Node LTS releases from the official distribution index. When updating Node, keep `.node-version`, the package manifest's Node/npm pins and the build and check images aligned. Qualify the new checkout and images before changing the Main check image binding. Retained jobs keep their recorded historical policy.

Oxfmt uses the repository's four-space printing style, import ordering and Tailwind sort configuration. Oxlint and its type-aware companion enforce the reviewed rules in `oxlint.config.ts`, including the Tailwind, JSDoc and React effect plugins. Browser and Node sources have separate TypeScript environments.

Use `npm outdated` to review pinned packages. On a feature branch, run `npm install --save-exact <package>@<version>` for the selected update. Keep related React, Lexical and type packages aligned. Verify a clean `npm ci`, run `npm audit`, `npm run check` and `npm run build`, and review the lockfile diff.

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

The Rust worker talks directly to Chromium. Dependabot covers the web viewer, `@novnc/novnc`, and its type declarations in the root manifest. Windows input retains `@trycua/cua-driver` and its platform libraries. There is no separate browser CLI download or unmanaged installer.
Chromium, x11vnc, Xvfb/Openbox, xdotool, scrot and xclip come from Debian packages in the Main Dockerfile. The existing release job refreshes that package layer using `PACKAGES_WEEK`; the weekly cache key takes effect when a release is built, rather than scheduling an independent deployment. Dependabot monitors both
application and proxy base images. Installed images update through Homelab releases.
Windows build-tool pins are centralized in `package.json` under `config.windows`,
including their checksum, publisher and official update feed. Skill source versions,
revisions and source paths live under `config.skills`. The updater checks all these
entries, the pinned Node LTS release and Rust toolchain feeds every hour. Dependabot continues to own npm dependencies,
GitHub Actions and both Dockerfiles. The installed companion
continues to use the standard Homelab release updater; no locally installed helper is introduced.

## Source dependency checks

The existing worker scheduler runs `homelab.dependencies` hourly alongside release
checks. Updates shows each manifest pin, upstream version, freshness and unavailable
feeds. The read-only Check updates action uses the same job and permissions. An
individual feed failure stays unknown without hiding successful checks or blocking
Homelab release verification. The snapshot is bound to the exact manifest, so a new
release or rollback cannot show another version's pins as current.

Impeccable and Intent use their official stable GitHub releases. Inno Setup uses its
official GitHub release tags; WebView2 uses the stable NuGet SDK feed. Node follows the official LTS release index.
All reads
are bounded, and GitHub uses the existing release credential/cache/backoff.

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
review and Homelab release. For skills, `npm run skills:sync` imports the complete original source trees at the
root pins and updates their content fingerprint. Normal checks reject metadata-only
version/revision bumps or changed original text. See [Mira skills](mira-skills.md).
No remote skill installer or upstream executable runs during discovery. Existing
schedule pauses and installation policies remain separate.
