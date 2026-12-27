#!/usr/bin/env bash
# Load-test yomeru-server endpoints with oha, one endpoint at a time.
#
#   ./scripts/bench-server.sh                    every endpoint, against a running server
#   ./scripts/bench-server.sh lookup kanji       only the named endpoints
#   ./scripts/bench-server.sh --start            build + start a dev server, bench, stop it
#
# Env: URL (default http://127.0.0.1:8080), DURATION (10s), CONNECTIONS (50),
# DATA_DIR (extension/data), AUDIO_DIR ($DATA_DIR/audio/grammar; grammar-audio
# benches its first file).
# The server must run with --dev-mode --no-rate-limit, or most requests are 429s;
# `sync` and `stats-activity` also need dev mode to get a token without OTP.
#
# Needs: cargo install oha.
set -euo pipefail

URL="${URL:-http://127.0.0.1:8080}"
DURATION="${DURATION:-10s}"
CONNECTIONS="${CONNECTIONS:-50}"

cd "$(dirname "$0")/.."

for tool in oha curl; do
    if ! command -v "$tool" >/dev/null; then
        echo "Error: $tool not found." >&2
        exit 1
    fi
done

START=0
SELECTED=()
for arg in "$@"; do
    case "$arg" in
        --start) START=1 ;;
        -h|--help) sed -n '2,14p' "$0"; exit 0 ;;
        *) SELECTED+=("$arg") ;;
    esac
done

if [[ $START == 1 ]]; then
    cargo build --profile server -p server
    TMP="$(mktemp -d)"
    PORT="${URL##*:}"
    ./target/server/yomeru-server --dev-mode --no-rate-limit --port "$PORT" \
        --db "$TMP/bench.db" --data-dir "${DATA_DIR:-extension/data}" \
        >"$TMP/server.log" 2>&1 &
    SERVER_PID=$!
    trap 'kill "$SERVER_PID" 2>/dev/null || true; rm -rf "$TMP"' EXIT
    echo "Started server (pid $SERVER_PID), log: $TMP/server.log"
fi

# Wait up to 30 s for the server: dict loading takes a moment.
for _ in $(seq 60); do
    if curl -fs -o /dev/null "$URL/api/privacy"; then break; fi
    sleep 0.5
done
if ! curl -fsS -o /dev/null "$URL/api/privacy"; then
    echo "Error: server not reachable at $URL" >&2
    [[ $START == 1 ]] && tail -20 "$TMP/server.log" >&2
    exit 1
fi

# 30 quick lookups exceed the 20/s quota, so a 429 means rate limiting is on.
for _ in $(seq 30); do
    code="$(curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Content-Type: application/json' \
        -d '{"words":["食べる"]}' "$URL/api/lookup")"
    if [[ $code == 429 ]]; then
        echo "Warning: rate limiting is active; start the server with --dev-mode --no-rate-limit." >&2
        break
    fi
done

# name | method | path | body
ENDPOINTS=(
    'privacy|GET|/api/privacy|'
    'lookup|POST|/api/lookup|{"words":["食べる","食べ","食","日本語","日本","日"]}'
    'lookup-by-sequence|POST|/api/lookup-by-sequence|{"sequences":[1358280,1464530,1582710]}'
    'lookup-prefix|POST|/api/lookup-prefix|{"text":"たべ","max":30}'
    'search|POST|/api/search|{"texts":["たべる","タベル"],"max":30,"grammar_max":10}'
    'kanji|POST|/api/kanji|{"word":"日本語"}'
    'kanji-parts|POST|/api/kanji-parts|'
    'kanji-by-parts|POST|/api/kanji-by-parts|{"parts":"口木","max":100}'
    'examples|POST|/api/examples|{"word":"食べる","max":5}'
    'grammar|POST|/api/grammar|{"text":"行ってもいいですか","max":8}'
    'grammar-by-sequence|POST|/api/grammar-by-sequence|{"sequences":[1,2,3,4,5]}'
    'grammar-level|POST|/api/grammar-level|{"level":"N5"}'
    'grammar-check|POST|/api/grammar-check|{"id":"te-mo-ii","answer":"行ってもいいですか"}'
    'sentence-words|POST|/api/sentence-words|{"text":"昨日友達と一緒に日本料理を食べに行きました"}'
    'sentence-breakdown|POST|/api/sentence-breakdown|{"text":"昨日友達と一緒に日本料理を食べに行きました"}'
    'sync|POST|/api/sync|{"cards":[],"deletions":[],"reviews":[]}'
    'stats-activity|POST|/api/stats/activity|{"since_ms":0}'
)

# Audio files are named by hash, so bench whichever one exists locally.
AUDIO_DIR="${AUDIO_DIR:-${DATA_DIR:-extension/data}/audio/grammar}"
AUDIO_FILE="$(find -L "$AUDIO_DIR" -name '*.opus' -print -quit 2>/dev/null || true)"
if [[ -n $AUDIO_FILE ]]; then
    ENDPOINTS+=("grammar-audio|GET|/api/grammar-audio/${AUDIO_FILE##*/}|")
fi

# Endpoints that need a Bearer token.
AUTHED=(sync stats-activity)

wanted() {
    [[ ${#SELECTED[@]} == 0 ]] && return 0
    local s
    for s in "${SELECTED[@]}"; do [[ $s == "$1" ]] && return 0; done
    return 1
}

needs_token() {
    local a
    for a in "${AUTHED[@]}"; do [[ $a == "$1" ]] && return 0; done
    return 1
}

TOKEN=""
if wanted sync || wanted stats-activity; then
    resp="$(curl -fsS -X POST -H 'Content-Type: application/json' \
        -d '{"email":"bench@example.com"}' "$URL/api/auth/request")" \
        || { echo "Error: /api/auth/request failed" >&2; exit 1; }
    TOKEN="$(sed -n 's/.*"token":"\([^"]*\)".*/\1/p' <<<"$resp")"
    [[ -z $TOKEN ]] && echo "Warning: no token (server not in dev mode?); authed endpoints will 401." >&2
fi

echo "Target $URL — $DURATION per endpoint, $CONNECTIONS connections"
printf '\n%-20s %10s %9s %9s %9s %9s  %s\n' endpoint req/s p50 p90 p99 max statuses
RESULTS="$(mktemp)"
for entry in "${ENDPOINTS[@]}"; do
    IFS='|' read -r name method path body <<<"$entry"
    wanted "$name" || continue

    args=(--no-tui --output-format json -z "$DURATION" -c "$CONNECTIONS" -m "$method")
    [[ -n $body ]] && args+=(-T application/json -d "$body")
    needs_token "$name" && [[ -n $TOKEN ]] && args+=(-H "Authorization: Bearer $TOKEN")

    oha "${args[@]}" "$URL$path" >"$RESULTS"
    # oha pretty-prints its JSON one key per line: track the section, pick the keys.
    awk -v name="$name" '
        function ms(v) { return v == "null" ? "-" : sprintf("%.2fms", v * 1000) }
        /^  "[^"]+": \{/ { split($0, q, "\""); sec = q[2]; next }
        /^  \}/ { sec = ""; next }
        {
            line = $0; gsub(/[ ",]/, "", line); split(line, kv, ":")
            if (sec == "summary" && kv[1] == "requestsPerSec") rps = sprintf("%.0f", kv[2])
            if (sec == "summary" && kv[1] == "slowest") max = ms(kv[2])
            if (sec == "latencyPercentiles" && kv[1] ~ /^p(50|90|99)$/) p[kv[1]] = ms(kv[2])
            if (sec == "statusCodeDistribution") codes = codes (codes == "" ? "" : " ") kv[1] "×" kv[2]
        }
        END { printf "%-20s %10s %9s %9s %9s %9s  %s\n", name, rps, p["p50"], p["p90"], p["p99"], max, codes }
    ' "$RESULTS"
done
rm -f "$RESULTS"
if [[ -z $AUDIO_FILE ]] && wanted grammar-audio; then
    echo "Skipped grammar-audio: no .opus under $AUDIO_DIR." >&2
fi
