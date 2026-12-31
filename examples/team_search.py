"""Search a team's files. Everyone sees the handbook; only HR sees the salaries."""
import tempfile
from pathlib import Path

import ariondb

HANDBOOK = """# On call

## Rotation

The on-call engineer changes every Monday at 10:00.

## Error E42

E42 means the ledger is locked. Restart the ledger worker, then run the check again.
"""
SALARIES = "role,band\nEngineer,L4: 90-120k\nManager,M1: 120-150k\n"


def texts(hits):
    return [h["memory"]["text"].replace("\n\n", " | ") for h in hits] or ["(nothing)"]


with tempfile.TemporaryDirectory() as folder, ariondb.open(f"{folder}/team.arion", "a long passphrase") as db:
    # Markdown, text, PDF, Word, CSV and TSV files all work the same way.
    files = Path(folder)
    (files / "handbook.md").write_text(HANDBOOK)
    (files / "salaries.csv").write_text(SALARIES)
    db.add_file("team", files / "handbook.md", name="handbook.md", readers=["*"], metadata={"kind": "guide"})
    db.add_file("team", files / "salaries.csv", name="salaries.csv", readers=["group:hr"], metadata={"kind": "table"})

    # `principals` holds the person and their groups.
    sam, hana = ["sam"], ["hana", "group:hr"]

    print("Sam asks about error E42:")
    print("  ", *texts(db.recall("team", "E42", principals=sam, all_words=True)))

    print("\nSam asks about the manager band:")
    print("  ", *texts(db.recall("team", "manager band", principals=sam, all_words=True)))

    print("\nHana, from HR, asks the same, in tables only:")
    print("  ", *texts(db.recall("team", "manager band", principals=hana, filter={"kind": "table"})))

    print("\nFiles Sam can see: ", [d["name"] for d in db.documents("team", principals=sam)])
    print("Files Hana can see:", [d["name"] for d in db.documents("team", principals=hana)])

    # A new version replaces the old one in one step.
    db.add_document("team", "handbook.md", HANDBOOK.replace("Monday at 10:00", "Tuesday at 9:00"), readers=["*"])
    hits = db.recall("team", "When does the on-call engineer change?", principals=sam, k=1)
    print("\nAfter the handbook changed, a prompt ready for your model:\n")
    print(db.prompt("When does the on-call engineer change?", hits))
