#!/usr/bin/env python3
"""Gate the build on measured line coverage.

Usage: coverage_gate.py <coverage.json> <minimum-percent>

Reads the JSON emitted by `cargo llvm-cov --summary-only --json` and exits
non-zero when total line coverage is below the threshold. Per-crate figures are
printed so a regression is attributable to a crate, not to "the repo".
"""

from __future__ import annotations

import json
import sys

CRATES = [
    ("core", "madarforge-core"),
    ("toolchain", "madarforge-toolchain"),
    ("avr", "madarforge-avr"),
    ("schematic", "madarforge-schematic"),
    ("avr-sim", "madarforge-avr-sim"),
    ("cli", "madarforge-cli"),
]


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print("usage: coverage_gate.py <coverage.json> <minimum-percent>", file=sys.stderr)
        return 2
    path, threshold_text = argv[1], argv[2]
    threshold = float(threshold_text)

    with open(path, encoding="utf-8") as handle:
        report = json.load(handle)

    data = report["data"][0]
    total = data["totals"]["lines"]["percent"]
    print(f"workspace line coverage: {total:.2f}% (gate {threshold:.0f}%)")
    print(f"::warning title=COVERAGE::workspace line coverage {total:.2f}%")

    for label, crate in CRATES:
        for entry in data["files"]:
            if f"/{crate}/" in entry["filename"]:
                percent = entry["summary"]["lines"]["percent"]
                print(f"  {label:10s} {percent:6.2f}%")
                break

    if total < threshold:
        print(
            f"::error title=COVERAGE-GATE::workspace line coverage {total:.2f}% "
            f"is below the {threshold:.0f}% gate"
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
