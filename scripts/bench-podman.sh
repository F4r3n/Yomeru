#!/usr/bin/env bash
# Bench the deployed yomeru-server image without touching prod: start a throwaway
# dev-mode container on the prod dict volume, run bench-server.sh against it, remove it.
#
#   ./scripts/bench-podman.sh                  every endpoint
#   ./scripts/bench-podman.sh lookup grammar   only the named endpoints
#   DURATION=3s ./scripts/bench-podman.sh      shorter runs
#
# Env: PORT (18080, loopback only), plus bench-server.sh's DURATION and CONNECTIONS.
# Run on the server, as the user that runs the prod container. Needs: podman, oha, curl.
set -euo pipefail

cd "$(dirname "$0")/.."

PORT="${PORT:-18080}"
NAME=yomeru-bench
AUDIO="$PWD/server/grammar-audio"

if [[ ${1:-} == -h || ${1:-} == --help ]]; then
    sed -n '2,10p' "$0"
    exit 0
fi

# The prod container's dict volume, as deploy.sh finds it.
VOLUME="$(podman inspect -f \
    '{{range .Mounts}}{{if eq .Destination "/usr/share/yomeru-server/dicts"}}{{.Name}}{{end}}{{end}}' \
    yomeru-server)" || { echo "Error: no yomeru-server container; deploy once first." >&2; exit 1; }
[[ -n $VOLUME ]] || { echo "Error: can't find yomeru-server's dict volume." >&2; exit 1; }

audio_mount=()
# Same path and env as docker-compose.yml.
[[ -d $AUDIO ]] && audio_mount=(-v "$AUDIO:/usr/share/yomeru-server/grammar-audio:ro,z"
    -e YOMERU_AUDIO_DIR=/usr/share/yomeru-server/grammar-audio)

if podman container exists "$NAME"; then
    podman rm -f "$NAME" >/dev/null
fi
# Dev mode listens on loopback by default; 0.0.0.0 inside, but -p keeps it local.
podman run -d --name "$NAME" -p "127.0.0.1:$PORT:8080" \
    -e YOMERU_DEV_MODE=1 -e YOMERU_NO_RATE_LIMIT=1 -e YOMERU_BIND=0.0.0.0 \
    -e YOMERU_DB_PATH=/tmp/bench.db \
    -v "$VOLUME:/usr/share/yomeru-server/dicts:ro" "${audio_mount[@]}" \
    yomeru-server:latest >/dev/null
trap 'podman rm -f "$NAME" >/dev/null' EXIT
echo "Started $NAME on 127.0.0.1:$PORT (dicts: $VOLUME)"

if ! URL="http://127.0.0.1:$PORT" AUDIO_DIR="$AUDIO" ./scripts/bench-server.sh "$@"; then
    echo "--- $NAME log ---" >&2
    podman logs --tail 20 "$NAME" >&2
    exit 1
fi
