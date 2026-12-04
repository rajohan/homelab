# Shared configuration and migrations

## Shared theme and tooling

The typed root `tailwind.config.ts` retains reusable primary/accent palettes, loading-dot
keyframes and typography. Both apps load it through Tailwind 4's `@config` directive. Their
source discovery includes shared UI and identity UI, excluding test files. The shared `cn`
helper combines clsx and tailwind-merge. There is no second CSS reset framework.

Bun reads the lint and formatting policy from `bunfig.toml`. Browser, server and
Happy DOM test types are checked separately. Boundary rules prevent server internals leaking
into browser/shared packages. Only the disposable integration-style development harness may
compose both app entrypoints; production apps remain independent.

## PostgreSQL

Auth uses the PostgreSQL schema in `backend/sql/baseline/identity.sql`. The native
`homelab-db` command takes the scoped connection from `DATABASE_URL`.
Run `homelab-db identity init` for an empty database or `homelab-db identity inspect`
to check an existing one. CI initializes and inspects both native baselines in a disposable
PostgreSQL 18 instance. The operator performs the first conversion of existing data
during the approved write pause. [Identity operations](identity-operations.md)

## Native tests
