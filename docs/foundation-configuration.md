# Shared configuration and migrations

## Shared theme and tooling

The typed root `tailwind.config.ts` retains reusable primary/accent palettes, loading-dot
keyframes and typography. Both apps load it through Tailwind 4's `@config` directive. Their
source discovery includes shared UI and identity UI, excluding test files. The shared `cn`
helper combines clsx and tailwind-merge. There is no second CSS reset framework.

Oxfmt reads `.oxfmtrc.json`. Oxlint reads the type-aware rules, JSDoc requirements
and import restrictions in `oxlint.config.ts`. TypeScript checks browser and Node
sources with separate global types. Rspack resolves shared packages from the root
TypeScript aliases and compiles each application's Tailwind entry point.

## PostgreSQL

Auth uses the PostgreSQL schema in `backend/sql/baseline/identity.sql`. The native
`homelab-db` command takes the scoped connection from `DATABASE_URL`.
Run `homelab-db identity init` for an empty database or `homelab-db identity inspect`
to check an existing one. CI initializes and inspects both native baselines in a disposable
PostgreSQL 18 instance. The operator performs the first conversion of existing data
during the approved write pause. [Identity operations](identity-operations.md)

## Native tests
