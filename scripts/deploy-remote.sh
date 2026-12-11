#!/usr/bin/env bash
# deploy-remote.sh — build the website bundle, the yomeru-server image and the
# dict files on this machine and send them to the server. Then finish there
# with `PREBUILT=1 ./scripts/deploy.sh` and `sudo ./scripts/deploy-web.sh`.
# The server only needs its checkout (compose file, .env, scripts) and Podman.
#
#   ./scripts/deploy-remote.sh --host faren-machine --path G/Yomeru
#   FORCE_DICTS=1 ./scripts/deploy-remote.sh ...  # also rebuild and send jmdict/kanjidic/examples.bin
#
# Options (or env vars):
#   --host HOST      ssh address of the server        ($YOMERU_DEPLOY_HOST)
#   --path PATH      checkout on the server, relative
#                    to its home or absolute          ($YOMERU_DEPLOY_PATH)
#   --no-pull        don't `git pull --ff-only` the server checkout first
#
# The server must run the same architecture as this machine (the image is
# sent as is) and must have been deployed once the normal way.

set -euo pipefail
cd "$(dirname "$0")/.."

HOST="${YOMERU_DEPLOY_HOST:-}"
REMOTE_PATH="${YOMERU_DEPLOY_PATH:-}"
PULL=1

usage() { sed -n '2,17s/^# \{0,1\}//p' "$0"; }

while [[ $# -gt 0 ]]; do
    case "$1" in
        --host) HOST="${2:?--host needs a value}"; shift 2 ;;
        --path) REMOTE_PATH="${2:?--path needs a value}"; shift 2 ;;
        --no-pull) PULL=0; shift ;;
        -h | --help) usage; exit 0 ;;
        *) echo "deploy-remote.sh: unknown argument $1" >&2; usage >&2; exit 1 ;;
    esac
done

if [[ -z "$HOST" || -z "$REMOTE_PATH" ]]; then
    echo "deploy-remote.sh: --host and --path are required" >&2
    usage >&2
    exit 1
fi
# ssh and rsync start in the remote home, so "~/x" is just "x".
REMOTE_PATH="${REMOTE_PATH#\~/}"
printf -v Q_PATH %q "$REMOTE_PATH"

# The server runs its checkout's compose file and scripts with what's built
# from this working copy, so they should match.
if command -v jj >/dev/null && jj root >/dev/null 2>&1; then
    if [[ -n "$(jj diff --from main@origin --to @ --summary)" ]]; then
        echo "deploy-remote.sh: this working copy differs from main@origin:" >&2
        jj diff --from main@origin --to @ --summary >&2
        read -rp "Deploy it anyway? [y/N] " answer
        [[ "$answer" == [yY] ]] || exit 1
    fi
fi

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$STAGE/web" "$STAGE/dicts"

if [[ "$PULL" == "1" ]]; then
    echo "==> [1/5] updating the checkout on $HOST"
    ssh "$HOST" "cd $Q_PATH && git pull --ff-only"
fi

echo "==> [2/5] building the yomeru-web bundle"
podman build -f app/web/Dockerfile --target export \
    --output "type=local,dest=$STAGE/web" .

echo "==> [3/5] building the yomeru-server image"
podman build -f server/Dockerfile -t yomeru-server:latest .

echo "==> [4/5] building the dict files"
# What the dict builder's entrypoint writes on every start; the big three
# only with FORCE_DICTS=1, as in deploy.sh.
cargo run --release -p xtask -- build-grammar --output "$STAGE/dicts/grammar.bin"
for f in kanji-mnemonics.tsv part-names.tsv; do
    if [[ -f "data/$f" ]]; then cp "data/$f" "$STAGE/dicts/$f"; fi
done
if [[ "${FORCE_DICTS:-0}" == "1" ]]; then
    cargo run --release -p xtask -- build-dicts
    cp extension/data/{jmdict,kanjidic,examples}.bin "$STAGE/dicts/"
fi

echo "==> [5/5] sending the bundle, dict files and image to $HOST"
rsync -az --delete "$STAGE/web/" "$HOST:$REMOTE_PATH/web-dist/"
rsync -az --delete "$STAGE/dicts/" "$HOST:$REMOTE_PATH/server/dicts-upload/"
podman save yomeru-server:latest | gzip -1 | ssh "$HOST" 'gunzip | podman load'

echo
echo "Sent. Finish on $HOST, in $REMOTE_PATH:"
echo "  PREBUILT=1 ./scripts/deploy.sh"
echo "  sudo ./scripts/deploy-web.sh"
