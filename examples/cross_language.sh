#!/bin/sh
# One database, three languages: Python writes, Go reads, TypeScript forgets,
# and then nobody can read it. Run scripts/test-bindings.sh once before this.
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
export ARION_DEMO="$(mktemp -d)/demo.arion" ARION_KEY="demo passphrase"
py="$root/bindings/python/.venv/bin/python"

"$py" - <<'PY'
import os, ariondb
with ariondb.open(os.environ["ARION_DEMO"], os.environ["ARION_KEY"]) as db:
    db.remember("ana", "Ana is allergic to peanuts", entities=["Ana"])
print("python      remembered: Ana is allergic to peanuts")
PY
(cd "$root/bindings/go" && go run ./internal/demo)
node --input-type=module - <<JS
import { Db } from "$root/bindings/node/index.js";
const db = await Db.open(process.env.ARION_DEMO, process.env.ARION_KEY);
const receipt = await db.forgetScope("ana");
console.log("typescript  forgot it; receipt valid:", await db.verifyReceipt(receipt, "ana"));
await db.close();
JS
"$py" - <<'PY'
import os, ariondb
with ariondb.open(os.environ["ARION_DEMO"], os.environ["ARION_KEY"]) as db:
    try:
        db.recall("ana", "allergic", principals=["ana"])
    except ariondb.ArionError as e:
        print("python      recall now fails:", e.code)
PY
