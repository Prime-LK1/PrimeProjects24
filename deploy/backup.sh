#!/usr/bin/env sh
# Nightly backup of the database and uploaded files. Run from cron on the server that holds the data
# (for Docker Swarm: the node labelled pp24.data=true). Example crontab line:
#   0 2 * * * /home/deploy/primeprojects24/backup.sh /backups >> /var/log/pp24-backup.log 2>&1
# Works with the Swarm stack (deploy/stack.yml) and with docker compose (deploy/docker-compose.yml).
set -eu
DEST="${1:-./backups}"
STACK="${STACK:-primeprojects24}"
STAMP=$(date +%Y%m%d-%H%M)
mkdir -p "$DEST"

CID=$(docker ps -q -f "label=com.docker.swarm.service.name=${STACK}_server" | head -n 1)
if [ -z "$CID" ]; then
  CID=$(docker compose -f "$(dirname "$0")/docker-compose.yml" ps -q server 2>/dev/null | head -n 1 || true)
fi
[ -n "$CID" ] || { echo "PrimeProjects24 server container not found on this machine." >&2; exit 1; }

docker exec "$CID" sh -c 'sqlite3 /data/prime.db ".backup /tmp/prime.db" && tar czf - -C /data --exclude=./prime.db --exclude=./prime.db-wal --exclude=./prime.db-shm . -C /tmp prime.db && rm -f /tmp/prime.db' \
  > "$DEST/prime-$STAMP.tar.gz"
# keep 14 days
find "$DEST" -name 'prime-*.tar.gz' -mtime +14 -delete
echo "Backup written to $DEST/prime-$STAMP.tar.gz"
