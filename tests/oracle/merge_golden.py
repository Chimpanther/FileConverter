#!/usr/bin/env python3
"""Join oracle cases with oracle results into tests/golden/<op>.json."""

import collections
import json
import pathlib
import sys

golden = pathlib.Path(__file__).resolve().parents[1] / "golden"
grouped = collections.defaultdict(list)
for cases_path, results_path in zip(sys.argv[1::2], sys.argv[2::2]):
    cases = json.loads(pathlib.Path(cases_path).read_text(encoding="utf-8"))
    results = json.loads(pathlib.Path(results_path).read_text(encoding="utf-8-sig"))
    for case in cases:
        # Host-specific harness arguments are not part of the recorded case.
        case.pop("fixtures", None)
        case.pop("keep_outputs", None)
        grouped[case["op"]].append({**case, "expected": results[case["id"]]})

golden.mkdir(exist_ok=True)
for op, entries in sorted(grouped.items()):
    text = json.dumps(entries, ensure_ascii=False, indent=1, sort_keys=False)
    (golden / f"{op}.json").write_text(text + "\n", encoding="utf-8", newline="\n")
    print(f"{op}: {len(entries)}")
