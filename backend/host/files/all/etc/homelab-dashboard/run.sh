#!/bin/sh
# The release recipe of this host names this path as its Compose command.
exec /usr/local/libexec/homelab-host stack dashboard compose "$@"
