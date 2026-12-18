#!/usr/bin/env bash
# Read-only stats of a yomeru-server database.
# Usage: db-stats.sh [-u] [-c EMAIL|USER_ID] [path/to/yomeru.db]
#   -u  list users    -c  list one user's cards    (default: overall stats)
set -euo pipefail

usage() {
    echo "Usage: ${0##*/} [-u] [-c EMAIL|USER_ID] [path/to/yomeru.db]"
    echo "  -u  list users    -c  list one user's cards    (default: overall stats)"
}
mode=stats
while getopts 'uc:h' opt; do
    case $opt in
        u) mode=users ;;
        c) mode=cards; who="${OPTARG//\'/\'\'}" ;;
        h) usage; exit ;;
        *) usage >&2; exit 2 ;;
    esac
done
shift $((OPTIND - 1))
db="${1:-./yomeru.db}"
[[ -f $db ]] || { echo "no such file: $db" >&2; exit 1; }
q() { sqlite3 -readonly -header -column "$db"; }

users_sql="SELECT u.id, u.email,
       (SELECT count(*) FROM cards c WHERE c.email = u.email) AS cards,
       (SELECT count(*) FROM reviews r WHERE r.user_id = u.id AND r.kind = 0) AS reviews,
       (SELECT count(*) FROM reviews r WHERE r.user_id = u.id AND r.kind = 1) AS drills,
       (SELECT datetime(max(reviewed_ms) / 1000, 'unixepoch') FROM reviews r WHERE r.user_id = u.id) AS last_answer,
       (SELECT count(*) FROM sessions s WHERE s.user_id = u.id AND s.expires_at > unixepoch()) AS sessions
FROM users u ORDER BY u.id;"

if [[ $mode == users ]]; then
    q <<<"$users_sql"
    exit
fi

if [[ $mode == cards ]]; then
    q <<SQL
SELECT c.id, c.status, c.state, c.reps, c.lapses,
       round(c.stability, 1) AS stab,
       datetime(c.due_ms / 1000, 'unixepoch') AS due,
       datetime(c.last_review_ms / 1000, 'unixepoch') AS last_review,
       date(c.added_ms / 1000, 'unixepoch') AS added
FROM cards c JOIN users u ON u.email = c.email
WHERE u.email = '$who' OR CAST(u.id AS TEXT) = '$who'
ORDER BY c.added_ms;
SQL
    exit
fi

q <<SQL
.print '== Size'
SELECT page_count * page_size / 1024 / 1024.0 AS size_mb,
       freelist_count * page_size / 1024 / 1024.0 AS free_mb
FROM pragma_page_count, pragma_page_size, pragma_freelist_count;

.print "\n== Row counts"
SELECT 'users' AS tbl, count(*) AS n FROM users
UNION ALL SELECT 'sessions (live)', count(*) FROM sessions WHERE expires_at > unixepoch()
UNION ALL SELECT 'cards', count(*) FROM cards
UNION ALL SELECT 'reviews', count(*) FROM reviews
UNION ALL SELECT 'deletions', count(*) FROM deletions
UNION ALL SELECT 'settings', count(*) FROM settings
UNION ALL SELECT 'otps', count(*) FROM otps;

.print "\n== Cards by kind / status"
SELECT substr(id, 1, instr(id, ':') - 1) AS kind, status, count(*) AS n
FROM cards GROUP BY 1, 2 ORDER BY n DESC;

.print "\n== Users"
$users_sql

.print "\n== Answers per day (last 14 days)"
SELECT date(reviewed_ms / 1000, 'unixepoch') AS day,
       sum(kind = 0) AS reviews, sum(kind = 1) AS drills,
       count(DISTINCT user_id) AS users
FROM reviews
WHERE reviewed_ms >= (unixepoch() - 14 * 86400) * 1000
GROUP BY day ORDER BY day DESC;

.print "\n== Rating distribution (reviews)"
SELECT rating, count(*) AS n,
       round(100.0 * count(*) / sum(count(*)) OVER (), 1) AS pct
FROM reviews WHERE kind = 0 GROUP BY rating ORDER BY rating;

.print "\n== Sync clock"
SELECT * FROM sync_meta;
SQL
