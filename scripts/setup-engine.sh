#!/bin/sh
# Fetches the pinned engine revision into vendor/engine and applies our patch.
# The engine has no license, so its sources are never committed here.
# Usage: scripts/setup-engine.sh [--force]   (ENGINE_SOURCE overrides the URL)
set -eu

rev=8f37858e966d8d64818e8bed6ce0f2e5a2f2b967
source=${ENGINE_SOURCE:-https://github.com/oeinoeingames/Engine.git}
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
dir=$root/vendor/engine
patch=$root/patches/engine-gpu-hook.patch

if [ ! -d "$dir/.git" ]; then
    git -c core.autocrlf=false clone --quiet --no-checkout "$source" "$dir"
    git -C "$dir" config core.autocrlf false
    git -C "$dir" -c advice.detachedHead=false checkout --quiet "$rev"
fi
head=$(git -C "$dir" rev-parse HEAD)
if [ "$head" != "$rev" ]; then
    echo "vendor/engine is at $head, expected $rev. Delete vendor/engine and run again." >&2
    exit 1
fi

if [ "${1:-}" = "--force" ]; then
    git -C "$dir" reset --quiet --hard "$rev"
    git -C "$dir" clean --quiet -fd
fi
if [ -z "$(git -C "$dir" status --porcelain)" ]; then
    git -C "$dir" apply --whitespace=nowarn "$patch"
    echo "engine $rev ready (patch applied)"
elif git -C "$dir" apply --reverse --check "$patch"; then
    echo "engine $rev ready (patch already applied)"
else
    echo "vendor/engine has local edits that differ from the patch. Re-run with --force to discard them." >&2
    exit 1
fi
