//! Component type registry.
//!
//! Each part declares its pins, their electrical type (for ERC), its
//! simulation class, and its provenance. Parts are clean-room descriptions
//! written from public datasheets/appnotes; no proprietary symbol library is
//! copied.
//!
//! Capability labels are explicit and never inflated:
//! * [`SimClass::Simulatable`] — has a model the simulator actually executes;
//! * [`SimClass::Electrical`] — participates in the nodal solver (e.g. a
//!   resistor), but has no device behaviour;
//! * [`SimClass::VisualOnly`] — symbol exists for documentation/wiring, the
//!   simulator ignores it.

use serde::{Deserialize, Serialize};

/// Electrical type of a pin, following the IEEE-style ERC taxonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinType {
    /// Digital or analog input.
    Input,
    /// Digital or analog output.
    Output,
    /// Bidirectional (e.g. an MCU GPIO).
    Bidirectional,
    /// Power supply input (e.g. VCC pin).
    PowerInput,
    /// Power supply output (e.g. regulator output, supply symbol).
    PowerOutput,
    /// Passive two-terminal device pin (resistor, LED anode, ...).
    Passive,
    /// Ground pin.
    Ground,
    /// Pin that may be left unconnected.
    NoConnect,
}

impl PinType {
    /// Human-readable name for the inspector and ERC messages.
    pub fn label(&self) -> &'static str {
        match self {
            PinType::Input => "input",
            PinType::Output => "output",
            PinType::Bidirectional => "bidirectional",
            PinType::PowerInput => "power input",
            PinType::PowerOutput => "power output",
            PinType::Passive => "passive",
            PinType::Ground => "ground",
            PinType::NoConnect => "no-connect",
        }
    }
}

/// Simulation capability of a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimClass {
    /// Executed by a real simulation model.
    Simulatable,
    /// Participates in the nodal electrical solve only.
    Electrical,
    /// Drawn only; the simulator ignores it (clearly labelled in the UI).
    VisualOnly,
}

/// One pin of a component type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinDef {
    /// Pin name, unique within the component.
    pub name: &'static str,
    /// Electrical type.
    pub pin_type: PinType,
    /// Connect point in symbol-local units, relative to the anchor.
    ///
    /// Pins sit exactly [`Symbol::stub`] units outside the body on one axis, so
    /// the canvas can draw the stub and the hit test can find the pin without
    /// guessing. The unit is the schematic grid unit; the model never stores
    /// pixels.
    pub at: (i32, i32),
}

/// Geometry of a symbol: the body box and its pin stubs.
///
/// A symbol is described rather than drawn by the model: the canvas is one
/// consumer, a future exporter is another. Keeping the numbers here means the
/// display, hit testing and the bounding box all agree by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Symbol {
    /// Half extents of the body box in grid units (x, y).
    pub half: (i32, i32),
    /// Distance from the body edge to a pin's connect point, in grid units.
    pub stub: i32,
}

/// Kind of a component, used for simulation dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    /// A microcontroller (the simulator binds registers to its pins).
    Mcu,
    /// LED.
    Led,
    /// Resistor.
    Resistor,
    /// Capacitor.
    Capacitor,
    /// Push button.
    Button,
    /// DC supply rail symbol.
    Vcc,
    /// Ground symbol.
    Gnd,
    /// Character LCD (HD44780-compatible).
    Lcd,
    /// 7-segment display.
    SevenSegment,
    /// UART terminal (connects to the MCU USART).
    UartTerminal,
    /// Oscilloscope probe.
    ScopeProbe,
}

/// A component type definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentSpec {
    /// Stable type id used in files (`led`, `resistor`, …).
    pub id: &'static str,
    /// Display name.
    pub display_name: &'static str,
    /// Simulation class.
    pub sim: SimClass,
    /// Pins in placement order.
    pub pins: &'static [PinDef],
    /// Wiring colour hint for the UI.
    pub accent: &'static str,
    /// Body and stub geometry of the symbol.
    pub symbol: Symbol,
}

impl ComponentSpec {
    /// Look up a pin by name.
    pub fn pin(&self, name: &str) -> Option<&'static PinDef> {
        self.pins.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    }
}

const fn pin(name: &'static str, pin_type: PinType, at: (i32, i32)) -> PinDef {
    PinDef { name, pin_type, at }
}

/// MCU symbol pins: left column is the supply/analog side, right column is the
/// three GPIO ports, mirroring how a DIP package is drawn.
///
/// The body is 20x36 grid units, 2 units per pin row, which leaves room for 26
/// pins with a gutter. Pins are grouped by port so a reader can find PB5 without
/// counting: supply at the top-left, then the B, C and D ports down the right.
const MCU_PINS: &[PinDef] = &[
    pin("VCC", PinType::PowerInput, (-14, -32)),
    pin("GND", PinType::Ground, (-14, -28)),
    pin("AREF", PinType::Input, (-14, -24)),
    pin("PB0", PinType::Bidirectional, (14, -30)),
    pin("PB1", PinType::Bidirectional, (14, -26)),
    pin("PB2", PinType::Bidirectional, (14, -22)),
    pin("PB3", PinType::Bidirectional, (14, -18)),
    pin("PB4", PinType::Bidirectional, (14, -14)),
    pin("PB5", PinType::Bidirectional, (14, -10)),
    pin("PB6", PinType::Bidirectional, (14, -6)),
    pin("PB7", PinType::Bidirectional, (14, -2)),
    pin("PC0", PinType::Bidirectional, (-14, 2)),
    pin("PC1", PinType::Bidirectional, (-14, 6)),
    pin("PC2", PinType::Bidirectional, (-14, 10)),
    pin("PC3", PinType::Bidirectional, (-14, 14)),
    pin("PC4", PinType::Bidirectional, (-14, 18)),
    pin("PC5", PinType::Bidirectional, (-14, 22)),
    pin("PC6", PinType::Bidirectional, (-14, 26)),
    pin("PD0", PinType::Bidirectional, (14, 2)),
    pin("PD1", PinType::Bidirectional, (14, 6)),
    pin("PD2", PinType::Bidirectional, (14, 10)),
    pin("PD3", PinType::Bidirectional, (14, 14)),
    pin("PD4", PinType::Bidirectional, (14, 18)),
    pin("PD5", PinType::Bidirectional, (14, 22)),
    pin("PD6", PinType::Bidirectional, (14, 26)),
    pin("PD7", PinType::Bidirectional, (14, 30)),
];

/// The built-in, clean-room component library.
///
/// Every part declares a [`Symbol`], so the drawn body, the pin stubs and the
/// hit test come from one description. Two-terminal parts are horizontal
/// (pins left/right) because that is how they read in a signal chain; supply
/// symbols are upright with the pin pointing down onto the rail.
pub const COMPONENT_SPECS: &[ComponentSpec] = &[
    ComponentSpec {
        id: "mcu-atmega328p",
        display_name: "ATmega328P",
        sim: SimClass::Simulatable,
        pins: MCU_PINS,
        accent: "#22d3ee",
        symbol: Symbol { half: (11, 34), stub: 3 },
    },
    ComponentSpec {
        id: "mcu-atmega32",
        display_name: "ATmega32",
        sim: SimClass::Simulatable,
        pins: MCU_PINS,
        accent: "#22d3ee",
        symbol: Symbol { half: (11, 34), stub: 3 },
    },
    ComponentSpec {
        id: "led",
        display_name: "LED",
        sim: SimClass::Electrical,
        pins: &[
            pin("A", PinType::Passive, (-9, 0)),
            pin("K", PinType::Passive, (9, 0)),
        ],
        accent: "#f87171",
        symbol: Symbol { half: (6, 5), stub: 3 },
    },
    ComponentSpec {
        id: "resistor",
        display_name: "Resistor",
        sim: SimClass::Electrical,
        pins: &[
            pin("1", PinType::Passive, (-9, 0)),
            pin("2", PinType::Passive, (9, 0)),
        ],
        accent: "#fbbf24",
        symbol: Symbol { half: (6, 3), stub: 3 },
    },
    ComponentSpec {
        id: "capacitor",
        display_name: "Capacitor",
        sim: SimClass::Electrical,
        pins: &[
            pin("1", PinType::Passive, (-7, 0)),
            pin("2", PinType::Passive, (7, 0)),
        ],
        accent: "#a3e635",
        symbol: Symbol { half: (4, 5), stub: 3 },
    },
    ComponentSpec {
        id: "button",
        display_name: "Push Button",
        sim: SimClass::Electrical,
        pins: &[
            pin("1", PinType::Passive, (-9, 0)),
            pin("2", PinType::Passive, (9, 0)),
        ],
        accent: "#38bdf8",
        symbol: Symbol { half: (6, 5), stub: 3 },
    },
    ComponentSpec {
        id: "vcc",
        display_name: "VCC",
        sim: SimClass::Electrical,
        pins: &[pin("OUT", PinType::PowerOutput, (0, 7))],
        accent: "#f43f5e",
        symbol: Symbol { half: (3, 4), stub: 3 },
    },
    ComponentSpec {
        id: "gnd",
        display_name: "GND",
        sim: SimClass::Electrical,
        pins: &[pin("IN", PinType::Ground, (0, -7))],
        accent: "#94a3b8",
        symbol: Symbol { half: (3, 4), stub: 3 },
    },
    ComponentSpec {
        id: "lcd-hd44780",
        display_name: "LCD 16x2",
        sim: SimClass::VisualOnly,
        pins: &[
            pin("VSS", PinType::Ground, (-31, -30)),
            pin("VDD", PinType::PowerInput, (-31, -26)),
            pin("VO", PinType::Input, (-31, -22)),
            pin("RS", PinType::Input, (-31, -18)),
            pin("RW", PinType::Input, (-31, -14)),
            pin("E", PinType::Input, (-31, -10)),
            pin("D0", PinType::Bidirectional, (-31, -6)),
            pin("D1", PinType::Bidirectional, (-31, -2)),
            pin("D2", PinType::Bidirectional, (-31, 2)),
            pin("D3", PinType::Bidirectional, (-31, 6)),
            pin("D4", PinType::Bidirectional, (-31, 10)),
            pin("D5", PinType::Bidirectional, (-31, 14)),
            pin("D6", PinType::Bidirectional, (-31, 18)),
            pin("D7", PinType::Bidirectional, (-31, 22)),
            pin("A", PinType::PowerInput, (-31, 26)),
            pin("K", PinType::Ground, (-31, 30)),
        ],
        accent: "#eab308",
        symbol: Symbol { half: (28, 34), stub: 3 },
    },
    ComponentSpec {
        id: "seven-segment",
        display_name: "7-Segment",
        sim: SimClass::VisualOnly,
        pins: &[
            pin("A", PinType::Input, (-17, -14)),
            pin("B", PinType::Input, (-17, -10)),
            pin("C", PinType::Input, (-17, -6)),
            pin("D", PinType::Input, (-17, -2)),
            pin("E", PinType::Input, (-17, 2)),
            pin("F", PinType::Input, (-17, 6)),
            pin("G", PinType::Input, (-17, 10)),
            pin("DP", PinType::Input, (-17, 14)),
            pin("COM", PinType::Passive, (0, 23)),
        ],
        accent: "#ef4444",
        symbol: Symbol { half: (14, 20), stub: 3 },
    },
    ComponentSpec {
        id: "uart-terminal",
        display_name: "UART Terminal",
        sim: SimClass::Simulatable,
        pins: &[
            pin("TX", PinType::Input, (-11, -2)),
            pin("RX", PinType::Output, (-11, 2)),
        ],
        accent: "#34d399",
        symbol: Symbol { half: (8, 6), stub: 3 },
    },
    ComponentSpec {
        id: "scope-probe",
        display_name: "Scope Probe",
        sim: SimClass::Simulatable,
        pins: &[pin("IN", PinType::Input, (0, 8))],
        accent: "#facc15",
        symbol: Symbol { half: (5, 5), stub: 3 },
    },
];

/// Look up a component spec by type id.
pub fn spec_for(id: &str) -> Option<&'static ComponentSpec> {
    COMPONENT_SPECS.iter().find(|s| s.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_resolvable() {
        let mut seen = std::collections::BTreeSet::new();
        for spec in COMPONENT_SPECS {
            assert!(seen.insert(spec.id), "duplicate {}", spec.id);
            assert_eq!(spec_for(spec.id).unwrap().id, spec.id);
            assert!(!spec.pins.is_empty());
        }
        assert!(spec_for("nope").is_none());
    }

    #[test]
    fn pin_names_are_unique_per_component() {
        for spec in COMPONENT_SPECS {
            let mut names = std::collections::BTreeSet::new();
            for p in spec.pins {
                assert!(names.insert(p.name), "{} has duplicate pin {}", spec.id, p.name);
            }
        }
    }

    #[test]
    fn every_pin_sits_one_stub_outside_its_body() {
        for spec in COMPONENT_SPECS {
            let (half_w, half_h) = spec.symbol.half;
            let mut points = std::collections::BTreeSet::new();
            for pin in spec.pins {
                assert!(points.insert(pin.at), "{}: two pins at {:?}", spec.id, pin.at);
                let (x, y) = pin.at;
                let dx = (x.abs() - half_w).max(0);
                let dy = (y.abs() - half_h).max(0);
                let outside = x.abs() > half_w || y.abs() > half_h;
                assert!(outside, "{} pin {} at {:?} is inside the body", spec.id, pin.name, pin.at);
                assert_eq!(
                    dx.max(dy),
                    spec.symbol.stub,
                    "{} pin {} is not exactly one stub ({}) from the body: {:?} vs half {:?}",
                    spec.id,
                    pin.name,
                    spec.symbol.stub,
                    pin.at,
                    spec.symbol.half
                );
            }
        }
    }

    #[test]
    fn symbol_bodies_are_large_enough_for_their_pins() {
        for spec in COMPONENT_SPECS {
            let (half_w, half_h) = spec.symbol.half;
            for pin in spec.pins {
                assert!(
                    pin.at.0.abs() <= half_w + spec.symbol.stub
                        && pin.at.1.abs() <= half_h + spec.symbol.stub,
                    "{} pin {} is farther than the body plus a stub",
                    spec.id,
                    pin.name
                );
            }
        }
    }

    #[test]
    fn mcu_has_all_gpio_bits() {
        let mcu = spec_for("mcu-atmega328p").unwrap();
        assert_eq!(mcu.pins.len(), 26);
        assert!(mcu.pin("PB5").is_some());
        assert!(mcu.pin("pb5").is_some());
        assert!(mcu.pin("PD2").is_some());
        assert_eq!(mcu.pin("VCC").unwrap().pin_type, PinType::PowerInput);
    }

    #[test]
    fn only_mcu_is_simulatable_with_device_behaviour() {
        let mcu = spec_for("mcu-atmega328p").unwrap();
        assert_eq!(mcu.sim, SimClass::Simulatable);
        assert_eq!(spec_for("lcd-hd44780").unwrap().sim, SimClass::VisualOnly);
        assert_eq!(spec_for("led").unwrap().sim, SimClass::Electrical);
    }
}
