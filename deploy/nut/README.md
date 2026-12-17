# Patched NUT packages for Sentinel and PVE

Sentinel's APC Back-UPS BX950MI needs one `shutdown.return` mapping that NUT 2.8.5
does not contain. Sentinel therefore runs `nut`, `nut-client`, `nut-server`,
`libnutscan4` and `libupsclient7` as `2.8.5-1+local.bxmi1`, built from the signed
upstream release and Debian's packaging with one patch.

- The patch and the maintenance notes are Sentinel host files:
  [`backend/host/files/all/etc/nut/local-build/`](../../backend/host/files/all/etc/nut/local-build/).
  Read the notes before changing anything here.
- [`build.sh`](build.sh) is the build recipe. It verifies both signatures and the
  pinned digests before building.

Build separately for each architecture in a disposable Debian 13 container.
From the repository root use arm64 for Sentinel and substitute linux/amd64 for
PVE. Use a fresh output directory for each build.

```sh
out=$(mktemp -d)
docker run --rm --platform linux/arm64     -v "$PWD/deploy/nut/build.sh:/build.sh:ro"     -v "$PWD/backend/host/files/all/etc/nut/local-build/apc-bxmi-shutdown-return-2.8.5.patch:/nut.patch:ro"     -v "$out:/out"     debian:13 sh /build.sh /nut.patch /out
```

The build requires an empty output directory, checks that it ends up with
five package archives and prints their digests. Verify them after transfer.
On Sentinel install all five with `apt-get install ./*.deb`, run the checks
in the maintenance notes and delete the archives afterwards.

PVE uses the same sources for the updated monitor. It runs no local UPS
driver. Keep `MODE=netclient` and the existing private configuration.
Use the amd64 build of `nut-client`, `nut-server`, `libnutscan4` and
`libupsclient7` only. Debian's installed server requires a matching client
even when the server is inactive. Omit the optional `nut` metapackage.
Simulate the install first and reject removals or unrelated changes. Keep
the existing versions available for rollback. Check the [shutdown
order](../../docs/maintenance.md#ups-shutdown-order) and the APT pin after
installation. Remove temporary archives after verification.

Debian removes a source package from its pool when a newer one is uploaded. If the
download fails, set `NUT_SOURCE_URL` to the matching
`https://snapshot.debian.org/archive/debian/<timestamp>/pool/main/n/nut` directory;
the digests and signatures are checked the same way.
