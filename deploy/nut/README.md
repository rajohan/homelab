# Patched NUT packages for Sentinel

Sentinel's APC Back-UPS BX950MI needs one `shutdown.return` mapping that NUT 2.8.5
does not contain. Sentinel therefore runs `nut`, `nut-client`, `nut-server`,
`libnutscan4` and `libupsclient7` as `2.8.5-1+local.bxmi1`, built from the signed
upstream release and Debian's packaging with one patch.

- The patch and the maintenance notes are Sentinel host files:
  [`backend/host/files/all/etc/nut/local-build/`](../../backend/host/files/all/etc/nut/local-build/).
  Read the notes before changing anything here.
- [`build.sh`](build.sh) is the build recipe. It verifies both signatures and the
  pinned digests before building.

Build in a disposable Debian 13 container of Sentinel's architecture (arm64), from
the repository root on an arm64 machine or one with arm64 emulation:

```sh
out=$(mktemp -d)
docker run --rm --platform linux/arm64     -v "$PWD/deploy/nut/build.sh:/build.sh:ro"     -v "$PWD/backend/host/files/all/etc/nut/local-build/apc-bxmi-shutdown-return-2.8.5.patch:/nut.patch:ro"     -v "$out:/out"     debian:13 sh /build.sh /nut.patch /out
```

The build refuses an output directory that is not empty and one that ends up with
anything but the five package archives, whose digests it prints. Copy the archives
to Sentinel, install them with `apt-get install ./*.deb`, run the checks in
the maintenance notes, and delete the archives afterwards.

Debian removes a source package from its pool when a newer one is uploaded. If the
download fails, set `NUT_SOURCE_URL` to the matching
`https://snapshot.debian.org/archive/debian/<timestamp>/pool/main/n/nut` directory;
the digests and signatures are checked the same way.
