#!/usr/bin/env bash
# Runs ON the Docker Swarm manager (the GitHub workflow copies it there with stack.yml).
# Needs in this folder: stack.yml, .env (server settings), optionally fcm-service-account.json.
# Env: LOCAL_IMAGE (already loaded with `docker load`), REGISTRY (e.g. localhost:5000; empty = no
# registry, single-node swarm only). Optional: REGISTRY_USER, REGISTRY_PASSWORD, APP_PORT, STACK.
set -euo pipefail
cd "$(dirname "$0")"

: "${LOCAL_IMAGE:?LOCAL_IMAGE is required}"
STACK="${STACK:-primeprojects24}"
export APP_PORT="${APP_PORT:-8024}"

[ "$(docker info --format '{{.Swarm.LocalNodeState}}')" = "active" ] || {
  echo "This node is not in a swarm." >&2; exit 1; }
[ "$(docker info --format '{{.Swarm.ControlAvailable}}')" = "true" ] || {
  echo "This node is not a swarm manager." >&2; exit 1; }
[ -s .env ] || { echo ".env is missing or empty (GitHub secret SERVER_ENV)." >&2; exit 1; }
chmod 600 .env

# Put the image into your registry, so every swarm node can pull it.
if [ -n "${REGISTRY:-}" ]; then
  if [ -n "${REGISTRY_USER:-}" ]; then
    printf '%s' "${REGISTRY_PASSWORD:?REGISTRY_PASSWORD is required}" | docker login "$REGISTRY" -u "$REGISTRY_USER" --password-stdin >/dev/null
  fi
  export IMAGE="$REGISTRY/$LOCAL_IMAGE"
  docker tag "$LOCAL_IMAGE" "$IMAGE"
  docker push -q "$IMAGE" >/dev/null
  docker tag "$LOCAL_IMAGE" "$REGISTRY/${LOCAL_IMAGE%%:*}:latest"
  docker push -q "$REGISTRY/${LOCAL_IMAGE%%:*}:latest" >/dev/null
  echo "Pushed $IMAGE"
else
  export IMAGE="$LOCAL_IMAGE"
  echo "No REGISTRY set: using the image loaded on this node."
fi

# Firebase is optional: without it, push notifications to phones are off.
if [ -s fcm-service-account.json ] && [ "$(tr -d ' \n\r' < fcm-service-account.json)" != "{}" ]; then
  export FCM_FILE=/run/secrets/fcm-service-account.json
else
  echo '{}' > fcm-service-account.json; export FCM_FILE=""
  echo "Note: no Firebase service account — mobile push notifications stay off."
fi
chmod 600 fcm-service-account.json
export FCM_SECRET="${STACK}_fcm_$(sha256sum fcm-service-account.json | cut -c1-12)"

# The database lives on one node: the one labelled pp24.data=true (this manager, the first time).
if [ -z "$(docker node ls -q --filter node.label=pp24.data=true)" ]; then
  echo "Labelling this node pp24.data=true (database + files are kept here)."
  docker node update --label-add pp24.data=true "$(docker info --format '{{.Swarm.NodeID}}')" >/dev/null
fi

docker stack deploy -c stack.yml --with-registry-auth --prune --detach=false "$STACK"

# A failed update is rolled back automatically; report it as a failure.
state="$(docker service inspect "${STACK}_server" --format '{{if .UpdateStatus}}{{.UpdateStatus.State}}{{end}}')"
if [[ "$state" == rollback* || "$state" == paused ]]; then
  echo "DEPLOY FAILED: the new server version did not start, so the previous one is running again ($state)." >&2
  docker service ps "${STACK}_server" --no-trunc --format '{{.CurrentState}}  {{.Error}}' | head -5 >&2
  docker service logs --tail 30 "${STACK}_server" >&2 || true
  exit 1
fi

# Tidy up: old Firebase secrets not in use, and old local image versions.
for id in $(docker secret ls -q --filter "name=${STACK}_fcm_"); do docker secret rm "$id" >/dev/null 2>&1 || true; done
docker image prune -f --filter "label=org.opencontainers.image.title=primeprojects24-server" >/dev/null 2>&1 || true

docker stack services "$STACK"
echo "Deployed $IMAGE — server answers on port $APP_PORT of the node labelled pp24.data=true."
