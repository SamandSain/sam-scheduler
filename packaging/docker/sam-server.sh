#!/bin/sh
# Every sam-server command in the container runs as the server's own account, also one typed with "docker compose exec".
if [ "$(id -u)" = 0 ]; then exec setpriv --reuid=1000 --regid=1000 --clear-groups /opt/sam-server/sam-server "$@"; fi
exec /opt/sam-server/sam-server "$@"
