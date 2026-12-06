# Contributing to MadarForge

Thanks for considering it. This project has a small number of firm rules, and
they exist because each one was learned from a real defect in this repository.

## Before you write code

- Read [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for crate boundaries. New
  crates are added only for a genuine ownership boundary, not for tidiness.
- Read [`docs/TESTING.md`](docs/TESTING.md). A test that has not been executed is
  not a passing test, and a change that has not run in CI is not verified.
- Check [`docs/ROADMAP.md`](docs/ROADMAP.md) — features outside the current phase
  are not rejected on merit, they are simply not this phase.

## Non-negotiable rules

1. **No fake functionality.** No placeholder that looks operational, no stub that
   returns a plausible value, no screenshot presented as a working feature. If
   something is incomplete, it is labeled incomplete in code, docs and UI.
2. **Claims need evidence.** A component is drawable, electrically valid,
   simulatable or hardware-verified — in that order, never conflated. If you
   cannot point to an executed test, do not claim support.
3. **Safe Rust by default.** `unsafe` is denied across the workspace. The single
   exception (`madarforge-toolchain::sys`) carries a written safety argument; new
   `unsafe` needs an equally specific justification and review.
4. **No shell.** External tools receive an argv vector. `Command::new("sh")` in
   production code is a review blocker. (Tests may use `sh` as the program under
   test, never to build tool command lines.)
5. **Bounded everything.** Every child process has a timeout, bounded output and
   a sanitized environment. A new process call without these is incomplete.
6. **No implicit hardware access.** Never flash, never write fuses, never require
   root without an explicit, printed, user-initiated action.
7. **No invented numbers.** Benchmark and coverage figures come from a run you can
   point at.

## Workflow

```bash
git checkout -b feature/your-thing
# ... changes ...
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
python3 scripts/local_checks.py
git commit -m "area: imperative subject line"
```

Open a pull request against `main`. The description should say what was run and
what the result was — "tests pass" without the command that produced it is not a
verification.

## Commit messages

Imperative subject, one line, optional scope:

```
fix(erc): a pin is wired only when its net holds more than the pin itself
test(detect): assert toolchain facts that do not depend on the host
ci: read the JSON coverage summary instead of guessing table columns
```

If the change is not self-evident, the body explains *why*, and mentions the
symptom that motivated it. "Fix bug" is not a commit message.

## Tests

- Prefer asserting a property that holds on any machine. A test that says
  "avr-gcc is missing" fails on a developer laptop that has it — and has, here.
- Deterministic fixtures over wall-clock waits. Where a real engine is needed,
  assert *what it reported* rather than what you hoped it would do.
- Add a negative control when a check could pass vacuously.

## Documentation

Docs live in `docs/` and are part of the definition of done. If you add a rule,
a code, or a limitation, it goes in the relevant document in the same pull
request. `python3 scripts/local_checks.py markdown-links` must pass.

Please avoid claiming in prose what the code does not do. If a section describes
an unimplemented feature, it says so under "Not implemented".

## Licensing

Contributions are accepted under GPL-3.0-or-later, the project license. By
submitting a pull request you confirm you have the right to license the code that
way and that it is clean-room: public datasheets and open-source references only,
no proprietary vendor assets, no decompiled binaries.

## Reporting bugs

Include: the command you ran, the output, your `madarforge doctor` report, and the
tool versions (`avr-gcc --version`, `simavr --version`). For simulation problems,
say whether pin tracing was reported available — that single fact explains most
differences between engines.
