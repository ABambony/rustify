#!/usr/bin/env bash
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cd "$here"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$here/build/host}"
cargo test --locked --offline --manifest-path "$here/Cargo.toml"
cargo build --release --locked --offline --manifest-path "$here/Cargo.toml"
work="$(mktemp -d "${TMPDIR:-/tmp}/rustify-ffi.XXXXXXXX")"
trap 'rm -rf "$work"' EXIT
case "$(uname -s)" in
  Darwin) sys=(-framework Security -framework CoreFoundation -liconv) ;;
  Linux)  sys=(-ldl -lpthread -lm -lrt -lutil) ;;
  *) echo "Native C smoke requires macOS or Linux" >&2; exit 2 ;;
esac
"${CC:-cc}" -std=c11 -Wall -Wextra -Werror -I"$here/include" "$here/tests/ffi.c" \
   "$CARGO_TARGET_DIR/release/librustify_ios_core.a" "${sys[@]}" -o "$work/ffi"
"$work/ffi"
