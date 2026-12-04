# Releases

Release Please updates the product version in the root `package.json`, Cargo workspace,
lockfile and release manifest. CI checks that the release versions agree. The Windows
shells and installer use that version in their executable metadata. The repository's
GitHub App creates the release PR, changelog, tag and GitHub release.

## Delivery flow

1. CI checks the frontend and builds the Rust workspace. It also initializes and
   inspects fresh identity and dashboard databases in PostgreSQL.
2. After review, squash merge with a Conventional Commit title.
3. Release Please proposes the next version. Merge its reviewed release PR when ready.
4. **Container images** runs CI on the release commit and publishes the images,
   Windows package and Linux host archives.
5. For the first production switch to 1.0, follow the operator-approved write pause,
   database adoption and recovery procedure. [First production switch](rust-backend.md#first-production-switch)

`fix` proposes a patch release and `feat` a minor release. `chore(deps)` publishes
application dependency changes. Ordinary chores and GitHub Actions-only changes do
not independently trigger a release. Never move or reuse a published version tag.

## Release images

| Registry package     | Manifest roles                      | Contents                                                              |
| -------------------- | ----------------------------------- | --------------------------------------------------------------------- |
| `auth`               | `auth`                              | Identity UI, Rust Auth service and database CLI                       |
| `dashboard`          | `dashboard`, `mira`, `mira-browser` | Dashboard, worker, Mira, Chromium and the browser and workspace hosts |
| `code-check`         | `daytona-check`                     | Isolated code execution, Rust toolchain, Bun and the Codex runtime    |
| `mira-browser-proxy` | `mira-browser-proxy`                | Shared outbound network proxy                                         |

The dashboard image starts `homelab-backend`. Its Compose services select `web`,
`worker`, `mira` or `browser-host` and keep their own permissions and mounts.
The Auth image starts `homelab-auth serve`. Both images include `homelab-db` for
their respective databases. The release also provides the host tools for AMD64 and ARM64.

Images use BuildKit caches, a frozen root dependency install and the pinned Bun
runtime. Distribution packages refresh at least weekly when building a release.
The release workflow also builds the Windows installer in parallel, using the same
application source and managed native SDK.

## Publication and recovery

`container-images.json`, `browser-image.json` and `daytona-image.json` retain the
existing role format and immutable digest references. The workflow attaches their
exact evidence files and the Windows manifest to its successful attempt. The updater
still requires a complete successful release and matching source/version evidence.
Services use immutable digests. After the first manual switch, an enabled deployment
policy can admit eligible patch or minor releases during its maintenance window.

The publisher reuses an existing version tag only when its image config is identical.
If a rebuild differs, publish a new patch release. Do not replace an immutable tag.
Windows assets use the same immutable-byte rule.

The existing Release Please App needs Contents/Pull requests write access only.
Secrets remain `RELEASE_PLEASE_APP_CLIENT_ID` and `RELEASE_PLEASE_APP_PRIVATE_KEY`.
Actions uses its scoped token for package publication. No host credential is supplied
to CI. Keep `main` protected with `verify` and the required review policy.

See [Release Please](https://github.com/googleapis/release-please-action),
[dependency updates](dependencies.md) and [deployment](release-deployment.md).

Every pull request must pass the Windows package build. A Windows runner compiles
the package and installer without installing or launching them.

## Publication status

Creating the GitHub release starts publication; it does not make the packages deployable. The release panel shows Publishing until the release workflow finishes, Publication failed for a failed workflow, and Verified release only after the reader validates the immutable packages and matching workflow evidence.

Opening deployment confirmation during publication performs read-only checks every 15 seconds while the dialog is open. Each completed check replaces any older preparation snapshot. No host inspection or deployment is started until the required packages are verified. A failed or incomplete publication stops these checks and links to the release build; transport or job failures retain their recorded explanation. Deployment still requires explicit confirmation of the prepared release.

After a confirmed image push, the publisher tolerates a briefly missing registry manifest with bounded reads (six attempts, 31 seconds of backoff). It never retries the push, ignores authentication failures, or overwrites a conflicting version tag. A failed publication remains unverified until matching packages and workflow evidence exist.
