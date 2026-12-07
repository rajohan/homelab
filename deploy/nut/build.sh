#!/bin/sh
# Builds Sentinel's patched NUT packages from the signed upstream release and Debian's packaging.
#
# Run as root in a disposable Debian 13 container or chroot of the target architecture:
#
#   build.sh <patch> <output directory>
#
# It installs build dependencies and writes /usr/sbin/policy-rc.d, so never run it on a host.
# No USB device may be visible to the build environment.
set -eu

upstream=2.8.5
packaging=2.8.5-1
build="$packaging+local.bxmi1"
orig_sha256=18bf32e59eb764b13da3c4fa70384926d7fa584cb31d2fe7f137a570633eeec1
debian_sha256=1ed6194ce63ab1d1a0802a6549618ae83f41ad0431accc16dc161c4e9e79a5e2
upstream_key=BFA06D7C653B64C11DFDAF0442061031267D11B1
debian_key=991ADDA90021B85DB1DF50F01FC5891EBAB043D5
# Debian removes a source from the pool when a newer one is uploaded. Point this at
# https://snapshot.debian.org/archive/debian/<timestamp>/pool/main/n/nut then.
mirror=${NUT_SOURCE_URL:-https://deb.debian.org/debian/pool/main/n/nut}

[ "$#" -eq 2 ] || {
    echo "usage: $0 <patch> <output directory>" >&2
    exit 64
}
[ "$(id -u)" -eq 0 ] || {
    echo "Run as root in a disposable build environment." >&2
    exit 1
}
[ -e /.dockerenv ] || [ -n "${NUT_BUILD_DISPOSABLE:-}" ] || {
    echo "This is not a container. Set NUT_BUILD_DISPOSABLE=1 inside a disposable chroot." >&2
    exit 1
}
patch=$(realpath "$1")
out=$(realpath "$2")
[ -f "$patch" ] && [ -d "$out" ]
# Everything in the output directory is installed as root on Sentinel, so it must
# hold nothing but what this build puts there.
[ -z "$(ls -A "$out")" ] || {
    echo "The output directory must be empty." >&2
    exit 1
}

export DEBIAN_FRONTEND=noninteractive
printf '#!/bin/sh\nexit 101\n' >/usr/sbin/policy-rc.d
chmod 755 /usr/sbin/policy-rc.d
# systemd-analyze verify needs this to detect ExecCondition, notify and notify-reload support.
mkdir -p /run/systemd

apt-get update
apt-get install -y --no-install-recommends \
    build-essential ca-certificates curl debian-keyring dpkg-dev fakeroot gpg gpgv quilt

work=$(mktemp -d)
cd "$work"
for file in "nut_$packaging.dsc" "nut_$upstream.orig.tar.gz" "nut_$upstream.orig.tar.gz.asc" \
    "nut_$packaging.debian.tar.xz"; do
    curl --fail --silent --show-error --location --output "$file" "$mirror/$file"
done

# A valid signature names the signing key and its primary key. Debian 13's keyring holds the
# maintainer's key with an expiry date that has since been extended, so gpgv reports the
# signature as valid but made by an expired key. The pinned digests below fix the content.
signed_by() {
    grep '^\[GNUPG:\] VALIDSIG ' | grep -q -w "$1"
}
gpgv --status-fd 1 --keyring /usr/share/keyrings/debian-keyring.gpg "nut_$packaging.dsc" |
    signed_by "$debian_key"
printf '%s  %s\n%s  %s\n' \
    "$orig_sha256" "nut_$upstream.orig.tar.gz" \
    "$debian_sha256" "nut_$packaging.debian.tar.xz" | sha256sum --check --strict
dpkg-source --extract "nut_$packaging.dsc" source
gpg_home=$(mktemp -d)
# Debian ships the upstream release key with the packaging it was verified against.
gpg --homedir "$gpg_home" --dearmor <source/debian/upstream/signing-key.asc >"$gpg_home/upstream.gpg"
gpgv --status-fd 1 --keyring "$gpg_home/upstream.gpg" \
    "nut_$upstream.orig.tar.gz.asc" "nut_$upstream.orig.tar.gz" | signed_by "$upstream_key"

cd source
cp "$patch" debian/patches/apc-bxmi-shutdown-return.patch
echo apc-bxmi-shutdown-return.patch >>debian/patches/series
{
    printf 'nut (%s) UNRELEASED; urgency=medium\n\n' "$build"
    printf '  * Local build for Sentinel: keep the APC BX950MI shutdown.return mapping.\n\n'
    printf ' -- Homelab local maintenance <root@localhost>  Mon, 21 Sep 2026 00:00:00 +0000\n\n'
    cat debian/changelog
} >debian/changelog.new
mv debian/changelog.new debian/changelog
QUILT_PATCHES=debian/patches quilt push -a
QUILT_PATCHES=debian/patches quilt pop -a
rm -rf .pc

apt-get build-dep -y --no-install-recommends --build-profiles nodoc ./
useradd --system --home-dir "$work" --shell /bin/sh nut-build
chown -R nut-build "$work"
su nut-build -c "dpkg-buildpackage -b -uc -us -Pnodoc -j$(nproc)"

cd "$work"
packages="nut nut-client nut-server libnutscan4 libupsclient7"
for package in $packages; do
    cp "${package}_${build}"_*.deb "$out/"
done
[ "$(ls -A "$out" | wc -l)" -eq 5 ] || {
    echo "The output directory holds something other than the five packages." >&2
    exit 1
}
(cd "$out" && sha256sum ./*.deb)
