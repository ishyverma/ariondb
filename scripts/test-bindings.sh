#!/bin/sh
# Builds every binding with one cargo call, then tests the three languages side by side.
cd "$(dirname "$0")/.." || exit 1
set -e
[ -d bindings/python/.venv ] || uv venv -q bindings/python/.venv
uv pip install -q --python bindings/python/.venv/bin/python maturin pytest
. bindings/python/.venv/bin/activate
(cd bindings/python && maturin develop --release -q)
cargo build --release -q -p ariondb-ffi -p ariondb-node -p ariondb-cli
(cd bindings/node && npm run -s build)
set +e
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
(cd bindings/python && pytest -q tests >"$out/python" 2>&1; echo $? >"$out/python.code") &
(cd bindings/node && npm test -s >"$out/node" 2>&1; echo $? >"$out/node.code") &
(cd bindings/go && go vet ./... >"$out/go" 2>&1 && go test -count=1 ./... >>"$out/go" 2>&1; echo $? >"$out/go.code") &
wait
fail=0
for s in python node go; do
  if [ "$(cat "$out/$s.code")" = 0 ]; then echo "ok    $s: $(grep -E 'passed|^. pass|^ok' "$out/$s" | tr '\n' ' ')"
  else echo "FAIL  $s"; cat "$out/$s"; fail=1; fi
done
exit $fail
