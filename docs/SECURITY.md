# Security

MadarForge executes external tools, opens project files, and can write to AVR
hardware. Those are the risk surfaces, and this document states how each is
contained.

## Threat model

| Asset | Threat | Mitigation |
|---|---|---|
| The developer's machine | command injection via project names, paths, or tool names | no shell, argv vectors only |
| The developer's machine | malicious project file escaping the project directory | path containment checks, relative paths only |
| Built artifact | flashing the wrong or empty file | canonicalised path under `build/`, non-empty check, explicit consent |
| The board | bricking via fuse write | separate consent flag, validated fuse format |
| CPU/memory | runaway compiler or simulator | timeout, process-group kill, bounded output, bounded channels |
| Logs | leaking environment secrets | child processes get a minimal, explicit environment |
| Supply chain | tag movement in CI dependencies | every action pinned to a commit SHA |

## Process execution

All external commands go through `madarforge-toolchain::run::run_command`:

- **No shell.** Arguments are a `&[String]` passed directly to `Command::args`.
  A filename containing `; rm -rf /` is one argument and stays one argument —
  there is a test that asserts exactly this.
- **Bounded time.** On timeout the child gets its own **process group** and the
  whole group is `SIGKILL`ed. Killing only the direct child left `cc1` and other
  compiler helpers alive, holding pipes open; that was an observed stall, not a
  theoretical one.
- **Bounded output.** Each stream is captured up to a limit, and the excess is
  drained and discarded so the child can never block on a full pipe.
- **Sanitized environment.** `env_clear()` then `PATH`, `LC_ALL=C`, `LANG=C`.
  Nothing else from the parent process is inherited.
- **Spawn race handled.** `execve` returns `ETXTBSY` when any process holds the
  file open for writing; freshly written helper scripts retry briefly (bounded)
  instead of failing intermittently.

The single `unsafe` in the workspace is the `kill(2)` call that signals the
process group. It is isolated in `madarforge-toolchain::sys`, documented with its
safety contract, and the crate otherwise denies `unsafe_code`.

## Paths and project files

- Project manifests store **relative** paths only.
- `paths::from_project_string` rejects absolute paths and `..` traversal.
- `paths::contained_join` resolves and verifies containment under the project
  root before any read or write.
- Flashing canonicalises both the artifact and the build directory and refuses
  an artifact outside `build/`.
- Saves are atomic (temporary file in the same directory, then rename), so a
  crash cannot truncate an existing project or schematic.

## Hardware

- **Nothing is flashed implicitly.** `ProgramRequest.confirmed` must be set by an
  explicit `--yes`.
- **Verification is on by default.** `avrdude -V` disables the read-back, so it
  appears only for `--no-verify`.
- **Fuses require a second consent** (`--yes-fuses`), and the byte format is
  validated before use.
- **The full command is printed before execution** — device, port, artifact and
  every `-U` argument.
- **Udev rules are installed but not enabled.** Granting device permissions is
  the user's decision.
- **Nothing runs as root** and no package is installed by the application.

## Plugins

No plugin runtime ships yet. The contract is already fixed for when it does: a
plugin must declare `id`, `version`, `permissions` and `license`, and it will
only ever receive the capabilities it declared. A plugin that cannot state its
license does not load.

## CI and supply chain

- Every GitHub Action is pinned to a 40-character commit SHA with a version
  comment; `scripts/local_checks.py::pinned-actions` fails the local run if one
  is not.
- Workflows declare least-privilege permissions (`contents: read`).
- No secrets are required by any workflow, so none can leak into logs.
- Dependencies are ordinary crates.io releases recorded in `Cargo.lock`; the
  SBOM and license inventory live in `docs/THIRD_PARTY.md`.

## Reporting a vulnerability

Open a private security advisory on the repository rather than a public issue.
Please include a reproducer. Do not test against hardware you do not own.

## What is explicitly out of scope

- Sandboxing third-party firmware. Firmware is *your* code, and simavr runs it
  in-process on your machine — the same trust you give any program you build.
- Protecting against a malicious `avr-gcc` on your `PATH`. Detection reports the
  path it used; verifying your system toolchain is your responsibility.
