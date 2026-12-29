#!/bin/bash
# Runs a command in a checkout of a commit, apart from the working copy. It
# keeps its own build, so only what differs is built again.
# Usage: at-commit.sh COMMIT COMMAND…
set -e
repo=$(cd "$(dirname "$0")/../../.." && pwd)
rev=$(git -C "$repo" rev-parse --verify "${1:?usage: at-commit.sh COMMIT COMMAND…}^{commit}")
shift
dir=$HOME/.cache/yomeru-sentence/checkout
[ -d "$dir" ] || git clone -q --shared --no-checkout "$repo" "$dir"
git -C "$dir" checkout -q --force --detach "$rev"
export EXAMPLES_UTF=$repo/examples.utf
cd "$dir"
exec "$@"
