//! Temporary diagnostic probe: prints the net layout and ERC findings for the
//! two-resistor geometry. Removed once the rule semantics are settled.

use madarforge_schematic::model::{Orientation, Point, Schematic};
use madarforge_schematic::{erc_check, export_netlist};

#[test]
fn dump_two_resistor_layout() {
    let mut s = Schematic::new();
    let r1 = s.add_component("resistor", "R1", Point::new(0, 0), Orientation::Deg0).unwrap();
    let r2 = s.add_component("resistor", "R2", Point::new(30, 30), Orientation::Deg0).unwrap();
    for (id, name) in [(r1, "R1"), (r2, "R2")] {
        let c = s.component(id).unwrap();
        eprintln!("{name}: pos={:?} pins={:?}", c.position, c.pins());
    }
    let p1 = s.component(r1).unwrap().pin_position("2").unwrap();
    let p2 = s.component(r2).unwrap().pin_position("1").unwrap();
    eprintln!("route {p1:?} -> {p2:?}: {:?}", s.route(p1, p2));
    for w in s.wires() {
        eprintln!("wire {w:?}");
    }
    let nets = s.resolve_nets();
    for (net, members) in &nets.nets {
        eprintln!("{net:?} members {:?}", members);
    }
    eprintln!("point map {:?}", nets.point_net);
    eprintln!("netlist {:?}", export_netlist(&s));
    for f in erc_check(&s) {
        eprintln!("finding {:?} {:?} {}", f.severity, f.code, f.message);
    }
}
