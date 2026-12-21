#!/usr/bin/env bash
# Checks the generated declarations with TypeScript's own language service.
# Usage: tests/typescript.sh <folder of the typescript package> <folder of @types/google-apps-script>
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd -W 2>/dev/null || pwd)
out="$here/target/typescript-check"
rm -rf "$out"
mkdir -p "$out/node_modules/@types"
cp -r "$2" "$out/node_modules/@types/google-apps-script"
TYPINGS_OUT="$out" cargo test --manifest-path "$here/Cargo.toml" --lib -- --ignored write_for_typescript >/dev/null
cp "$here/tests/typescript/"*.js "$out/"
run=$(command -v node || command -v bun)
"$run" "$here/tests/typescript.cjs" "$1" "$out"
