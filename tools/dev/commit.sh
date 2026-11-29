#!/usr/bin/env bash
# Stages everything, scans what is new for things that must not be published,
# commits and pushes.
#
# usage: bash tools/dev/commit.sh "message"
#
# A push to main publishes a test build, and the message becomes its release
# notes. Put "[skip ci]" in the message to push without CI.
#
# COMMIT_TRAILERS, if set, is added to the end of the message.
#
# Personal strings (such as an email address or a real name) are listed in
# .git/info/private-patterns, one extended regular expression on each line.
# That file is never committed. Nothing is committed without it.
set -euo pipefail
cd "$(dirname "$0")/../.."
message=${1:?usage: commit.sh \"message\"}

private=$(git rev-parse --git-path info/private-patterns)
if [ ! -s "$private" ] || grep -q '^[[:space:]]*$' "$private"; then
    echo "Missing, empty or has blank lines: $private (see the top of this script)." >&2
    exit 2
fi

git add -A

binaries=$(git diff --cached --numstat --diff-filter=AM | awk '$1 == "-" {print $3}' |
    grep -v -E '\.png$|^packaging/art/(opendc\.(ico|icns)|wizard(-small)?(@2x)?\.bmp)$|^crates/opendc-sim/tests/saves/[0-9]+\.(sav|expect)$|^crates/opendc-audio/tests/beep\.ogg$' || true)
if [ -n "$binaries" ]; then
    printf 'Unexpected binary files:\n%s\n' "$binaries" >&2
    exit 2
fi

added() { git diff --cached -U0 "$@" | grep '^+' || true; }

# Private strings and paths on this computer, looked for in every file, in file
# names and in the message.
hits=$({ added; git diff --cached --name-only; printf '%s\n' "$message"; } |
    grep -n -i -E -e "$HOME/" -e '/tmp/claude[-]' -f "$private" || true)
# Words that often mean a credential. This script names them, so it is left out.
words=$(added -- . ':(exclude)tools/dev/commit.sh' |
    grep -n -i -E 'secret|BEGIN [A-Z ]*KEY|ghp_|github_pat_|token' |
    grep -v -x -E '[0-9]+:\+ +GH_TOKEN: \$\{\{ github\.token \}\}' || true)
if [ -n "$hits$words" ]; then
    echo "Scan hits. Nothing was committed:" >&2
    printf '%s\n%s\n' "$hits" "$words" | sed '/^$/d' >&2
    exit 2
fi

# For checking by eye: the game's own text may well say "password".
added -- . ':(exclude)tools/dev/commit.sh' | grep -i -n 'password' | head || true

if [ -n "${COMMIT_TRAILERS:-}" ]; then
    message=$(printf '%s\n\n%s' "$message" "$COMMIT_TRAILERS")
fi
git commit -q -F - <<<"$message"
git push -q origin main
git log --oneline | head -1
