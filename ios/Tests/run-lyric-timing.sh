#!/bin/sh
set -eu
DIR="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM
swiftc "$DIR/Rustify/Models.swift" "$DIR/Rustify/LyricTiming.swift" "$DIR/Tests/LyricTimingTests.swift" -o "$TMP/lyric-timing-tests"
"$TMP/lyric-timing-tests"
