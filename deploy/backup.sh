#!/usr/bin/env sh
# Nightly backup of the database and uploaded files (run from cron on the server).
#   0 2 * * * /opt/prime/deploy/backup.sh /backups
set -eu
DEST="${1:-./backups}"
STAMP=$(date +%Y%m%d-%H%M)
mkdir -p "$DEST"
docker compose -f "$(dirname "$0")/docker-compose.yml" exec -T server \
  sh -c 'sqlite3 /data/prime.db ".backup /tmp/prime.db" && tar czf - -C /data --exclude=./prime.db --exclude=./prime.db-wal --exclude=./prime.db-shm . -C /tmp prime.db' \
  > "$DEST/prime-$STAMP.tar.gz"
# keep 14 days
find "$DEST" -name 'prime-*.tar.gz' -mtime +14 -delete
echo "Backup written to $DEST/prime-$STAMP.tar.gz"
