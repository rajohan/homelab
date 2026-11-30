#!/bin/sh
set -eu
ulimit -c 0
exec xvfb-run --server-num=99 --auth-file=/tmp/mira-browser.xauth --server-args="-screen 0 2560x2160x24 -noreset -nolisten tcp" sh /opt/mira-browser/start.sh
