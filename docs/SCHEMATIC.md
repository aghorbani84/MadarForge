# Schematic model

The schematic is a real electrical data structure, not a picture. It resolves
geometry into **nets**, exports a **netlist**, and answers electrical questions
about them. Everything the UI shows later must be derived from this model.

## Support tiers — the central honesty rule

Every component type declares a [`SimClass`], and that single field decides what
the application may claim about a part:

| Tier | `SimClass` | What is claimed | ERC behaviour |
|---|---|---|---|
| Visual only | `VisualOnly` | Drawn, wired, documented. Not simulated. | `erc.missing_simulation_model` warning on a live net |
| Electrically valid | `Electrical` | Participates in nodal/ERC analysis | passive rules apply |
| Simulatable | `Simulatable` | A real simulator model executes it | full rules |
| Hardware verified | — | Only after execution on real hardware | recorded separately, never inferred |

A symbol's existence in the library **never** implies simulation support. The
current library is:

| Type id | Kind | `SimClass` | Pins |
|---|---|---|---|
| `mcu-atmega328p` | MCU | `Simulatable` | 26 (PB/PC/PD, VCC, GND, AREF) |
| `mcu-atmega32` | MCU | `Simulatable` | as documented by the part |
| `resistor` | passive | `Electrical` | 2 |
| `capacitor` | passive | `Electrical` | 2 |
| `led` | diode | `Electrical` | `A`, `K` |
| `button` | switch | `Electrical` | 2 |
| `vcc` | power | `Electrical` | `OUT` |
| `gnd` | power | `Electrical` | `IN` |
| `scope-probe` | instrument | `Electrical` | 1 |
| `uart-terminal` | instrument | `Electrical` | `TX`, `RX` |
| `seven-segment` | display | `VisualOnly` | segment pins |
| `lcd-hd44780` | display | `VisualOnly` | data/control pins |

`seven-segment` and `lcd-hd44780` are deliberately `VisualOnly`: no simulator
model drives them here, so the UI labels them as drawn-only and ERC warns when
they are attached to an active net. Wiring an LCD into your schematic is
supported; believing it is simulated is not.

## Geometry and nets

Coordinates are integer schematic units (no floating point), which makes
equality exact and nets reproducible. A component has a placement
`Point` and an `Orientation`; pin positions are derived from the symbol
definition and the transform.

A symbol is **described, not implied**. Each part in the library declares a
`Symbol { half, stub }` — the body's half extents and the distance from the body
edge to a pin's connect point — and every pin declares its own symbol-local
`at`. `ComponentInstance::pin_position` applies mirroring and the placement
orientation to those coordinates; `ComponentInstance::body()` returns the body
box, and `Schematic::component_at` hit-tests against it.

That matters because the obvious alternative is wrong. The first implementation
placed pins on a generic ladder (`x = -12`, 2 units apart) regardless of part:
a 26-pin MCU then ran 40 units past its own outline and two-terminal parts got
both leads stacked on the same edge, so wires crossed bodies and click targets
did not match what was drawn. The library now states each part's geometry once,
and the renderer, the hit test and the bounding box all read it.

Two invariants are enforced by tests over the whole library:

- every pin lies exactly `stub` units outside the body on one axis, and no two
  pins share a connect point;
- two-terminal parts (`resistor`, `led`, `capacitor`, `button`) have their leads
  on opposite sides, so a signal chain reads left to right.

Because pin coordinates changed, the persisted scenario schema moved to
**version 2**. A version-1 file holds wire endpoints derived from the old
layout; loading it into the new geometry would draw disconnected wires, so it is
rejected with a schema-mismatch error instead of being silently mis-converted.

Net resolution (`Schematic::resolve_nets`) is geometric:

1. every pin contributes an anchor at its absolute position;
2. every wire contributes its two endpoints and its segment;
3. a point that lies on a wire segment **connects to it** — so a wire routed
   across a pin joins that pin (this is how EDA tools behave, and it caused a
   real bug here: a lane routed over the VCC row silently shorted PB5 to VCC);
4. junctions explicitly merge segments at a point;
5. connected anchors are unioned into nets.

Two consequences worth knowing:

- **A pin alone in its net is not "connected".** Every pin has a net because its
  position is an anchor. A pin counts as *wired* only when its net holds
  something else — another pin or a wire segment. ERC uses exactly this rule.
- **Degenerate geometry is refused.** `add_wire` rejects zero-length wires, and
  `Schematic::route` builds orthogonal L-paths while skipping degenerate
  segments. Hand-written two-segment routes were a repeated source of test bugs.

## Electrical rule checks

`madarforge erc <scenario.json>` runs these rules. Severities are fixed:

| Code string | Meaning | Severity |
|---|---|---|
| `erc.unconnected_pin` | pin not connected | warning (passive/power) or info |
| `erc.conflicting_power_sources` | two power outputs drive one net | **error** |
| `erc.power_input_without_source` | power input net has no source | **error** |
| `erc.invalid_pin_combination` | two outputs share one net | **error** |
| `erc.missing_mcu` | no MCU in the schematic | **error** |
| `erc.multiple_mcu` | more than one MCU | warning |
| `erc.mcu_without_device` | simulatable MCU with no configured device | warning |
| `erc.missing_simulation_model` | visual-only part on a live net | warning |

Two rules encode hard-won lessons and are worth stating explicitly:

- **An isolated power pin is not a supply error.** A freshly placed MCU has VCC
  and GND unconnected. That is an *unconnected pin* situation, never "no power
  source on this net" — the latter would be a fatal error on a schematic that is
  merely incomplete. `erc.power_input_without_source` therefore requires the net
  to be wired at all.
- **Unwired parts generate no pin-level noise.** A component with no pin on a
  wired net is "just placed". Reporting eight warnings the instant you drop an
  MCU on the canvas trains users to ignore ERC, so the pin rules start only once
  a part takes part in the circuit.

The canonical Blink schematic is the regression fixture: it must produce
**zero** ERC findings, and `crates/madarforge-avr-sim` asserts that in
`canonical_blink_schematic_has_no_erc_errors` — including that PB5 is not shorted
to VCC, that VCC has no net, and that the netlist is exactly
`{PB5,R1.1}`, `{R1.2,D1.A}`, `{D1.K,GND.IN}`.

## Netlist

`export_netlist` produces a `Netlist` with one entry per net:

```rust
NetlistEntry { net: NetId(2), pins: [("R1", "2"), ("R1", "1")] }  // illustrative
```

Components carry `reference`, `type_id` and their properties; nets carry the
`(reference, pin)` pairs attached to them. The netlist is the contract between
the schematic and simulation: the simulator binds to it, and nothing else may
invent a connection.

## File format

Scenarios are JSON with a versioned envelope. Saving is atomic (write to a
temporary file in the same directory, then rename), so an interrupted save
cannot destroy the previous schematic. Loading validates the version and the
structural invariants (unique references, existing component types, wires with
nonzero length) and reports a diagnostic instead of panicking.

## Not implemented

- **Graphical schematic editing.** The model, netlist and ERC are complete and
  tested; the canvas that would call them does not exist yet.
- **Undo/redo history** in the model layer is not built.
- **Hierarchical sheets** and buses are out of scope for this phase.
- **SPICE netlist export** is not implemented; ngspice integration comes after
  the simavr path is solid, and no fake mixed-signal coupling is offered.
