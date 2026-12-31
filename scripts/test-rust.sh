#!/bin/sh
# Builds once, then runs the independent Rust suites side by side.
cd "$(dirname "$0")/.." || exit 1
cargo test --no-run -q || exit 1
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
run() { name=$1; shift; { cargo test -q "$@" >"$out/$name" 2>&1; echo $? >"$out/$name.code"; } & }
run unit -p ariondb --lib
run database -p ariondb --test db
run conformance -p ariondb --test conformance
run crash -p ariondb --test crash
run cli -p ariondb-cli
wait
cargo test -q -p ariondb --doc >"$out/docs" 2>&1; echo $? >"$out/docs.code"
fail=0
for s in unit database conformance crash cli docs; do
  if [ "$(cat "$out/$s.code")" = 0 ]; then echo "ok    $s: $(grep -h 'test result' "$out/$s" | grep -v ' 0 passed' | cut -d. -f2 | tr '\n' ' ')"
  else echo "FAIL  $s"; cat "$out/$s"; fail=1; fi
done
exit $fail
