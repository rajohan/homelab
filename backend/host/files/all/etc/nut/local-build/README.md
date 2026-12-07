# Sentinel NUT maintenance

## Local package

Sentinel uses Debian 13 arm64. The distribution originally supplied NUT
`2.8.1-5`; the previous local build added one APC BX950MI compatibility mapping.
The replacement build is `2.8.5-1+local.bxmi1`, based on the official NUT 2.8.5
release and Debian's `2.8.5-1` packaging, rebuilt against Debian 13 libraries.
It does not introduce an unstable APT repository or upgrade unrelated packages.

Source provenance:

- NUT release: https://github.com/networkupstools/nut/releases/tag/v2.8.5
- `nut-2.8.5.tar.gz` SHA-256:
  `18bf32e59eb764b13da3c4fa70384926d7fa584cb31d2fe7f137a570633eeec1`.
- Upstream signature fingerprint:
  `BFA06D7C653B64C11DFDAF0442061031267D11B1` (Jim Klimov).
- Debian source: https://deb.debian.org/debian/pool/main/n/nut/nut_2.8.5-1.dsc
- `nut_2.8.5-1.debian.tar.xz` SHA-256:
  `1ed6194ce63ab1d1a0802a6549618ae83f41ad0431accc16dc161c4e9e79a5e2`.
- Debian signature fingerprint:
  `991ADDA90021B85DB1DF50F01FC5891EBAB043D5` (Laurent Bigonville).

Both signatures must verify before building. `deploy/nut/build.sh` in the Homelab
repository is the build recipe: it downloads the sources, checks the signatures and
digests above, applies the accompanying `apc-bxmi-shutdown-return-2.8.5.patch`
through Debian's quilt patch series, adds the local package version to
`debian/changelog` and builds with `dpkg-buildpackage -b -uc -us -Pnodoc`. Run it
in a disposable Debian 13 arm64 container or chroot, never on Sentinel itself.
It uses a `policy-rc.d` returning 101; never expose USB devices or run
real UPS tests in the build environment. It creates `/run/systemd` before
unprivileged configuration, so `systemd-analyze verify` can
correctly detect `ExecCondition`, `notify`, and `notify-reload` support.
The `nodoc` profile avoids the large
optional documentation toolchain; command-line help remains available.

The patch retains the existing mapping of `shutdown.return` to
`UPS.APCGeneralCollection.APCDelayBeforeReboot` with value `1`. Vanilla 2.8.5
does not include this mapping. Future upgrades must preserve or deliberately
replace it after hardware qualification; changing only the package version is
not sufficient.

## Updates

`/etc/apt/preferences.d/homelab-nut-local` pins the five `+local.bxmi` packages
above every repository version, so APT keeps them when Debian publishes a newer
NUT. The dashboard's APT installer also refuses any plan that would replace a
package whose installed version contains `+local`. Neither may be removed to let
an ordinary update through.

The dashboard reports NUT as an application on Sentinel and compares the
installed release with the latest release of networkupstools/nut. A newer release
there is a prompt to check whether it contains the mapping, rebase the patch if it
does not, update the versions and digests in `deploy/nut/build.sh`, build, and
install the new packages on Sentinel by hand with `apt-get install ./*.deb`.
When upstream contains the mapping and the hardware is qualified against it,
remove the pin and return to distribution packages deliberately.

Rebuilding Sentinel from scratch uses the same recipe: build the packages, copy
the five archives to the new host and install them before restoring the NUT
configuration.

## Transient false battery flags

The APC BX950MI can emit brief `LB`/`RB` flags even on mains with full battery.
The supported 2.8.5 driver settings belong under the existing `[apc]` section:

```ini
lbrb_log_delay_sec = 30
lbrb_log_delay_without_calibrating
```

The upstream logic delays transient low-battery flags only while the UPS reports
online/mains. A persistent flag is reported after the delay. On actual battery
power, low-battery and replace-battery flags are not delayed. An isolated
replace-battery fault without low-battery is also reported immediately.
Existing charge/runtime thresholds, off/on delays, monitor credentials, and
shutdown policy must remain unchanged. Do not hide `UPSLowBattery` in the
alerting layer.

Reference: https://networkupstools.org/historic/v2.8.5/docs/man/usbhid-ups.html

## Shutdown integration and verification

Preserve the existing dpkg diversion of
`/usr/lib/systemd/system-shutdown/nutshutdown` to
`/usr/lib/nut/nutshutdown.distrib`. The active symlink points to
`/usr/local/sbin/nut-shutdown-local`, which preserves the local post-command
pause. The new driver binary is `/usr/libexec/nut/usbhid-ups`; packaged
`upsdrvctl` and systemd units must use the matching path.

After installation, check service state, the running driver version, fresh
`upsc` readings from Sentinel and PVE, unchanged protected configuration hashes,
advertised `shutdown.return` support using list-only `upscmd -l`, and fresh
monitoring samples. Listing commands must never execute them. A real power-loss
or forced-shutdown test requires separate explicit approval.

The ordinary Sentinel PBS host backup covers the installed software and
configuration. Build trees, downloaded archives, test binaries and logs are
temporary and must be removed. Keep only this small maintenance description
and the local source patch beside the configuration; do not accumulate old
package archives or separate backup trees on Sentinel.

## Verified deployment: 21 September 2026

- `nut`, `nut-server`, `nut-client`, `libnutscan4` and `libupsclient7` report
  `2.8.5-1+local.bxmi1` on Sentinel.
- The running driver is `/usr/libexec/nut/usbhid-ups`, version 2.8.5, APC HID
  0.101; its live `driver.parameter.lbrb_log_delay_sec` is 30.
- Five enabled upstream unit-test programs passed. Fourteen additional checks
  compiled the actual source's LB/RB block and checked transient/persistent
  mains flags, timer reset, immediate battery-mode faults, isolated RB and
  overload, and disabled-filter behavior.
- Protected configuration files and the local shutdown wrapper are byte-for-byte
  unchanged. The diverted distribution shutdown script matches the new package.
- Sentinel and PVE both receive `OL` and 100% charge; their monitor connections
  are established. The existing exporter reports online=1, on_battery=0,
  low_battery=0 and forced_shutdown=0. No UPSLowBattery alert is firing.
- No battery self-test, forced shutdown, mains disconnection or power command
  was executed. Long-term suppression of the recurring firmware glitch must be
  assessed from subsequent normal operation, not inferred from a short check.

The host copy of this document is `/etc/nut/local-build/README.md`; its companion
patch is in the same directory. Both are host files from the Homelab repository
(`backend/host/files/all/etc/nut/local-build/`), so the repository is their source
and changes are made there.
