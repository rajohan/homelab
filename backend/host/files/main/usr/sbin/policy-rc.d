#!/bin/sh
# A package asks here before it starts, stops or restarts a service. Docker's package
# restarts Docker when it is upgraded, and the dashboard, its worker and Mira restart
# with Docker. That ended the worker's own installation job and whatever Mira was
# running. The upgrade leaves Docker running instead. The dashboard then sees that
# Docker needs a restart and performs it from Proxmox, after the worker has finished
# its jobs. 101 refuses the action; every other service and action is allowed.
case "$1:$2" in
    docker.service:restart | docker.service:try-restart) exit 101 ;;
    docker.socket:restart | docker.socket:try-restart) exit 101 ;;
esac
exit 0
