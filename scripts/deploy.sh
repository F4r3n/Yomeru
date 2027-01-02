#!/usr/bin/env bash
# deploy.sh — build the website bundle into ./web-dist via Podman, then
# build & launch yomeru-server through `podman compose`.
#
# Run as your normal user, not with sudo: rootless Podman keeps its
# images and volumes per user, so a root run would start a separate
# server with empty volumes. Publishing the bundle to the web root is
# done afterwards by deploy-web.sh, which is the part that needs sudo.
#
# Before the new server starts (and runs its schema migrations), the live
# SQLite database is backed up to ./backups. Restoring that file is the only
# clean way back from a bad server release, since old server code can't read
# a migrated database. After restoring one, rotate the delta-sync epoch before
# the server takes traffic, so every client falls back to a full sync instead
# of trusting a cursor the restored database never reached:
#   sqlite3 yomeru.db "UPDATE sync_meta SET epoch = lower(hex(randomblob(8)))"
#
#   ./scripts/deploy.sh                  # backup + bundle + server
#   FORCE_DICTS=1 ./scripts/deploy.sh    # ... and rebuild the dict bins
#   SKIP_DB_BACKUP=1 ./scripts/deploy.sh # deploy without a backup (not recommended)
#   KEEP_BACKUPS=20 ./scripts/deploy.sh  # how many backups to keep (default 10)
#   PREBUILT=1 ./scripts/deploy.sh       # build nothing: use what deploy-remote.sh sent
#
# PREBUILT=1 is the server half of scripts/deploy-remote.sh, which builds on
# another machine and has already sent web-dist/, the yomeru-server image and
# any rebuilt dict files (in server/dicts-upload/). podman-compose may still
# start the dict builder; it no longer writes grammar.bin, which ships in the image.

set -euo pipefail
cd "$(dirname "$0")/.."

if [[ $EUID -eq 0 ]]; then
    echo "deploy.sh: run without sudo (rootless Podman is per user); then: sudo ./scripts/deploy-web.sh" >&2
    exit 1
fi

REPO_ROOT="$(pwd)"
WEB_DIST_DIR="${WEB_DIST_DIR:-$REPO_ROOT/web-dist}"
COMPOSE=(podman-compose -f server/docker-compose.yml)
BACKUP_DIR="${BACKUP_DIR:-$REPO_ROOT/backups}"
KEEP_BACKUPS="${KEEP_BACKUPS:-10}"
CONTAINER=yomeru-server
DB_PATH=/data/yomeru.db
PREBUILT="${PREBUILT:-0}"
DICTS_UPLOAD="$REPO_ROOT/server/dicts-upload"

# Online backup of the live database through SQLite's backup API, run inside
# the server container (its image ships sqlite3). Safe while the server is
# writing, unlike copying the file, and it folds in the WAL. The copy is
# integrity-checked before it's kept.
backup_db() {
    if [[ "${SKIP_DB_BACKUP:-0}" == "1" ]]; then
        echo "    SKIP_DB_BACKUP=1 — not backing up the database"
        return
    fi
    if ! podman container exists "$CONTAINER"; then
        echo "    no $CONTAINER container yet (first deploy?) — nothing to back up"
        return
    fi
    if [[ "$(podman inspect -f '{{.State.Running}}' "$CONTAINER")" != "true" ]]; then
        echo "deploy.sh: $CONTAINER exists but isn't running, so its database can't be backed up." >&2
        echo "  Start it (${COMPOSE[*]} up -d $CONTAINER) and retry, or rerun with SKIP_DB_BACKUP=1." >&2
        exit 1
    fi

    local stamp tmp dest
    stamp="$(date +%Y%m%d-%H%M%S)"
    tmp="/tmp/yomeru-backup-$stamp.db"
    dest="$BACKUP_DIR/yomeru-$stamp.db"
    mkdir -p "$BACKUP_DIR"

    podman exec "$CONTAINER" sqlite3 "$DB_PATH" ".backup '$tmp'"
    local check
    check="$(podman exec "$CONTAINER" sqlite3 "$tmp" 'PRAGMA integrity_check')"
    if [[ "$check" != "ok" ]]; then
        podman exec "$CONTAINER" rm -f "$tmp" || true
        echo "deploy.sh: backup failed its integrity check, aborting: $check" >&2
        exit 1
    fi
    podman cp "$CONTAINER:$tmp" "$dest"
    podman exec "$CONTAINER" rm -f "$tmp"
    chmod 600 "$dest" # holds every user's email and session hashes
    echo "    saved $dest ($(du -h "$dest" | cut -f1))"

    # Keep the newest $KEEP_BACKUPS; the timestamped names sort by age.
    local old
    old="$(ls -1 "$BACKUP_DIR"/yomeru-*.db 2>/dev/null | sort | head -n -"$KEEP_BACKUPS")"
    if [[ -n "$old" ]]; then
        echo "$old" | xargs rm -f
        echo "    pruned $(echo "$old" | wc -l) old backup(s), keeping $KEEP_BACKUPS"
    fi
}

# The volume the server reads its dict files from.
dict_volume() {
    local volume
    volume="$(podman inspect -f \
        '{{range .Mounts}}{{if eq .Destination "/usr/share/yomeru-server/dicts"}}{{.Name}}{{end}}{{end}}' \
        "$CONTAINER")"
    if [[ -z "$volume" ]]; then
        echo "deploy.sh: can't find $CONTAINER's dict volume" >&2
        return 1
    fi
    echo "$volume"
}

# Stops the deploy, with the old server still running, when the new one
# couldn't read the dict files it would start on: the sent ones, or the
# volume's where none was sent. The format is the byte after the 4-byte magic;
# the one the reader takes is found as in xtask/docker-entrypoint.sh, so the
# checkout must match the image.
check_dict_formats() {
    local volume bin reader want held stale=0
    volume="$(dict_volume)"
    mkdir -p "$DICTS_UPLOAD"
    while read -r bin reader; do
        want="$(sed -n 's/.*if version != \([0-9]*\) {.*/\1/p' "$reader" | sed -n 1p)"
        if [[ -z "$want" ]]; then
            echo "deploy.sh: no format version found in $reader" >&2
            return 1
        fi
        held="$(podman run --rm --user 0 --entrypoint sh \
            -v "$volume:/dicts:ro" -v "$DICTS_UPLOAD:/in:ro,Z" \
            yomeru-server:latest -c \
            'f=/in/$1; [ -f "$f" ] || f=/dicts/$1; [ ! -f "$f" ] || od -An -tu1 -j4 -N1 "$f"' \
            sh "$bin" </dev/null | tr -d ' ')"
        if [[ "$held" != "$want" ]]; then
            echo "deploy.sh: $bin is format ${held:-missing}, the new server needs $want." >&2
            stale=1
        fi
    done <<'EOF'
jmdict.bin crates/jmdict-core/src/dictionary.rs
examples.bin crates/examples-core/src/lib.rs
EOF
    if [[ "$stale" == "1" ]]; then
        echo "  The running server wasn't touched. Send new dict files from the build machine," >&2
        echo "  then rerun this:" >&2
        echo "    FORCE_DICTS=1 ./scripts/deploy-remote.sh --host HOST --path PATH" >&2
        return 1
    fi
    echo "    the new server can read them"
}

# Copies the dict files deploy-remote.sh sent into the server's dict volume,
# as root in a throwaway container of the new image.
install_uploaded_dicts() {
    if [[ -z "$(ls -A "$DICTS_UPLOAD" 2>/dev/null)" ]]; then
        echo "    no files in $DICTS_UPLOAD — keeping the dicts on the volume"
        return
    fi
    local volume
    volume="$(dict_volume)"
    podman run --rm --user 0 --entrypoint cp \
        -v "$volume:/dicts" -v "$DICTS_UPLOAD:/in:ro,Z" \
        yomeru-server:latest -r /in/. /dicts/
    echo "    copied $(ls "$DICTS_UPLOAD" | tr '\n' ' ')into $volume"
}

if [[ "$PREBUILT" == "1" ]]; then
    if ! podman container exists "$CONTAINER"; then
        echo "deploy.sh: PREBUILT=1 needs an existing $CONTAINER; run a normal deploy once first" >&2
        exit 1
    fi
    if [[ ! -f "$WEB_DIST_DIR/index.html" ]] || ! podman image exists yomeru-server:latest; then
        echo "deploy.sh: PREBUILT=1 but web-dist/ or the yomeru-server image is missing" >&2
        exit 1
    fi
    echo "==> [1-2/4] PREBUILT=1 — using the sent web-dist/ and yomeru-server image"
    echo "==> checking the dict files' format"
    check_dict_formats
else
    mkdir -p "$WEB_DIST_DIR"

    echo "==> [1/4] building yomeru-web bundle via podman"
    TMP_BUNDLE="$(mktemp -d)"
    trap 'rm -rf "$TMP_BUNDLE"' EXIT

    podman build -f app/web/Dockerfile --target export \
        --output "type=local,dest=$TMP_BUNDLE" .

    echo "==> [2/4] syncing bundle to $WEB_DIST_DIR (pruning stale assets)"
    # Trailing slash copies the contents, not the folder; --delete drops old
    # hashed chunks.
    rsync -a --delete "$TMP_BUNDLE/" "$WEB_DIST_DIR/"
fi

echo "==> [3/4] backing up the database to $BACKUP_DIR"
# Right before the swap, so the backup misses as few writes as possible.
# The new server may migrate the schema on startup; this is the way back.
backup_db

if [[ "$PREBUILT" == "1" ]]; then
    # Before the swap, for the same reason as FORCE_DICTS below.
    echo "==> installing the sent dict files"
    install_uploaded_dicts
elif [[ "${FORCE_DICTS:-0}" == "1" ]]; then
    # Before the server swap, with the new builder: when a dict format
    # changes, the new server can't read the old bins and would crash-loop.
    # The running server loaded its dicts at startup, so rewriting them
    # under it is harmless; it's recreated on the new ones right after.
    echo "==> FORCE_DICTS=1 — rebuilding dict bins with the new builder"
    "${COMPOSE[@]}" build yomeru-dicts
    "${COMPOSE[@]}" run --rm -e FORCE=1 yomeru-dicts
fi

echo "==> [4/4] launching yomeru-server via podman compose"
# --force-recreate because podman-compose only recreates a container when
# docker-compose.yml changed, not its image: without it the old server keeps
# running. Volumes are kept. The dict builder skips its work while the dict
# volume already holds the bins, so without FORCE_DICTS=1 the new server
# starts on the old ones.
if [[ "$PREBUILT" == "1" ]]; then
    # --no-deps: no point running the dict builder (podman-compose may anyway).
    "${COMPOSE[@]}" up -d --no-build --no-deps --force-recreate yomeru-server
else
    # Builds both images.
    "${COMPOSE[@]}" up -d --build --force-recreate
fi

# podman-compose can leave the server in "Created" without ever starting it:
# it mishandles `depends_on: condition: service_completed_successfully` once
# the one-shot dict builder has exited. The builder has finished by now
# (`up -d` waits for it), so start the server explicitly. A no-op if it's
# already running.
podman start "$CONTAINER" >/dev/null
# A server that exits at startup is restarted by `restart: unless-stopped`,
# so a single "Running" sample can catch it between crashes. Wait a bit and
# also require that it hasn't been restarted.
sleep 5
if [[ "$(podman inspect -f '{{.State.Running}}' "$CONTAINER")" != "true" \
    || "$(podman inspect -f '{{.RestartCount}}' "$CONTAINER")" != "0" ]]; then
    podman stop "$CONTAINER" >/dev/null 2>&1 || true
    echo "deploy.sh: $CONTAINER failed to start (stopped it). Last log lines:" >&2
    # Kept first: `podman logs | grep -q` fails under pipefail, as grep stops
    # reading at the match.
    logs="$(podman logs --tail 30 "$CONTAINER" 2>&1)"
    echo "$logs" >&2
    if grep -qi "unsupported.*version" <<<"$logs"; then
        echo >&2
        echo "  The new server can't read the dict bins on the volume (their format changed)." >&2
        if [[ "$PREBUILT" == "1" ]]; then
            echo "  Send new ones with FORCE_DICTS=1 ./scripts/deploy-remote.sh from the build" >&2
            echo "  machine, then rerun with PREBUILT=1, plus" >&2
        else
            echo "  Rerun with FORCE_DICTS=1 to rebuild them before the server starts, plus" >&2
        fi
        echo "  SKIP_DB_BACKUP=1: the server is down, so the backup this run took is current." >&2
    fi
    exit 1
fi

echo
echo "Server is up. Now publish the website:"
echo "  sudo ./scripts/deploy-web.sh"
echo
echo "Useful follow-ups:"
echo "  Logs:    ${COMPOSE[*]} logs -f yomeru-server"
echo "  Stop:    ${COMPOSE[*]} down"
echo "  Status:  ${COMPOSE[*]} ps"
echo "  Backups: ls $BACKUP_DIR"
