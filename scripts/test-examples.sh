#!/bin/sh
# Runs every example that needs no model server. Run scripts/test-bindings.sh once first.
cd "$(dirname "$0")/.." || exit 1
fail=0
check() {
  name=$1; shift
  if out=$("$@" 2>&1); then echo "ok    $name"; else echo "FAIL  $name"; echo "$out"; fail=1; fi
}
for f in quickstart personal_assistant team_search support_agent; do
  check "$f.py" bindings/python/.venv/bin/python "examples/$f.py"
done
check quickstart.mjs node examples/quickstart.mjs
check cross_language.sh examples/cross_language.sh
exit $fail
