# Security Policy

## Scope

Homelab includes the web dashboard, Windows client, Mira assistant, background workers and an independent Auth service. Auth handles sign-in, OIDC, ForwardAuth and account security. The dashboard is an OIDC client and hosts self-service account settings. See the [identity security model](https://github.com/rajohan/homelab/blob/main/docs/identity-security.md).

Security reports are welcome for these components, their dependencies, build and release workflows, deployment definitions, and the boundaries between them. This includes Mira's tools and the permissions that govern browser, computer and infrastructure access. Test only in an isolated environment you control. Testing the maintainer's live homelab, accounts or third-party services requires separate permission.

## Reporting a vulnerability

[Report a vulnerability privately through GitHub](https://github.com/rajohan/homelab/security/advisories/new).

If that form is unavailable, contact the repository owner, [@rajohan](https://github.com/rajohan), through an existing private channel or request a private contact method without disclosing the vulnerability. Do not post exploit details, credentials, access tokens, private hostnames, or personal data in public issues or pull requests.

Include the affected commit or release, the relevant configuration without secrets, expected and actual behavior, the security impact, and minimal reproduction steps. Share only the data needed to reproduce the problem.

Do not access other users' data, run destructive tests, or publish a working exploit before coordinating with the maintainer. If a credential has been exposed, revoke it through its provider.

## Supported versions and response

Security maintenance targets the current `main` branch and the [latest published release](https://github.com/rajohan/homelab/releases/latest). Older snapshots are not maintained as separate security branches. Update to a current verified build before assuming an old issue remains unresolved.

This is a small personal project with no guaranteed response or remediation deadline. The maintainer will assess valid reports, coordinate a fix and disclosure when appropriate, and credit the reporter with their consent.

## Contributor requirements

Keep credentials out of Git, browser bundles, test fixtures, logs and CI artifacts. Use synthetic development data. Preserve the separation between Auth, the dashboard and services with permission to act on the homelab. Follow the [deployment procedure](https://github.com/rajohan/homelab/blob/main/docs/release-deployment.md) for changes to live services.
