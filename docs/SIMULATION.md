# Simulation

MadarForge simulates **real firmware** with [simavr](https://github.com/buserror/simavr),
executed as a child process. There is no built-in fake AVR model, and no
simulation claim is made for a part that has no engine behind it.

## Pipeline

```
madarforge.toml + src/           avr-gcc                build/*.elf
        │                           │                       │
        └────── build ──────────────┘                       │
                                                            ▼
scenario.json ── netlist ── pin bindings ────────────►  simavr
                                                            │
                        stdout lines  ──►  SimEvent  ◄───────┘
                                             │
                    GPIO edge  ──────────────┴──►  schematic pin state
```

The chain is: firmware source → `avr-gcc` → ELF → simavr → stdout trace lines →
`SimEvent` → schematic pin. Each arrow is implemented and covered by tests; the
last one only lights up when the engine supports tracing (see below).

## Engine invocation

`SimLaunch::arguments()` builds the argument vector, always as separate argv
entries:

```
<elf> -m atmega328p -f 16000000 --output - --add-trace PB5=portpin@B5
```

- the ELF is passed positionally (simavr prefers it over `-m`);
- `-m` names the core, taken from the device profile's `sim_core`;
- `-f` is the clock from the project manifest;
- `--output -` sends the trace to stdout, which is parsed line by line;
- `--add-trace <PIN>=portpin@<L><n>` attaches a pin watch. The `portpin` form and
  the `@<letter><bit>` syntax come from simavr's own `run_avr.c` argument
  parser, which requires the first character to be an uppercase port letter.

## Pin tracing is capability-checked, not assumed

`--add-trace` was added after simavr 1.6. Debian 12 and Ubuntu 22.04 ship 1.6,
where the flag is **silently ignored and its value is treated as a firmware
file** — simavr then exits with `Unable to load firmware from file PB5=portpin@B5`.
Assuming support would produce confident, wrong output.

MadarForge therefore probes the engine (`simavr --help`) before launching and
reports the truth:

| Engine | Behaviour |
|---|---|
| advertises `--add-trace` | pins traced; edges become `SimEvent::Pin` |
| does not | tracing dropped; CLI prints `pin tracing: unavailable` |
| no engine at all | error with an install hint, never a silent success |

UART console output works on both, so a run is useful either way. The end-to-end
acceptance test asserts the stronger claim (PB5 edges observed) **only** when
tracing is advertised, and otherwise asserts that the unavailability is
reported. That is why CI is green on a simavr 1.6 runner without the test lying
about what it verified.

## What is traced

Only pins that drive a load are bound. A pin alone in its net drives nothing —
every MCU pin has a net even when unconnected — so binding it would ask the
engine to watch a pin with no schematic meaning. The canonical Blink schematic
therefore binds exactly one signal: `PB5` (to `R1.1`).

`pin_changes_from_netlist` maps netlist pins to
`PinBinding { signal, mcu_reference, loads }` — `signal` is the simavr trace name
(`PB5`), `mcu_reference` the designator carrying it (`U1`), and `loads` the
components the pin actually drives. The CLI turns those signal names into
`--add-trace` arguments.

## Events

The engine stream yields typed events:

```rust
pub enum SimEventKind {
    Started,
    Pin(PinChange),                  // signal, value 0|1, time_ns
    UartLine { time_ms, text },      // newline-terminated console line
    EngineLog { level, text },       // engine banner/warning/error
    Exited { code: Option<i32>, cancelled: bool },
}
```

- the reader runs on a worker thread and pushes into a **bounded** channel, so a
  chatty firmware cannot grow memory without limit;
- `SimavrEngine::wait_event` applies a timeout; the UI/CLI never blocks forever;
- `Drop` kills the child, and cancellation sends a kill and reports
  `Exited { cancelled: true }`.

`run_for(launch, duration)` is the blocking CLI form; `SimavrEngine::start`
exposes the streaming form for a UI.

## Determinism and fixtures

Tests never depend on a wall clock for correctness. The engine tests use a fake
`simavr` shell script that prints known trace lines, so parsing, event delivery
and shutdown are deterministic. The acceptance test uses the real engine and only
asserts what the engine actually reported.

There is one genuinely awkward platform detail: `execve` returns `ETXTBSY` if
*any* process holds the file open for writing, and a sibling process that forked
at the wrong microsecond transiently inherits the writer's descriptors. Test
helpers that write an executable and immediately run it therefore retry briefly
(bounded, 40 × 25 ms). This was observed as a real intermittent CI failure and
fixed at the source rather than by sleeping in the test.

## Not implemented

- **No mixed-signal simulation.** ngspice integration is planned after the simavr
  path; there is no fake analog coupling in the meantime.
- **No peripheral models beyond what simavr provides.** If simavr has no model
  for a peripheral, MadarForge does not invent one.
- **No faster-than-realtime stepping guarantees.** `--seconds N` runs the engine
  for a bounded wall-clock period; instruction-accurate timing comparisons are
  not made.
- **No VCD export wiring yet**, although simavr supports it.
