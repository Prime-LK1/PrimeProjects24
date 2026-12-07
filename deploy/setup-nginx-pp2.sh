#!/usr/bin/env bash
# One-time setup on the server: publish the PrimeProjects24 backend at https://<DOMAIN>/pp2/
# through the Nginx that already serves <DOMAIN> (with its existing HTTPS certificate).
#
#   sudo bash setup-nginx-pp2.sh                 # defaults: DOMAIN=pelaautomation.app APP_PORT=8024
#   sudo DOMAIN=example.com APP_PORT=8024 bash setup-nginx-pp2.sh
#
# What it changes — nothing else:
#   * writes  /etc/nginx/snippets/primeprojects24.conf      (the /pp2/ location)
#   * writes  /etc/nginx/conf.d/primeprojects24-upgrade.conf (WebSocket map, only if none exists)
#   * adds ONE line  "include snippets/primeprojects24.conf;"  to the HTTPS server block of DOMAIN
# Every file is backed up first; if `nginx -t` fails, all changes are undone automatically.
set -euo pipefail

DOMAIN="${DOMAIN:-pelaautomation.app}"
APP_PORT="${APP_PORT:-8024}"
PREFIX="${PREFIX:-pp2}"
NGINX_DIR="${NGINX_DIR:-/etc/nginx}"
STACK="${STACK:-primeprojects24}"
STAMP="$(date +%Y%m%d-%H%M%S)"

say()  { printf '\n\033[1m%s\033[0m\n' "$*"; }
ok()   { printf '  \033[32m✓\033[0m %s\n' "$*"; }
warn() { printf '  \033[33m!\033[0m %s\n' "$*"; }
die()  { printf '  \033[31m✗ %s\033[0m\n' "$*" >&2; exit 1; }

[ "$(id -u)" = 0 ] || [ -n "${NO_ROOT_OK:-}" ] || die "Run with sudo: sudo bash $0"

# ---------------------------------------------------------------- 1. backend
say "1. PrimeProjects24 backend"
if command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
  if docker service inspect "${STACK}_server" >/dev/null 2>&1; then
    docker service ls --filter "name=${STACK}_server" --format '  service {{.Name}}: {{.Replicas}} replicas, image {{.Image}}'
    docker service ps "${STACK}_server" --format '  task: {{.CurrentState}} {{.Error}}' | head -3
  else
    warn "Swarm service ${STACK}_server not found (has the 'Deploy backend' workflow run?)"
  fi
else
  warn "Can't query Docker here (skipping service check)."
fi
if out="$(curl -fsS -m 5 "http://127.0.0.1:${APP_PORT}/api/public-config" 2>&1)"; then
  ok "Backend answers on 127.0.0.1:${APP_PORT}: $out"
else
  warn "Backend does NOT answer on 127.0.0.1:${APP_PORT} ($out)."
  warn "Nginx will still be configured; the site shows 502 until the backend runs."
  [ -n "${STACK:-}" ] && command -v docker >/dev/null && docker service logs --tail 15 "${STACK}_server" 2>/dev/null | sed 's/^/    /' || true
fi

# ---------------------------------------------------------------- 2. find the site
say "2. Nginx site for ${DOMAIN}"
command -v nginx >/dev/null || die "nginx is not installed on this machine."
mapfile -t candidates < <(grep -lsE "server_name[^;]*[[:space:]]${DOMAIN//./\\.}([[:space:];]|$)" \
  "$NGINX_DIR"/sites-enabled/* "$NGINX_DIR"/conf.d/*.conf "$NGINX_DIR"/nginx.conf 2>/dev/null | sort -u || true)
[ "${#candidates[@]}" -gt 0 ] || die "No Nginx file has 'server_name ${DOMAIN}'."
SITE=""
for f in "${candidates[@]}"; do
  real="$(readlink -f "$f")"
  if grep -qE "listen[^;]*443" "$real"; then SITE="$real"; break; fi
done
[ -n "$SITE" ] || die "Found ${candidates[*]} but no 'listen 443' (HTTPS) block. Set up the certificate first: sudo certbot --nginx -d ${DOMAIN}"
ok "HTTPS site file: $SITE"

# ---------------------------------------------------------------- 3. write config
say "3. Configure /${PREFIX}/ → 127.0.0.1:${APP_PORT}"
# Backups go OUTSIDE the Nginx folders (a copy in sites-enabled/ would be loaded as a second site).
BACKUP_DIR="${BACKUP_DIR:-/root/primeprojects24-nginx-backup-$STAMP}"
BACKUPS=()
backup() {
  mkdir -p "$BACKUP_DIR"
  if [ -e "$1" ]; then cp -a "$1" "$BACKUP_DIR/$(echo "$1" | tr / _)"; BACKUPS+=("$1"); else BACKUPS+=("NEW:$1"); fi
}
rollback() {
  warn "Undoing changes…"
  for b in "${BACKUPS[@]}"; do
    case "$b" in NEW:*) rm -f "${b#NEW:}" ;; *) cp -a "$BACKUP_DIR/$(echo "$b" | tr / _)" "$b" ;; esac
  done
}

mkdir -p "$NGINX_DIR/snippets" "$NGINX_DIR/conf.d"
SNIP="$NGINX_DIR/snippets/primeprojects24.conf"
backup "$SNIP"
cat > "$SNIP" <<CONF
# PrimeProjects24 backend: https://${DOMAIN}/${PREFIX}/  →  http://127.0.0.1:${APP_PORT}/
# (written by setup-nginx-pp2.sh; included from ${SITE})
location = /${PREFIX} { return 301 /${PREFIX}/; }
location /${PREFIX}/ {
    proxy_pass http://127.0.0.1:${APP_PORT}/;          # trailing "/" strips the /${PREFIX} prefix
    proxy_http_version 1.1;
    proxy_set_header Upgrade \$http_upgrade;           # WebSocket: /${PREFIX}/api/ws
    proxy_set_header Connection \$connection_upgrade;
    proxy_set_header Host \$host;
    proxy_set_header X-Forwarded-For \$remote_addr;    # real client IP (sign-in rate limits)
    proxy_set_header X-Forwarded-Proto \$scheme;
    proxy_read_timeout 1h;
    proxy_send_timeout 1h;
    client_max_body_size 110m;                        # attachments up to 100 MB
    proxy_request_buffering off;
    proxy_buffering off;
}
CONF
ok "wrote $SNIP"

if grep -RqsE 'map[[:space:]]+\$http_upgrade[[:space:]]+\$connection_upgrade' "$NGINX_DIR"/nginx.conf "$NGINX_DIR"/conf.d "$NGINX_DIR"/sites-enabled/ 2>/dev/null; then
  ok "WebSocket map \$connection_upgrade already defined"
else
  MAPF="$NGINX_DIR/conf.d/primeprojects24-upgrade.conf"
  backup "$MAPF"
  printf '# WebSocket upgrade header (used by PrimeProjects24)\nmap $http_upgrade $connection_upgrade {\n    default upgrade;\n    ""      close;\n}\n' > "$MAPF"
  ok "wrote $MAPF"
fi

INCLUDE="include snippets/primeprojects24.conf;"
if grep -qF "$INCLUDE" "$SITE"; then
  ok "include already present in $SITE"
else
  backup "$SITE"
  # Insert the include right after the server_name line of the HTTPS server block for DOMAIN.
  if ! python3 - "$SITE" "$DOMAIN" "$INCLUDE" <<'PY'
import re, sys
path, domain, include = sys.argv[1:]
src = open(path).read()
# walk server { ... } blocks (brace matching, ignoring comments)
i, done = 0, False
out = src
for m in re.finditer(r'(?m)^[ \t]*server\s*\{', src):
    start = m.end(); depth = 1; j = start
    while j < len(src) and depth:
        c = src[j]
        if c == '#':
            j = src.find('\n', j); j = len(src) if j < 0 else j; continue
        depth += (c == '{') - (c == '}'); j += 1
    block = src[m.start():j]
    nocomment = re.sub(r'#.*', '', block)
    if re.search(r'listen[^;]*443', nocomment) and re.search(r'server_name[^;]*\s' + re.escape(domain) + r'[\s;]', nocomment):
        sn = re.search(r'(?m)^([ \t]*)server_name[^;]*;[^\n]*\n', block)
        indent = sn.group(1) or '    '
        pos = m.start() + sn.end()
        out = src[:pos] + f"{indent}{include}   # PrimeProjects24 (/pp2/)\n" + src[pos:]
        done = True
        break
if not done:
    sys.exit("no HTTPS server block with server_name " + domain)
open(path, 'w').write(out)
PY
  then rollback; die "Could not edit $SITE automatically. Add this line inside its 'listen 443' server block:  $INCLUDE"; fi
  ok "added '$INCLUDE' to $SITE"
fi

# ---------------------------------------------------------------- 4. test + reload
say "4. Test and reload Nginx"
if ! nginx -t -c "$NGINX_DIR/nginx.conf" 2>&1 | sed 's/^/    /'; then rollback; nginx -t -c "$NGINX_DIR/nginx.conf" >/dev/null 2>&1 && warn "Previous config restored."; die "nginx -t failed — nothing was changed."; fi
if [ -n "${NO_RELOAD:-}" ]; then warn "NO_RELOAD set: not reloading"; else
  systemctl reload nginx 2>/dev/null || nginx -s reload
  ok "Nginx reloaded (other sites keep running; reload is graceful)"
fi

# ---------------------------------------------------------------- 5. check from outside
say "5. Check https://${DOMAIN}/${PREFIX}/api/public-config"
sleep 1
if [ -z "${NO_RELOAD:-}" ]; then
  if out="$(curl -fsS -m 10 "https://${DOMAIN}/${PREFIX}/api/public-config" 2>&1)"; then
    ok "Live: $out"
  else
    warn "Not answering yet: $out"
  fi
fi
cat <<DONE

Done. Use these values:
  GitHub secret APP_SERVER_URL = https://${DOMAIN}/${PREFIX}
  In SERVER_ENV:  PUBLIC_URL=https://${DOMAIN}/${PREFIX}
Backups of the changed files: ${BACKUP_DIR}/ (safe to delete once everything works).
DONE
