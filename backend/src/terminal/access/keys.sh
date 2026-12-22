# Fixed file operations for Linux and the Home Assistant SSH add-on. The shell
# sees no command text from the connection. Rust validates the complete key file.
exec /bin/sh -c '
set -eu
PATH=/usr/bin:/bin
export PATH
umask 077
conflict() { echo conflict; exit 1; }
IFS= read -r account
IFS= read -r public
case "$account" in
    rajohan) dir=/home/rajohan/.ssh ;;
    root) dir=/data/.ssh ;;
    *) conflict ;;
esac
[ "$(id -un)" = "$account" ] || conflict
if [ "$account" = rajohan ] && [ "$HOME" = /home/rajohan ] &&
    [ ! -e "$dir" ] && [ ! -L "$dir" ]; then
    if [ -z "$public" ]; then
        echo 0
        IFS= read -r digest
        [ "$digest" = done ] || conflict
        echo ok
        exit 0
    fi
    mkdir -m 700 "$dir" || conflict
fi
cd "$HOME/.ssh" || conflict
[ "$(pwd -P)" = "$dir" ] || conflict
uid=$(id -u)
[ "$(stat -c %u:%a .)" = "$uid:700" ] || conflict
exec 9<.
flock -n 9 || conflict
file=authorized_keys2
valid() {
    [ ! -L "$file" ] && [ -f "$file" ] &&
        [ "$(stat -c %u:%a:%h "$file")" = "$uid:600:1" ] &&
        [ "$(wc -c < "$file")" -le 8192 ]
}
# Never duplicate a key which may have restrictions in an existing source.
if [ -n "$public" ]; then
    for source in authorized_keys "/etc/ssh/homelab-authorized-keys.$account"; do
        [ ! -L "$source" ] || conflict
        [ -e "$source" ] || continue
        [ -f "$source" ] && [ -r "$source" ] || conflict
        if grep -Fq -e "$public" "$source"; then echo external; exit 0
        else [ "$?" = 1 ] || conflict
        fi
    done
fi
if [ -e "$file" ] || [ -L "$file" ]; then
    valid || conflict
    IFS= read -r header < "$file" || conflict
    [ "$header" = "# Homelab Windows SSH access v1" ] || conflict
    previous=$(sha256sum < "$file")
    wc -c < "$file"
    cat "$file"
else
    previous=
    echo 0
fi
IFS= read -r digest
if [ "$digest" = done ]; then echo ok; exit 0; fi
stage=$(mktemp .windows-keys.XXXXXX)
cleanup() { rm -f "$stage"; }
trap cleanup EXIT
while IFS= read -r line; do
    [ "$line" != commit ] || break
    printf "%s\n" "$line"
done > "$stage"
[ "$line" = commit ] && [ "$(sha256sum < "$stage")" = "$digest  -" ] || conflict
chmod 600 "$stage"
if [ -n "$previous" ]; then
    valid && [ "$(sha256sum < "$file")" = "$previous" ] || conflict
    mv -fT "$stage" "$file"
else
    mv -nT "$stage" "$file"
fi
valid && [ "$(sha256sum < "$file")" = "$digest  -" ] || conflict
echo ok
'
