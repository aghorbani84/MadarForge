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
            // A pin alone in its net drives nothing: no trace, no load.
            // (Every MCU pin has an implicit net even when unconnected.)
            if loads.is_empty() {
                continue;
            }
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

/// Build the canonical Blink schematic: MCU, series resistor, LED and ground.
///
/// Routing is chosen so that no wire body crosses an unrelated pin: in the
/// schematic graph, a wire that passes over a pin *connects* to it (see
/// [`madarforge_schematic::model::Schematic::resolve_nets`]), and an accidental
/// short between PB5 and VCC would be a genuine electrical error — the ERC test
/// below proves this layout is clean.
pub fn blink_schematic() -> Schematic {
    use madarforge_schematic::model::{Orientation, Point};
    let mut s = Schematic::new();
    // A conventional blink sheet: the MCU on the left with the supply above it,
    // the signal chain running left-to-right on one row, and a ground bus along
    // the bottom that both grounds drop onto. Positions are chosen so no wire
    // crosses a symbol body and no two wires overlap.
    let mcu = s
        .add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0)
        .expect("mcu");
    let res = s
        .add_component("resistor", "R1", Point::new(40, -10), Orientation::Deg0)
        .expect("resistor");
    let led = s
        .add_component("led", "D1", Point::new(62, -10), Orientation::Deg0)
        .expect("led");
    // One ground symbol, at the bottom of the sheet, fed by the whole bus.
    let gnd = s
        .add_component("gnd", "GND1", Point::new(30, 46), Orientation::Deg0)
        .expect("ground");
    // A blink circuit that omitted the supply would be electrically incomplete:
    // the MCU's VCC and GND pins would sit unconnected and ERC (correctly) warns.
    let vcc = s
        .add_component("vcc", "VCC1", Point::new(0, -46), Orientation::Deg0)
        .expect("vcc");

    let pb5 = s.component(mcu).unwrap().pin_position("PB5").unwrap();
    let mcu_vcc = s.component(mcu).unwrap().pin_position("VCC").unwrap();
    let mcu_gnd = s.component(mcu).unwrap().pin_position("GND").unwrap();
    let r1 = s.component(res).unwrap().pin_position("1").unwrap();
    let r2 = s.component(res).unwrap().pin_position("2").unwrap();
    let anode = s.component(led).unwrap().pin_position("A").unwrap();
    let cathode = s.component(led).unwrap().pin_position("K").unwrap();
    let gnd_pin = s.component(gnd).unwrap().pin_position("IN").unwrap();
    let vcc_out = s.component(vcc).unwrap().pin_position("OUT").unwrap();

    // Supply rail: straight down to a lane outside the MCU body, then in.
    let vcc_lane = mcu_vcc.x;
    let _ = s.add_wire(vcc_out, Point::new(vcc_lane, vcc_out.y));
    let _ = s.add_wire(Point::new(vcc_lane, vcc_out.y), mcu_vcc);

    // Signal row: PB5 -> R1.1, R1.2 -> D1.A, D1.K -> down to the ground bus.
    let _ = s.add_wire(pb5, r1);
    let _ = s.add_wire(r2, anode);
    let bus_y = gnd_pin.y;
    let led_lane = cathode.x + 5;
    let _ = s.add_wire(cathode, Point::new(led_lane, cathode.y));
    let _ = s.add_wire(Point::new(led_lane, cathode.y), Point::new(led_lane, bus_y));

    // Ground bus: MCU ground drops down the left margin and runs along the
    // bottom; the LED's ground comes in from the right. Both meet at GND1.
    let gnd_lane = mcu_gnd.x - 6;
    let _ = s.add_wire(mcu_gnd, Point::new(gnd_lane, mcu_gnd.y));
    let _ = s.add_wire(Point::new(gnd_lane, mcu_gnd.y), Point::new(gnd_lane, bus_y));
    let _ = s.add_wire(Point::new(gnd_lane, bus_y), gnd_pin);
    let _ = s.add_wire(Point::new(led_lane, bus_y), gnd_pin);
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
    fn canonical_blink_schematic_has_no_erc_errors() {
        let s = blink_schematic();
        let findings = madarforge_schematic::erc_check(&s);
        let errors: Vec<_> = findings
            .iter()
            .filter(|f| f.severity == madarforge_schematic::ErcSeverity::Error)
            .map(|f| format!("{}: {}", f.code.as_str(), f.message))
            .collect();
        assert!(errors.is_empty(), "canonical blink schematic must be electrically clean: {errors:?}");
        // With the supply wired the demo is complete: no findings of any kind.
        let all: Vec<_> = findings.iter().map(|f| f.code.as_str()).collect();
        assert!(
            findings.is_empty(),
            "a complete blink circuit (MCU + supply + load) must be ERC-clean: {all:?}"
        );
        let nl = export_netlist(&s);
        assert!(nl.pins_connected(("U1", "PB5"), ("R1", "1")));
        assert!(nl.pins_connected(("R1", "2"), ("D1", "A")));
        assert!(nl.pins_connected(("D1", "K"), ("GND1", "IN")));
        // PB5 must not be shorted to the MCU supply pins.
        assert!(!nl.pins_connected(("U1", "PB5"), ("U1", "VCC")));
        assert!(!nl.pins_connected(("U1", "PB5"), ("U1", "GND")));
        // The supply is wired: U1.VCC is fed by the VCC symbol, and U1.GND
        // shares the ground net with the LED cathode. A blink circuit without
        // power would be an incomplete schematic, not a clean one.
        assert!(nl.pins_connected(("U1", "VCC"), ("VCC1", "OUT")));
        assert!(nl.pins_connected(("U1", "GND"), ("GND1", "IN")));
        assert!(nl.pins_connected(("D1", "K"), ("U1", "GND")));
    }

    #[test]
    fn only_pins_driving_a_load_are_bound() {
        let s = blink_schematic();
        let nl = export_netlist(&s);
        let bindings = pin_changes_from_netlist(&nl);
        // Only PB5 (R1.1) and PD0/PD1-less design: exactly one bound signal.
        assert_eq!(bindings.len(), 1, "bindings: {:?}", bindings.iter().map(|b| &b.signal).collect::<Vec<_>>());
        assert_eq!(bindings[0].signal, "PB5");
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
