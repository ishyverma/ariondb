// Made by make_data.py. Every answer here came from ArionDB.
window.ARION = {
 "days": [
  {
   "day": "Mon",
   "text": "On the monthly plan",
   "replaces": null,
   "known": [
    0
   ]
  },
  {
   "day": "Tue",
   "text": "Asked for a refund",
   "replaces": null,
   "known": [
    1,
    0
   ]
  },
  {
   "day": "Wed",
   "text": "Refund is with finance",
   "replaces": 1,
   "known": [
    2,
    0
   ]
  },
  {
   "day": "Thu",
   "text": "Moved to annual plan",
   "replaces": 0,
   "known": [
    3,
    2
   ]
  },
  {
   "day": "Fri",
   "text": "Refund approved",
   "replaces": 2,
   "known": [
    4,
    3
   ]
  }
 ],
 "cases": {
  "support": [
   {
    "scope": "maya",
    "text": "Maya asked for a $900 refund.",
    "words": 1,
    "path": [
     "Maya"
    ]
   },
   {
    "scope": "help",
    "text": "Refunds\n\nRefunds over $500 need a manager.",
    "words": 2,
    "path": [
     "Refunds"
    ]
   },
   {
    "scope": "maya",
    "text": "Priya: away until Monday.",
    "words": null,
    "path": [
     "Maya",
     "reports_to",
     "Priya"
    ]
   }
  ],
  "assistant": [
   {
    "scope": "sam",
    "text": "Sam's office is in King's Cross.",
    "words": 1,
    "path": [
     "Sam"
    ]
   }
  ],
  "assistant_then": [
   {
    "scope": "sam",
    "text": "Sam's office is in Shoreditch.",
    "words": 1,
    "path": [
     "Sam"
    ]
   }
  ],
  "code": [
   {
    "scope": "code",
    "text": "Error E42\n\nThe ledger is locked. Restart its worker.",
    "words": 1,
    "path": [
     "Ledger"
    ]
   },
   {
    "scope": "code",
    "text": "On call this week: Priya.",
    "words": null,
    "path": [
     "Ledger",
     "<-owns",
     "Payments team"
    ]
   }
  ],
  "hr": [
   {
    "scope": "team",
    "text": "role: Manager; band: M1",
    "words": 1,
    "path": []
   }
  ],
  "not_hr": []
 },
 "receipt": {
  "audit_hash": "4341bc2b263b0760c520bc3079fde50180f5518f52e2e82f5f8943cad3eb82a0",
  "audit_index": 35,
  "commitment": "dd333628e06216f901db15d4f34242b800c1a01e66f0e37d7f9d1bdefac79ee4",
  "forgotten_at": 1798703235774,
  "nonce": "f541dde4ce3aadb4cbc29f3784d06d86942b3e9f5e020c6281046146c5d82fc8",
  "scope_id": 1
 },
 "gone": "scope_not_found",
 "files": [
  ".wal",
  "AUDIT",
  "KEYS",
  "LOCK",
  "MANIFEST"
 ]
};
