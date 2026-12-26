#!/bin/sh
set -eu
DIR="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM
swiftc -swift-version 5 "$DIR/Rustify/RustService.swift" "$DIR/Rustify/Models.swift" \
  "$DIR/Tests/AccountBoundaryTests.swift" -o "$TMP/account-boundary-tests"
"$TMP/account-boundary-tests"
