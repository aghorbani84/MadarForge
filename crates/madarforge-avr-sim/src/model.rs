//! Binding schematic pins to simulator signals.
//!
//! The schematic never talks to simavr directly. Instead, the netlist is
//! translated into [`PinBinding`]s: "the net that contains MCU pin PB5 also
//! contains LED D1's anode", which lets the UI light the LED from a parsed
//! `PB5` trace without knowing anything about AVR registers.

use madarforge_schematic::model::{ComponentId, Schematic};
use madarforge_schematic::netlist::Netlist;

/// A simulator signal bound to schematic pins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinBinding {
    /// simavr trace signal name (e.g. `PB5`).
    pub signal: String,
    /// Reference designator carrying the signal in the schematic (`U1`).
    pub mcu_reference: String,
    /// Other components on the same net, with the pin they connect through.
    pub loads: Vec<(ComponentId, String, String)>,
}

/// Derive pin bindings from a netlist.
///
/// Only MCU pins of the form `P[A-L][0-7]` are traced. The MCU is identified by
/// its reference designator starting with `U` (the convention enforced by the
/// wizard, which also validates that exactly one MCU exists).
pub fn pin_changes_from_netlist(netlist: &Netlist) -> Vec<PinBinding> {
    let mut bindings = Vec::new();
    for entry in &netlist.nets {
        for (reference, pin) in &entry.pins {
            let Some(mcu) = netlist.components.iter().find(|c| &c.reference == reference && c.type_id.starts_with("mcu-")) else {
                continue;
            };
            if !is_port_pin(pin) {
                continue;
            }
            let loads: Vec<(ComponentId, String, String)> = entry
                .pins
                .iter()
                .filter(|(r, _)| r != reference)
                .filter_map(|(r, p)| {
                    netlist
                        .components
                        .iter()
                        .find(|c| &c.reference == r)
                        .map(|c| (c.id, r.clone(), p.clone()))
                })
                .collect();
            bindings.push(PinBinding {
                signal: pin.clone(),
                mcu_reference: mcu.reference.clone(),
                loads,
            });
        }
    }
    bindings.sort_by(|a, b| a.signal.cmp(&b.signal));
    bindings.dedup_by(|a, b| a.signal == b.signal);
    bindings
}

fn is_port_pin(pin: &str) -> bool {
    let mut chars = pin.chars();
    let port = chars.next();
    let bit = chars.next();
    let rest = chars.next();
    matches!(
        (port, bit, rest),
        (Some('P'), Some('A'..='L'), Some('0'..='7'))
    ) && pin.len() == 3
}

/// Build a schematic for a blink scenario: MCU, resistor, LED and wires.
///
/// This is the canonical example used in tests, documentation and the demo, so
/// it lives here once instead of being duplicated.
pub fn blink_schematic() -> Schematic {
    use madarforge_schematic::model::{Orientation, Point};
    let mut s = Schematic::new();
    let mcu = s
        .add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0)
        .expect("mcu");
    let res = s
        .add_component("resistor", "R1", Point::new(40, 0), Orientation::Deg0)
        .expect("resistor");
    let led = s
        .add_component("led", "D1", Point::new(60, 0), Orientation::Deg0)
        .expect("led");
    let gnd = s
        .add_component("gnd", "GND1", Point::new(80, 0), Orientation::Deg0)
        .expect("gnd");
    let pb5 = s.component(mcu).unwrap().pin_position("PB5").unwrap();
    let r1 = s.component(res).unwrap().pin_position("1").unwrap();
    let r2 = s.component(res).unwrap().pin_position("2").unwrap();
    let anode = s.component(led).unwrap().pin_position("A").unwrap();
    let cathode = s.component(led).unwrap().pin_position("K").unwrap();
    let gnd_pin = s.component(gnd).unwrap().pin_position("IN").unwrap();
    let _ = s.add_wire(pb5, Point::new(pb5.x, r1.y));
    let _ = s.add_wire(Point::new(pb5.x, r1.y), r1);
    let _ = s.add_wire(r2, Point::new(r2.x, anode.y));
    let _ = s.add_wire(Point::new(r2.x, anode.y), anode);
    let _ = s.add_wire(cathode, Point::new(cathode.x, gnd_pin.y));
    let _ = s.add_wire(Point::new(cathode.x, gnd_pin.y), gnd_pin);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use madarforge_schematic::netlist::export_netlist;

    #[test]
    fn blink_schematic_binds_pb5_to_led() {
        let s = blink_schematic();
        let nl = export_netlist(&s);
        assert!(nl.pins_connected(("U1", "PB5"), ("R1", "1")));
        let bindings = pin_changes_from_netlist(&nl);
        let pb5 = bindings.iter().find(|b| b.signal == "PB5").expect("PB5 binding");
        assert_eq!(pb5.mcu_reference, "U1");
        assert!(pb5.loads.iter().any(|(_, r, p)| r == "R1" && p == "1"));
    }

    #[test]
    fn non_port_pins_are_not_bound() {
        let s = blink_schematic();
        let nl = export_netlist(&s);
        let bindings = pin_changes_from_netlist(&nl);
        assert!(bindings.iter().all(|b| is_port_pin(&b.signal)));
        assert!(!bindings.iter().any(|b| b.signal == "VCC"));
    }

    #[test]
    fn port_pin_detection_is_strict() {
        assert!(is_port_pin("PB5"));
        assert!(is_port_pin("PD2"));
        assert!(!is_port_pin("PB"));
        assert!(!is_port_pin("PB55"));
        assert!(!is_port_pin("VCC"));
        assert!(!is_port_pin("PB8"));
        assert!(!is_port_pin("1"));
    }

    #[test]
    fn bindings_are_sorted_and_unique() {
        let s = blink_schematic();
        let nl = export_netlist(&s);
        let bindings = pin_changes_from_netlist(&nl);
        let mut sorted = bindings.clone();
        sorted.sort_by(|a, b| a.signal.cmp(&b.signal));
        assert_eq!(bindings, sorted);
        let mut seen = std::collections::BTreeSet::new();
        for b in &bindings {
            assert!(seen.insert(b.signal.clone()));
        }
    }
}
