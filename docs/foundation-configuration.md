# Shared configuration and migrations

## Shared theme and tooling

The typed root `tailwind.config.ts` retains reusable primary/accent palettes, loading-dot
keyframes and typography. Both apps load it through Tailwind 4's `@config` directive. Their
source discovery includes shared UI and identity UI, excluding test files. The shared `cn`
helper combines clsx and tailwind-merge. There is no second CSS reset framework.

Bun reads formatting, type-aware lint rules, JSDoc requirements
and import restrictions from `bunfig.toml`. TypeScript checks browser and Node
sources with separate global types. Rspack resolves shared packages from the root
TypeScript aliases and compiles each application's Tailwind entry point.

## PostgreSQL

Auth uses the PostgreSQL schema in `backend/sql/baseline/identity.sql`. The native
`homelab-db` command takes the scoped connection from `DATABASE_URL`.
Run `homelab-db identity init` for an empty database or `homelab-db identity inspect`
to check an existing one. CI initializes and inspects both native baselines in a disposable
PostgreSQL 19 instance with pgvector. For an existing database, follow the
[upgrade prerequisites](operations.md#configuration-and-rollout) and
[identity checks](identity-operations.md#database-and-keys).
