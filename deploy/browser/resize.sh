#!/bin/sh
set -eu
w=$1 h=$2
case "$w:$h" in *[!0-9:]*) exit 2 ;; esac
[ "$w" -ge 240 ] && [ "$w" -le 2560 ] && [ "$h" -ge 200 ] && [ "$h" -le 2160 ] && [ "$((w*h))" -le 4194304 ] || exit 2
set -- $(xdotool getdisplaygeometry)
[ "$1:$2" != "$w:$h" ] || exit 0
old=mira-${1}x${2}
mode=mira-${w}x${h}
# Each session has a private Xvfb output. Retire the previous custom mode after
# switching so repeated splitter drags never accumulate X server resources.
xrandr --newmode "$mode" 120 "$w" "$((w+1))" "$((w+2))" "$((w+3))" "$h" "$((h+1))" "$((h+2))" "$((h+3))" 2>/dev/null || :
if ! xrandr --addmode screen "$mode"; then
    xrandr --rmmode "$mode" 2>/dev/null || :
    exit 1
fi
if ! xrandr --output screen --mode "$mode"; then
    xrandr --delmode screen "$mode" 2>/dev/null || :
    xrandr --rmmode "$mode" 2>/dev/null || :
    exit 1
fi
xrandr --delmode screen "$old" 2>/dev/null && xrandr --rmmode "$old" 2>/dev/null || :
