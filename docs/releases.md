# Releases

Release Please updates the product version in the root `package.json`, Cargo workspace,
lockfile and release manifest. CI checks that the release versions agree. The Windows
shells and installer use that version in their executable metadata. The repository's
GitHub App creates the release PR, changelog, tag and GitHub release.

## Delivery flow

1. CI checks the frontend and builds the Rust workspace. It also initializes and
   inspects fresh identity and dashboard databases in PostgreSQL.
2. After review, squash merge with a Conventional Commit title.
3. Release Please proposes the next version. CI compares the release PR with its base
   and reproduces the expected version edits. For both stable and preview versions,
   the release app can skip PR builds and CodeQL scans only for a strict increase
   under the publisher's version rules. The title, merge and open-alert checks still
   run. Any other change gets the usual PR checks.
4. **Publish release packages** builds and qualifies the tagged images, Windows installer
   and Linux archives. It checks both database baselines with the compiled release binary.
5. For the coordinated switch to 2.0, check the [database prerequisites](operations.md#configuration-and-rollout)
   and [deployment and recovery procedure](release-deployment.md) before scheduling
   the write pause. Run the [release checks](#release-checks) on the actual candidate.
6. Once stable 2.0.0 is running and verified, take and protect a new set of
   [PBS recovery points](#protected-recovery-points-after-the-20-rollout).
   Verify the set and exercise recovery before relying on it. Existing
   protected copies require a separate retention decision.

`fix` proposes a patch release and `feat` a minor release. `chore(deps)` publishes
application dependency changes. Ordinary chores and GitHub Actions-only changes do
not independently trigger a release. Never move or reuse a published version tag.

## Release checks

Verify the exact artifacts, schema transition, authorities and return path
for the chosen build. A previous exercise or approval covers only its own
scope. Record which checks were actually completed and repeat affected
checks after changes.

- Compare a new database with upgrades from supported releases. Rehearse
  [restore and rollback](operations.md#restore-rehearsal) with permissions
  and the matching attachments before the write pause. For stable 2.0,
  consolidate the schema and retain the tested upgrade paths.
- Match host tools and exported restart and release authorities to the
  selected build. Check routes, guarded files and recovery after a job.
  Test idle, busy and unknown usage. Verify both the service result and
  every installed version in the [tools job](release-deployment.md#manually-testing-a-pre-release).
- Confirm replacement host enrollment and client network access in isolation.
  Include an independent Auth check with Dashboard offline. Follow the
  [restore checks](host-recovery.md#verify-a-restored-host) for each host.
- On a separately authorized test account, ask for a read-only delegation
  in ordinary language without naming tools. Check the assignment and its
  completion receipt. Test recovery from a blocker.
- Check clean install, upgrade, repair and removal as a normal Windows user.
  Verify tray, startup, pairing, control, both WebView2 AppContainer grants
  and browser handoff to the PC and back. Keep the original device profile
  available for rollback.

Before stable 2.0, walk through Dashboard, Auth and the Windows shell with
the operator using a [disposable build](../README.md#local-walkthrough).
Inventory current pages, sections, dialogs and detail panels. Include data,
empty, loading, long labels, warnings, errors, recovery, permissions and
confirmations. Try 390 × 844, 820 × 1180 and 1440 × 900, intermediate widths
including 573 px, focus return, keyboard navigation and deep links. Record
unavailable states. Keep review galleries, test accounts and tools out of Git.

### Protected recovery points after the 2.0 rollout

Keep the existing protected PBS copies throughout the previews. After stable
2.0.0 is published, deployed and verified, create a new protected baseline
for every active guest and host backup group. Include the DB dump and a matching Main file
snapshot. Record the deployed version, timestamps and PBS verification
results. Restore a sample and check the database and attachment pairing
before treating the new set as the recovery baseline. Review protection
on older copies separately with the operator. Never unprotect them
as a side effect of capturing the new baseline.

## Choosing a preview

Stable is the default. To start a preview or change stages, put a single
`Release-As` trailer in the **squash commit on main**. Keep the blank line and
omit the leading `v`. For example, to start directly at the first release candidate:

```text
chore(release): start the 2.0 release candidates

Release-As: 2.0.0-rc.1
```

Check the proposed release PR before merging it. Only the release PR publishes
the version. Leave it open while testing the previous build.

| Desired next version | How to choose it                                              |
| -------------------- | ------------------------------------------------------------- |
| Next alpha           | Merge a fix during alpha and check that the suffix increments |
| `v2.0.0-beta.1`      | Set the trailer to `2.0.0-beta.1`                             |
| `v2.0.0-rc.1`        | Set the trailer to `2.0.0-rc.1`                               |
| `v2.0.0`             | Set the trailer to `2.0.0` and review the final release PR    |

The [Release Please prerelease strategy](https://github.com/googleapis/release-please/blob/main/src/versioning-strategies/prerelease.ts)
continues an existing suffix. We deliberately omit `prerelease-type` so that
ordinary changes to a stable version stay stable. Use the trailer when changing
the intended base version or stage. A larger version bump can start a different
release line. Never promote an existing preview by editing its GitHub flag.

Use `alpha.N`, `beta.N`, `preview.N` or `rc.N` in that order, skipping any
stages. Start at 1 and use decimal components up to 9999 without leading zeros.
A bare stage and the compact spelling (`rc1`) also work. Keep the same spelling
within a stage. The numeric Windows resource sorts each stage before the next,
with stable last. File names, display versions and installation directories keep
the exact version. A preview must carry the GitHub pre-release flag and passes
the full package checks. Its assets are available on that tag only. Windows
checks for stable builds by default. **Include pre-releases** also checks for
the highest newer preview on that PC. Both channels offer the final release
to a computer running its preview.

## Release images

| Registry package     | Manifest roles                      | Contents                                                              |
| -------------------- | ----------------------------------- | --------------------------------------------------------------------- |
| `auth`               | `auth`                              | Identity UI, Rust Auth service and database CLI                       |
| `dashboard`          | `dashboard`, `mira`, `mira-browser` | Dashboard, worker, Mira, Chromium and the browser and workspace hosts |
| `code-check`         | `code-check`                        | Isolated Main code execution with Rust, Bun and Codex                 |
| `mira-browser-proxy` | `mira-browser-proxy`                | Shared outbound network proxy                                         |

The dashboard image starts `homelab-backend`. Its Compose services select `web`,
`worker`, `mira` or `browser-host` and keep their own permissions and mounts.
The Auth image starts `homelab-auth serve`. Both images include `homelab-db` for
their respective databases. The release also provides the host tools for AMD64 and ARM64.

Images use BuildKit caches, the root Bun lockfile and the pinned Bun runtime.
Distribution packages refresh at least weekly when building a release.
The release workflow also builds the Windows installer in parallel, using the same
application source and managed native SDK.

## Publication and recovery

`container-images.json`, `browser-image.json` and `code-check-image.json` identify
the images by immutable digest. The workflow retains the exact manifest bytes as
evidence for its successful attempt. The updater checks the source revision,
version and corresponding evidence before accepting each artifact.
The Linux publisher also retains `host-manifest-ATTEMPT.json` for 90 days.
It records the exact version and SHA-256 of both Linux archives. For a
[combined preview deployment](release-deployment.md#manually-testing-a-pre-release)
the worker matches both uploaded assets to that build's unexpired evidence.
This manifest is an Actions artifact. The release asset list stays the same.
The publisher supplies the `code-check` manifest and matching workflow
evidence. Check [deployment prerequisites](release-deployment.md) before switching.
Services use immutable digests. An enabled deployment
policy can admit eligible patch or minor releases during its maintenance window.

The publisher reuses an existing version tag only when its image config is identical.
If a rebuild differs, publish a new patch release. Do not replace an immutable tag.
On a retry, the publisher compares existing release manifests and Windows assets
byte for byte and uploads only the missing files.

The existing Release Please App needs Contents/Pull requests write access only.
Secrets remain `RELEASE_PLEASE_APP_CLIENT_ID` and `RELEASE_PLEASE_APP_PRIVATE_KEY`.
Actions uses its scoped token for package publication. No host credential is supplied
to CI. Keep `main` protected with `verify` and the required review policy.

See [Release Please](https://github.com/googleapis/release-please-action),
[dependency updates](dependencies.md) and [deployment](release-deployment.md).

Ordinary pull requests check the inputs to the Windows package. Changes confined
to independent server, deployment or documentation files finish after comparison
with the PR base. Changes affecting the package build the installer and verify its
contents. A weekly default-branch build keeps the Linux release cache warm for tags.

## Publication status

Creating the GitHub release starts publication; it does not make the packages deployable. The release panel shows Publishing until the release workflow finishes, Publication failed for a failed workflow, and Verified release only after the reader validates the immutable packages and matching workflow evidence.

Opening deployment confirmation during publication performs read-only checks every 15 seconds while the dialog is open. Each completed check replaces any older preparation snapshot. No host inspection or deployment is started until the required packages are verified. A failed or incomplete publication stops these checks and links to the release build; transport or job failures retain their recorded explanation. Deployment still requires explicit confirmation of the prepared release.

After a confirmed image push, the publisher tolerates a briefly missing registry manifest with bounded reads (six attempts, 31 seconds of backoff). It never retries the push, ignores authentication failures, or overwrites a conflicting version tag. A failed publication remains unverified until matching packages and workflow evidence exist.
