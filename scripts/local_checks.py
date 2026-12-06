#!/usr/bin/env python3
"""Local, toolchain-free sanity checks for MadarForge.

The development sandbox cannot run `cargo`; these checks catch the mistakes that
would otherwise cost a full CI round-trip:

* Intel HEX test vectors must have valid checksums;
* no stray `format!` without arguments;
* markdown links to repository files must resolve;
* workflow YAML must have unique step names per job;
* every documented CLI command must exist in the binary.

Not a substitute for compilation — just a cheap pre-flight.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def check_hex_vectors() -> list[str]:
    problems = []
    for path in (ROOT / "crates").rglob("*.rs"):
        lines = path.read_text().splitlines()
        for index, line in enumerate(lines):
            # Records used deliberately to prove checksum detection are exempt.
            context = " ".join(lines[max(0, index - 4) : index + 5]).lower()
            if "checksum" in context and "detect" in context:
                continue
            for lit in re.findall(r'"(:[0-9A-Fa-f]{10,}[^"]*)"', line):
                for record in lit.split("\\n"):
                    record = record.strip()
                    if not record.startswith(":"):
                        continue
                    try:
                        data = bytes.fromhex(record[1:])
                    except ValueError:
                        problems.append(f"{path.name}: unparsable record {record}")
                        continue
                    if sum(data) & 0xFF:
                        problems.append(f"{path.name}: bad checksum {record}")
    return problems


def check_useless_format() -> list[str]:
    problems = []
    for path in (ROOT / "crates").rglob("*.rs"):
        for line_no, line in enumerate(path.read_text().splitlines(), 1):
            if re.search(r'format!\("\{[A-Za-z_][A-Za-z0-9_]*\}"\)', line):
                problems.append(f"{path}:{line_no}: useless format!")
    return problems


def check_markdown_links() -> list[str]:
    problems = []
    for path in list(ROOT.rglob("*.md")):
        if "target" in path.parts or ".git" in path.parts:
            continue
        for target in re.findall(r"\]\((\.{0,2}/?[\w./-]+\.md)\)", path.read_text()):
            if target.startswith("http"):
                continue
            resolved = (path.parent / target).resolve()
            if not resolved.is_file():
                problems.append(f"{path.relative_to(ROOT)} -> missing {target}")
    return problems


def check_workflow_steps() -> list[str]:
    problems = []
    for path in (ROOT / ".github" / "workflows").glob("*.yml"):
        text = path.read_text()
        for job in re.split(r"\n  (?=\w[\w-]*:)", text)[1:]:
            steps = re.findall(r"      - name: (.*)", job)
            dupes = {s for s in steps if steps.count(s) > 1}
            for d in dupes:
                problems.append(f"{path.name}: duplicate step name {d!r}")
    return problems


def check_cli_commands() -> list[str]:
    problems = []
    main = (ROOT / "crates/madarforge-cli/src/main.rs").read_text()
    implemented = set(re.findall(r'^\s+"([a-z-]+)" => cmd_', main, re.M))
    for doc in [ROOT / "README.md", ROOT / "docs" / "TESTING.md", ROOT / "INSTALLATION.md"]:
        if not doc.is_file():
            continue
        for cmd in set(re.findall(r"madarforge ([a-z-]+)", doc.read_text())):
            if cmd not in implemented and cmd not in {"—", "is", "run", "will", "build", "and"}:
                problems.append(f"{doc.name}: documents unknown command {cmd!r}")
    return problems


def check_pinned_actions() -> list[str]:
    """Every `uses:` in a workflow must be pinned to a 40-char commit SHA."""
    problems = []
    for path in sorted(Path(".github/workflows").glob("*.yml")):
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            stripped = line.strip()
            if not stripped.startswith("- uses:") and not stripped.startswith("uses:"):
                continue
            target = stripped.split("uses:", 1)[1].strip()
            if target.startswith("./"):
                continue
            if "@" not in target:
                problems.append(f"{path}:{number}: action without a ref: {target}")
                continue
            _, _, ref = target.partition("@")
            ref = ref.split()[0]
            if len(ref) != 40 or any(c not in "0123456789abcdef" for c in ref):
                problems.append(
                    f"{path}:{number}: action not pinned to a commit SHA: {target}"
                )
    return problems


CHECKS = {
    "hex-vectors": check_hex_vectors,
    "useless-format": check_useless_format,
    "markdown-links": check_markdown_links,
    "workflow-steps": check_workflow_steps,
    "cli-commands": check_cli_commands,
    "pinned-actions": check_pinned_actions,
}


def main() -> int:
    selected = sys.argv[1:] or list(CHECKS)
    failed = False
    for name in selected:
        problems = CHECKS[name]()
        status = "ok" if not problems else f"{len(problems)} problem(s)"
        print(f"[{name}] {status}")
        for p in problems:
            print(f"    {p}")
        failed = failed or bool(problems)
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
