#!/bin/sh
set -eu
if [ "${MIRA_BROWSER_NETWORK:-offline}" = public ] || [ "${MIRA_BROWSER_NETWORK:-offline}" = connected ] || [ "${MIRA_BROWSER_NETWORK:-offline}" = internet ]; then
    # Only the host-created online container has this ephemeral policy directory.
    cp /opt/mira-browser/proxy-policy.json /etc/chromium/policies/managed/mira.json
fi
sh /opt/mira-browser/resize.sh 1280 800
openbox >/tmp/mira-browser-wm.log 2>&1 &
for attempt in $(seq 1 100); do
    xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q 'window id # 0x' && break
    sleep 0.1
done
xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q 'window id # 0x' >/dev/null
# The capless, isolated container is the process boundary. Chromium's nested
# namespace sandbox is unavailable under the fixed host container policy.
exec bun --no-env-file /opt/mira-browser/worker.js
