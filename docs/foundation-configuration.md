# Shared configuration and migrations

## Shared theme and tooling

Shared [surface colors](../packages/ui/src/styles/surfaces.css) and
[theme variables](../packages/ui/src/styles/base.css) apply to both apps.
The root `tailwind.config.ts` defines the loading dots. Only the dashboard
imports Markdown typography, editor styles and syntax highlighting. The
shared `cn` helper uses tailwind-merge for conditional classes and conflicts.

Each app declares its Tailwind sources. When adding shared controls to Auth,
check the exclusions in [its stylesheet](../apps/auth/src/styles.css) against
the sign-in pages. Keep the UI and identity index modules as re-exports.
They are marked side-effect free to avoid pulling unused components into
other applications. Register code languages in the editor module that needs them.

The [CSS minimizer](https://rspack.rs/plugins/lightning-css-minimizer-rspack-plugin)
uses [Tailwind 4's browser targets](https://tailwindcss.com/docs/compatibility).
Check new browser features separately. CSS compilation alone cannot verify
support for browser APIs or the embedded WebView.

Bun reads formatting, type-aware lint rules, JSDoc requirements
and import restrictions from `bunfig.toml`. TypeScript checks browser and Node
sources with separate global types. Rspack resolves shared packages from the root
TypeScript aliases and compiles each application's Tailwind entry point.

The [browser build](../rspack.config.ts) fails on Rspack warnings and size
overruns. Check the emitted files before compression. Dashboard allows
900 KiB per file and 1,700 KiB for the initial scripts and styles together.
The embedded Windows views load a single script and allow 360 KiB per file.
The local-only preview has a separate 5 MiB budget for all examples and
both apps' styles together. Other limits use the pinned compiler defaults.
Compare both the initial download and the files fetched on navigation
before changing these limits.

## PostgreSQL

Auth uses the PostgreSQL schema in `backend/sql/baseline/identity.sql`. The native
`homelab-db` command takes the scoped connection from `DATABASE_URL`.
Run `homelab-db identity init` for an empty database or `homelab-db identity inspect`
to check an existing one. CI initializes and inspects both native baselines in a disposable
PostgreSQL 19 instance with pgvector. For an existing database, follow the
[upgrade prerequisites](operations.md#configuration-and-rollout) and
[identity checks](identity-operations.md#database-and-keys).
