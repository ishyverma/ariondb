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
 "asks": [
  {
   "question": "Can Maya get a refund?",
   "hits": [
    {
     "scope": "maya",
     "text": "Maya asked for a refund on 30 September.",
     "words": 1,
     "path": [
      "Maya"
     ]
    },
    {
     "scope": "company_docs",
     "text": "Refunds\n\nRefunds are available within 30 days. Annual plans are refunded pro rata.",
     "words": 2,
     "path": [
      "Refunds"
     ]
    }
   ]
  },
  {
   "question": "What does E42 mean?",
   "hits": [
    {
     "scope": "company_docs",
     "text": "Error E42\n\nThe ledger is locked. Restart the ledger worker.",
     "words": 1,
     "path": [
      "Ledger"
     ]
    }
   ]
  },
  {
   "question": "Can Maya's manager approve this?",
   "hits": [
    {
     "scope": "maya",
     "text": "Maya asked for a refund on 30 September.",
     "words": 1,
     "path": [
      "Maya"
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
   ]
  }
 ],
 "people": [
  {
   "name": "Sam, engineer",
   "principals": [
    "sam"
   ],
   "files": [
    "handbook.md"
   ],
   "hits": []
  },
  {
   "name": "Hana, HR",
   "principals": [
    "hana",
    "group:hr"
   ],
   "files": [
    "handbook.md",
    "salaries.csv"
   ],
   "hits": [
    "role: Engineer; band: L4\n\nrole: Manager; band: M1"
   ]
  }
 ],
 "receipt": {
  "audit_hash": "61c58bee3bbb0b29ab5890f21f2cf681f9465ae0344bcd8ff4d269e02a0b38f6",
  "audit_index": 33,
  "commitment": "8f7ce7be024f44c21becc51b8ff52d370b845f633767dc0e43be5bbb5a9391c3",
  "forgotten_at": 1798703042073,
  "nonce": "b62fb339032b4a0668e6799f6abbe8a22c9f9b5a5bd9d29b6aceee4676b86993",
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
