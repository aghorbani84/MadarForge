//! Netlist export.
//!
//! The netlist is the contract between the schematic and the simulator: a
//! stable, deterministic list of nets with every pin that belongs to them, plus
//! the component list. The simulator adapter consumes exactly this type.

use serde::{Deserialize, Serialize};

use crate::component::SimClass;
use crate::model::{ComponentId, ConnectSource, NetId, Schematic};

/// One component in the netlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetlistComponent {
    /// Instance id.
    pub id: ComponentId,
    /// Type id.
    pub type_id: String,
    /// Reference designator.
    pub reference: String,
    /// Properties (values, device, ...).
    pub properties: std::collections::BTreeMap<String, String>,
}

/// One net in the netlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetlistEntry {
    /// Net id.
    pub net: NetId,
    /// `(reference, pin)` pairs.
    pub pins: Vec<(String, String)>,
}

/// A complete netlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Netlist {
    /// Components.
    pub components: Vec<NetlistComponent>,
    /// Nets.
    pub nets: Vec<NetlistEntry>,
    /// Count of visual-only parts that the simulator will ignore.
    pub visual_only_count: usize,
}

impl Netlist {
    /// Net index containing `(reference, pin)`.
    pub fn net_for(&self, reference: &str, pin: &str) -> Option<NetId> {
        self.nets
            .iter()
            .find(|e| {
                e.pins
                    .iter()
                    .any(|(r, p)| r == reference && p.eq_ignore_ascii_case(pin))
            })
            .map(|e| e.net)
    }

    /// True when two pins share a net.
    pub fn pins_connected(&self, a: (&str, &str), b: (&str, &str)) -> bool {
        match (self.net_for(a.0, a.1), self.net_for(b.0, b.1)) {
            (Some(x), Some(y)) => x == y,
            _ => false,
        }
    }
}

/// Export a netlist from a schematic.
pub fn export_netlist(schematic: &Schematic) -> Netlist {
    let nets = schematic.resolve_nets();
    let mut components: Vec<NetlistComponent> = schematic
        .components()
        .map(|c| NetlistComponent {
            id: c.id,
            type_id: c.type_id.clone(),
            reference: c.reference.clone(),
            properties: c.properties.clone(),
        })
        .collect();
    components.sort_by(|a, b| a.reference.cmp(&b.reference));

    let mut netlist_nets: Vec<NetlistEntry> = Vec::new();
    for (net, members) in &nets.nets {
        let mut pins: Vec<(String, String)> = Vec::new();
        for member in members {
            if let ConnectSource::Pin { component, pin } = member {
                if let Some(comp) = schematic.component(*component) {
                    pins.push((comp.reference.clone(), pin.to_string()));
                }
            }
        }
        if pins.is_empty() {
            continue;
        }
        pins.sort();
        pins.dedup();
        netlist_nets.push(NetlistEntry { net: *net, pins });
    }
    netlist_nets.sort_by_key(|e| e.net);

    let visual_only_count = schematic
        .components()
        .filter(|c| c.spec().map(|s| s.sim == SimClass::VisualOnly).unwrap_or(false))
        .count();

    Netlist { components, nets: netlist_nets, visual_only_count }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Orientation, Point};

    fn blink_schematic() -> Schematic {
        let mut s = Schematic::new();
        let mcu = s.add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let led = s.add_component("led", "D1", Point::new(40, 0), Orientation::Deg0).unwrap();
        let res = s.add_component("resistor", "R1", Point::new(25, 0), Orientation::Deg0).unwrap();
        let pb5 = s.component(mcu).unwrap().pin_position("PB5").unwrap();
        let r1 = s.component(res).unwrap().pin_position("1").unwrap();
        let r2 = s.component(res).unwrap().pin_position("2").unwrap();
        let anode = s.component(led).unwrap().pin_position("A").unwrap();
        // PB5 -- R1.1
        let corner1 = Point::new(pb5.x, r1.y);
        s.add_wire(pb5, corner1).unwrap();
        s.add_wire(corner1, r1).unwrap();
        // R1.2 -- D1.A
        let corner2 = Point::new(r2.x, anode.y);
        s.add_wire(r2, corner2).unwrap();
        s.add_wire(corner2, anode).unwrap();
        s
    }

    #[test]
    fn export_is_deterministic_and_sorted() {
        let s = blink_schematic();
        let a = export_netlist(&s);
        let b = export_netlist(&s);
        assert_eq!(a, b);
        let refs: Vec<&str> = a.components.iter().map(|c| c.reference.as_str()).collect();
        let mut sorted = refs.clone();
        sorted.sort();
        assert_eq!(refs, sorted);
    }

    #[test]
    fn blink_chain_is_connected_in_netlist() {
        let s = blink_schematic();
        let nl = export_netlist(&s);
        assert!(nl.pins_connected(("U1", "PB5"), ("R1", "1")));
        assert!(nl.pins_connected(("R1", "2"), ("D1", "A")));
        assert!(!nl.pins_connected(("U1", "PB5"), ("D1", "K")));
    }

    #[test]
    fn nets_without_pins_are_omitted() {
        let mut s = Schematic::new();
        s.add_wire(Point::new(0, 0), Point::new(0, 5)).unwrap();
        let nl = export_netlist(&s);
        assert!(nl.nets.is_empty());
    }

    #[test]
    fn visual_only_count_is_reported() {
        let mut s = Schematic::new();
        s.add_component("lcd-hd44780", "LCD1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let nl = export_netlist(&s);
        assert_eq!(nl.visual_only_count, 1);
    }
}
