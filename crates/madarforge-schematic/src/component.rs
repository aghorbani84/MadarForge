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
}

impl ComponentSpec {
    /// Look up a pin by name.
    pub fn pin(&self, name: &str) -> Option<&'static PinDef> {
        self.pins.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    }
}

const fn pin(name: &'static str, pin_type: PinType) -> PinDef {
    PinDef { name, pin_type }
}

/// MCU symbol pins (32-pin DIP style ports, symbolic names).
const MCU_PINS: &[PinDef] = &[
    pin("VCC", PinType::PowerInput),
    pin("GND", PinType::Ground),
    pin("AREF", PinType::Input),
    pin("PB0", PinType::Bidirectional),
    pin("PB1", PinType::Bidirectional),
    pin("PB2", PinType::Bidirectional),
    pin("PB3", PinType::Bidirectional),
    pin("PB4", PinType::Bidirectional),
    pin("PB5", PinType::Bidirectional),
    pin("PB6", PinType::Bidirectional),
    pin("PB7", PinType::Bidirectional),
    pin("PC0", PinType::Bidirectional),
    pin("PC1", PinType::Bidirectional),
    pin("PC2", PinType::Bidirectional),
    pin("PC3", PinType::Bidirectional),
    pin("PC4", PinType::Bidirectional),
    pin("PC5", PinType::Bidirectional),
    pin("PC6", PinType::Bidirectional),
    pin("PD0", PinType::Bidirectional),
    pin("PD1", PinType::Bidirectional),
    pin("PD2", PinType::Bidirectional),
    pin("PD3", PinType::Bidirectional),
    pin("PD4", PinType::Bidirectional),
    pin("PD5", PinType::Bidirectional),
    pin("PD6", PinType::Bidirectional),
    pin("PD7", PinType::Bidirectional),
];

/// The built-in, clean-room component library.
pub const COMPONENT_SPECS: &[ComponentSpec] = &[
    ComponentSpec {
        id: "mcu-atmega328p",
        display_name: "ATmega328P",
        sim: SimClass::Simulatable,
        pins: MCU_PINS,
        accent: "#22d3ee",
    },
    ComponentSpec {
        id: "mcu-atmega32",
        display_name: "ATmega32",
        sim: SimClass::Simulatable,
        pins: MCU_PINS,
        accent: "#22d3ee",
    },
    ComponentSpec {
        id: "led",
        display_name: "LED",
        sim: SimClass::Electrical,
        pins: &[pin("A", PinType::Passive), pin("K", PinType::Passive)],
        accent: "#f87171",
    },
    ComponentSpec {
        id: "resistor",
        display_name: "Resistor",
        sim: SimClass::Electrical,
        pins: &[pin("1", PinType::Passive), pin("2", PinType::Passive)],
        accent: "#fbbf24",
    },
    ComponentSpec {
        id: "capacitor",
        display_name: "Capacitor",
        sim: SimClass::Electrical,
        pins: &[pin("1", PinType::Passive), pin("2", PinType::Passive)],
        accent: "#a3e635",
    },
    ComponentSpec {
        id: "button",
        display_name: "Push Button",
        sim: SimClass::Electrical,
        pins: &[pin("1", PinType::Passive), pin("2", PinType::Passive)],
        accent: "#38bdf8",
    },
    ComponentSpec {
        id: "vcc",
        display_name: "VCC",
        sim: SimClass::Electrical,
        pins: &[pin("OUT", PinType::PowerOutput)],
        accent: "#f43f5e",
    },
    ComponentSpec {
        id: "gnd",
        display_name: "GND",
        sim: SimClass::Electrical,
        pins: &[pin("IN", PinType::Ground)],
        accent: "#94a3b8",
    },
    ComponentSpec {
        id: "lcd-hd44780",
        display_name: "LCD 16x2",
        sim: SimClass::VisualOnly,
        pins: &[
            pin("VSS", PinType::Ground),
            pin("VDD", PinType::PowerInput),
            pin("VO", PinType::Input),
            pin("RS", PinType::Input),
            pin("RW", PinType::Input),
            pin("E", PinType::Input),
            pin("D0", PinType::Bidirectional),
            pin("D1", PinType::Bidirectional),
            pin("D2", PinType::Bidirectional),
            pin("D3", PinType::Bidirectional),
            pin("D4", PinType::Bidirectional),
            pin("D5", PinType::Bidirectional),
            pin("D6", PinType::Bidirectional),
            pin("D7", PinType::Bidirectional),
            pin("A", PinType::PowerInput),
            pin("K", PinType::Ground),
        ],
        accent: "#eab308",
    },
    ComponentSpec {
        id: "seven-segment",
        display_name: "7-Segment",
        sim: SimClass::VisualOnly,
        pins: &[
            pin("A", PinType::Input),
            pin("B", PinType::Input),
            pin("C", PinType::Input),
            pin("D", PinType::Input),
            pin("E", PinType::Input),
            pin("F", PinType::Input),
            pin("G", PinType::Input),
            pin("DP", PinType::Input),
            pin("COM", PinType::Passive),
        ],
        accent: "#ef4444",
    },
    ComponentSpec {
        id: "uart-terminal",
        display_name: "UART Terminal",
        sim: SimClass::Simulatable,
        pins: &[pin("TX", PinType::Input), pin("RX", PinType::Output)],
        accent: "#34d399",
    },
    ComponentSpec {
        id: "scope-probe",
        display_name: "Scope Probe",
        sim: SimClass::Simulatable,
        pins: &[pin("IN", PinType::Input)],
        accent: "#facc15",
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
