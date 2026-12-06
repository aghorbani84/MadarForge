//! Schematic graph: components, wires, junctions and net resolution.
//!
//! Connectivity is derived, never stored: wires and pins share a *connect
//! point* (wire endpoints and pin coordinates), and a union-find pass over
//! those points yields `NetId`s. Two wires whose segments merely cross do **not**
//! connect unless a [`Junction`] exists at the crossing; visually touching
//! objects are therefore never evidence of an electrical connection.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::component::{spec_for, ComponentKind, ComponentSpec};

/// A point in schematic space (integer units; the canvas scales them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Point {
    /// X coordinate in grid units.
    pub x: i32,
    /// Y coordinate in grid units.
    pub y: i32,
}

impl Point {
    /// Construct a point.
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Translate by an offset.
    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy)
    }
}

/// Stable identifier of a placed component (never reused after deletion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ComponentId(pub u64);

/// Stable identifier of a wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WireId(pub u64);

/// Derived net identifier (assigned during resolution, stable for a given graph).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NetId(pub u64);

/// Orientation of a placed component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    /// As drawn.
    Deg0,
    /// Rotated 90° counter-clockwise.
    Deg90,
    /// Rotated 180°.
    Deg180,
    /// Rotated 270°.
    Deg270,
}

impl Orientation {
    /// Rotate the orientation by 90° counter-clockwise.
    pub fn rotate_ccw(self) -> Self {
        match self {
            Orientation::Deg0 => Orientation::Deg90,
            Orientation::Deg90 => Orientation::Deg180,
            Orientation::Deg180 => Orientation::Deg270,
            Orientation::Deg270 => Orientation::Deg0,
        }
    }

    /// Apply the orientation to a local point (before mirroring).
    pub fn apply(self, local: Point) -> Point {
        match self {
            Orientation::Deg0 => local,
            Orientation::Deg90 => Point::new(-local.y, local.x),
            Orientation::Deg180 => Point::new(-local.x, -local.y),
            Orientation::Deg270 => Point::new(local.y, -local.x),
        }
    }
}

/// A placed component instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentInstance {
    /// Stable instance id.
    pub id: ComponentId,
    /// Component type id (`mcu-atmega328p`, `led`, …).
    pub type_id: String,
    /// Reference designator (`U1`, `R1`, …), unique within the schematic.
    pub reference: String,
    /// Placement in grid units.
    pub position: Point,
    /// Orientation.
    pub orientation: Orientation,
    /// Mirrored horizontally (applied before orientation).
    pub mirrored: bool,
    /// Free-form property map (`value=220`, `color=red`, `mcu=atmega328p`).
    pub properties: BTreeMap<String, String>,
}

impl ComponentInstance {
    /// The component spec, if the type is known.
    pub fn spec(&self) -> Option<&'static ComponentSpec> {
        spec_for(&self.type_id)
    }

    /// Position of `pin` in schematic coordinates, if the pin exists.
    pub fn pin_position(&self, pin_name: &str) -> Option<Point> {
        let spec = self.spec()?;
        let index = spec.pins.iter().position(|p| p.name.eq_ignore_ascii_case(pin_name))?;
        Some(self.pin_position_at(index as u32))
    }

    /// Local pin layout: pins are placed on a vertical ladder around the body.
    fn pin_position_at(&self, index: u32) -> Point {
        let local = Point::new(-12, (index as i32) * 2 - 10);
        let mirrored = if self.mirrored { Point::new(-local.x, local.y) } else { local };
        let rotated = self.orientation.apply(mirrored);
        self.position.offset(rotated.x, rotated.y)
    }

    /// All pins with their schematic positions.
    pub fn pins(&self) -> Vec<(&'static str, Point)> {
        match self.spec() {
            None => Vec::new(),
            Some(spec) => spec
                .pins
                .iter()
                .enumerate()
                .map(|(i, p)| (p.name, self.pin_position_at(i as u32)))
                .collect(),
        }
    }

    /// True when this instance is a microcontroller.
    pub fn is_mcu(&self) -> bool {
        self.spec().map(|s| s.id.starts_with("mcu-")).unwrap_or(false)
    }

    /// Device id of the MCU this instance represents (from the type id).
    pub fn mcu_device(&self) -> Option<&str> {
        self.type_id.strip_prefix("mcu-")
    }
}

/// An orthogonal wire segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wire {
    /// Stable id.
    pub id: WireId,
    /// First endpoint.
    pub from: Point,
    /// Second endpoint; must be axis-aligned with `from`.
    pub to: Point,
}

impl Wire {
    /// Construct a wire, validating that it is horizontal or vertical.
    pub fn new(id: WireId, from: Point, to: Point) -> Result<Self, SchematicError> {
        if from.x != to.x && from.y != to.y {
            return Err(SchematicError::DiagonalWire { id });
        }
        if from == to {
            return Err(SchematicError::ZeroLengthWire { id });
        }
        Ok(Self { id, from, to })
    }

    /// Endpoints.
    pub fn endpoints(&self) -> [Point; 2] {
        [self.from, self.to]
    }

    /// Does `point` lie on this segment (including endpoints)?
    pub fn contains(&self, point: Point) -> bool {
        let (x1, y1, x2, y2) = (self.from.x, self.from.y, self.to.x, self.to.y);
        point.x == x1 && point.x == x2 && point.y >= y1.min(y2) && point.y <= y1.max(y2)
            || point.y == y1 && point.y == y2 && point.x >= x1.min(x2) && point.x <= x1.max(x2)
    }
}

/// A junction dot that explicitly connects crossing wires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Junction {
    /// Location.
    pub position: Point,
}

/// Errors raised while mutating the schematic.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SchematicError {
    /// Wire endpoints are not axis-aligned.
    #[error("wire {id:?} is not horizontal or vertical")]
    DiagonalWire {
        /// Offending wire.
        id: WireId,
    },
    /// Wire has zero length.
    #[error("wire {id:?} has zero length")]
    ZeroLengthWire {
        /// Offending wire.
        id: WireId,
    },
    /// Component id does not exist.
    #[error("component {0:?} does not exist")]
    UnknownComponent(ComponentId),
    /// Wire id does not exist.
    #[error("wire {0:?} does not exist")]
    UnknownWire(WireId),
    /// Unknown component type.
    #[error("unknown component type '{0}'")]
    UnknownType(String),
    /// Unknown pin on a component.
    #[error("component {component:?} has no pin '{pin}'")]
    UnknownPin {
        /// Component.
        component: ComponentId,
        /// Pin name.
        pin: String,
    },
    /// Reference designator already in use.
    #[error("reference '{0}' is already used")]
    DuplicateReference(String),
}

/// How a connection was established, for error reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectSource {
    /// The coordinate of a component pin.
    Pin {
        /// Component.
        component: ComponentId,
        /// Pin name.
        pin: &'static str,
    },
    /// A wire segment touching the point.
    Wire(WireId),
    /// An explicit junction.
    Junction,
}

/// The schematic graph.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Schematic {
    components: BTreeMap<ComponentId, ComponentInstance>,
    wires: BTreeMap<WireId, Wire>,
    junctions: Vec<Junction>,
    next_component: u64,
    next_wire: u64,
}

impl Schematic {
    /// An empty schematic.
    pub fn new() -> Self {
        Self::default()
    }

    /// Place a component, returning its id.
    pub fn add_component(
        &mut self,
        type_id: &str,
        reference: &str,
        position: Point,
        orientation: Orientation,
    ) -> Result<ComponentId, SchematicError> {
        if spec_for(type_id).is_none() {
            return Err(SchematicError::UnknownType(type_id.to_string()));
        }
        if self.components.values().any(|c| c.reference == reference) {
            return Err(SchematicError::DuplicateReference(reference.to_string()));
        }
        self.next_component += 1;
        let id = ComponentId(self.next_component);
        self.components.insert(
            id,
            ComponentInstance {
                id,
                type_id: type_id.to_string(),
                reference: reference.to_string(),
                position,
                orientation,
                mirrored: false,
                properties: BTreeMap::new(),
            },
        );
        Ok(id)
    }

    /// Remove a component and every wire attached to its pins.
    pub fn remove_component(&mut self, id: ComponentId) -> Result<ComponentInstance, SchematicError> {
        let removed = self.components.remove(&id).ok_or(SchematicError::UnknownComponent(id))?;
        let pins: Vec<Point> = removed.pins().into_iter().map(|(_, p)| p).collect();
        self.wires.retain(|_, w| !w.endpoints().iter().any(|p| pins.contains(p)));
        self.junctions.retain(|j| !pins.contains(&j.position));
        Ok(removed)
    }

    /// Mutably access a component (e.g. to move it).
    pub fn component_mut(&mut self, id: ComponentId) -> Option<&mut ComponentInstance> {
        self.components.get_mut(&id)
    }

    /// Read-only access to a component.
    pub fn component(&self, id: ComponentId) -> Option<&ComponentInstance> {
        self.components.get(&id)
    }

    /// All components.
    pub fn components(&self) -> impl Iterator<Item = &ComponentInstance> {
        self.components.values()
    }

    /// All wires.
    pub fn wires(&self) -> impl Iterator<Item = &Wire> {
        self.wires.values()
    }

    /// All junctions.
    pub fn junctions(&self) -> &[Junction] {
        &self.junctions
    }

    /// Add a wire between two points.
    pub fn add_wire(&mut self, from: Point, to: Point) -> Result<WireId, SchematicError> {
        self.next_wire += 1;
        let id = WireId(self.next_wire);
        let wire = Wire::new(id, from, to)?;
        self.wires.insert(id, wire);
        Ok(id)
    }

    /// Remove a wire.
    pub fn remove_wire(&mut self, id: WireId) -> Result<Wire, SchematicError> {
        self.wires.remove(&id).ok_or(SchematicError::UnknownWire(id))
    }

    /// Route an orthogonal L-shaped path between two points.
    ///
    /// Degenerate segments (zero length) are skipped, and T-connections onto
    /// existing wires are preserved because wire endpoints are net anchors.
    pub fn route(&mut self, from: Point, to: Point) -> Result<Vec<WireId>, SchematicError> {
        if from == to {
            return Err(SchematicError::ZeroLengthWire { id: WireId(0) });
        }
        let mut ids = Vec::new();
        if from.x != to.x {
            // Horizontal first, then vertical.
            let bend = Point::new(to.x, from.y);
            if bend != from {
                ids.push(self.add_wire(from, bend)?);
            }
            if to != bend {
                ids.push(self.add_wire(bend, to)?);
            }
        } else {
            ids.push(self.add_wire(from, to)?);
        }
        Ok(ids)
    }

    /// Add an explicit junction at a point.
    pub fn add_junction(&mut self, position: Point) -> Junction {
        let j = Junction { position };
        if !self.junctions.contains(&j) {
            self.junctions.push(j);
        }
        j
    }

    /// Find a component whose pin sits at `point`.
    pub fn pin_at(&self, point: Point) -> Option<(ComponentId, &'static str)> {
        for comp in self.components.values() {
            for (name, pos) in comp.pins() {
                if pos == point {
                    return Some((comp.id, name));
                }
            }
        }
        None
    }

    /// Resolve connectivity into nets.
    ///
    /// Rules:
    /// 1. A wire endpoint connects to any wire endpoint, pin or junction at the
    ///    same coordinate.
    /// 2. A wire passes *through* a pin or junction coordinate: that connects
    ///    (pins on a wire body are intentional in EDA conventions).
    /// 3. Two wires crossing mid-segment connect **only** through a junction.
    pub fn resolve_nets(&self) -> Nets {
        let mut parent: HashMap<Point, Point> = HashMap::new();
        let mut sources: HashMap<Point, Vec<ConnectSource>> = HashMap::new();

        fn find(parent: &mut HashMap<Point, Point>, p: Point) -> Point {
            let root = match parent.get(&p) {
                Some(parent_point) if *parent_point != p => find(parent, *parent_point),
                _ => p,
            };
            parent.insert(p, root);
            root
        }
        fn union(parent: &mut HashMap<Point, Point>, a: Point, b: Point) {
            let ra = find(parent, a);
            let rb = find(parent, b);
            if ra != rb {
                parent.insert(ra, rb);
            }
        }

        let mut anchors: Vec<Point> = Vec::new();
        for comp in self.components.values() {
            for (name, pos) in comp.pins() {
                anchors.push(pos);
                sources.entry(pos).or_default().push(ConnectSource::Pin {
                    component: comp.id,
                    pin: name,
                });
            }
        }
        for wire in self.wires.values() {
            for endpoint in wire.endpoints() {
                anchors.push(endpoint);
                sources.entry(endpoint).or_default().push(ConnectSource::Wire(wire.id));
            }
        }
        for junction in &self.junctions {
            anchors.push(junction.position);
            sources.entry(junction.position).or_default().push(ConnectSource::Junction);
        }
        for anchor in &anchors {
            parent.entry(*anchor).or_insert(*anchor);
        }

        // Rule 1: wires connect endpoints lying on them (pins, junctions,
        // other wire endpoints).
        for wire in self.wires.values() {
            for anchor in &anchors {
                if *anchor != wire.from && *anchor != wire.to && wire.contains(*anchor) {
                    union(&mut parent, wire.from, *anchor);
                    union(&mut parent, wire.to, *anchor);
                }
            }
            union(&mut parent, wire.from, wire.to);
            // Endpoint-to-endpoint coincidence (wire A end on wire B end)
            for other in self.wires.values() {
                if other.id == wire.id {
                    continue;
                }
                for a in wire.endpoints() {
                    for b in other.endpoints() {
                        if a == b {
                            union(&mut parent, a, b);
                        }
                    }
                }
            }
        }

        // Assign net ids in deterministic order of first anchor.
        let mut root_to_net: BTreeMap<Point, NetId> = BTreeMap::new();
        for anchor in &anchors {
            let root = find(&mut parent, *anchor);
            let next = root_to_net.len() as u64 + 1;
            root_to_net.entry(root).or_insert(NetId(next));
        }
        let mut nets: BTreeMap<NetId, Vec<ConnectSource>> = BTreeMap::new();
        for (point, source_list) in &sources {
            let root = find(&mut parent, *point);
            let net = root_to_net[&root];
            nets.entry(net).or_default().extend(source_list.iter().cloned());
        }
        Nets { nets, point_net: sources.keys().map(|p| (*p, root_to_net[&find(&mut parent, *p)])).collect() }
    }

    /// Total number of placed components.
    pub fn component_count(&self) -> usize {
        self.components.len()
    }

    /// Bounding box of all geometry (for zoom-to-fit).
    pub fn bounds(&self) -> Option<(Point, Point)> {
        let mut min: Option<Point> = None;
        let mut max: Option<Point> = None;
        let mut visit = |p: Point| {
            min = Some(match min {
                None => p,
                Some(m) => Point::new(m.x.min(p.x), m.y.min(p.y)),
            });
            max = Some(match max {
                None => p,
                Some(m) => Point::new(m.x.max(p.x), m.y.max(p.y)),
            });
        };
        for c in self.components.values() {
            visit(c.position);
            for (_, p) in c.pins() {
                visit(p);
            }
        }
        for w in self.wires.values() {
            visit(w.from);
            visit(w.to);
        }
        match (min, max) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        }
    }
}

/// The resolved net table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Nets {
    /// Net -> members.
    pub nets: BTreeMap<NetId, Vec<ConnectSource>>,
    /// Coordinate -> net.
    pub point_net: BTreeMap<Point, NetId>,
}

impl Nets {
    /// Net containing a component pin, if any.
    pub fn net_of_pin(&self, component: ComponentId, pin: &str) -> Option<NetId> {
        self.nets.iter().find_map(|(net, members)| {
            members
                .iter()
                .any(|m| matches!(m, ConnectSource::Pin { component: c, pin: p } if *c == component && p.eq_ignore_ascii_case(pin)))
                .then_some(*net)
        })
    }

    /// Members of a net.
    pub fn members(&self, net: NetId) -> &[ConnectSource] {
        self.nets.get(&net).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// Net containing a point.
    pub fn net_of_point(&self, point: Point) -> Option<NetId> {
        self.point_net.get(&point).copied()
    }

    /// Number of nets with at least one pin or wire.
    pub fn count(&self) -> usize {
        self.nets.len()
    }

    /// True when two pins share a net.
    pub fn connected(&self, a: (ComponentId, &str), b: (ComponentId, &str)) -> bool {
        match (self.net_of_pin(a.0, a.1), self.net_of_pin(b.0, b.1)) {
            (Some(x), Some(y)) => x == y,
            _ => false,
        }
    }
}

/// Kind helper used by simulation dispatch.
pub fn kind_of(instance: &ComponentInstance) -> Option<ComponentKind> {
    spec_for(&instance.type_id).map(|s| match s.id {
        "mcu-atmega328p" | "mcu-atmega32" => ComponentKind::Mcu,
        "led" => ComponentKind::Led,
        "resistor" => ComponentKind::Resistor,
        "capacitor" => ComponentKind::Capacitor,
        "button" => ComponentKind::Button,
        "vcc" => ComponentKind::Vcc,
        "gnd" => ComponentKind::Gnd,
        "lcd-hd44780" => ComponentKind::Lcd,
        "seven-segment" => ComponentKind::SevenSegment,
        "uart-terminal" => ComponentKind::UartTerminal,
        "scope-probe" => ComponentKind::ScopeProbe,
        _ => unreachable!("spec ids are exhaustive by construction"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire_to_pin_schematic() -> (Schematic, ComponentId, ComponentId) {
        let mut s = Schematic::new();
        let led = s.add_component("led", "D1", Point::new(40, 10), Orientation::Deg0).unwrap();
        let res = s.add_component("resistor", "R1", Point::new(20, 10), Orientation::Deg0).unwrap();
        (s, led, res)
    }

    #[test]
    fn components_get_stable_unique_ids() {
        let mut s = Schematic::new();
        let a = s.add_component("led", "D1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let b = s.add_component("led", "D2", Point::new(10, 0), Orientation::Deg0).unwrap();
        assert_ne!(a, b);
        s.remove_component(a).unwrap();
        let c = s.add_component("led", "D3", Point::new(20, 0), Orientation::Deg0).unwrap();
        assert_ne!(c, a, "ids must never be reused");
        assert_eq!(s.component_count(), 2);
    }

    #[test]
    fn duplicate_reference_is_rejected() {
        let mut s = Schematic::new();
        s.add_component("led", "D1", Point::new(0, 0), Orientation::Deg0).unwrap();
        assert_eq!(
            s.add_component("led", "D1", Point::new(5, 0), Orientation::Deg0),
            Err(SchematicError::DuplicateReference("D1".into()))
        );
    }

    #[test]
    fn unknown_type_is_rejected() {
        let mut s = Schematic::new();
        assert!(matches!(
            s.add_component("flux-capacitor", "X1", Point::new(0, 0), Orientation::Deg0),
            Err(SchematicError::UnknownType(_))
        ));
    }

    #[test]
    fn wires_must_be_orthogonal_and_nonzero() {
        let mut s = Schematic::new();
        assert!(matches!(
            s.add_wire(Point::new(0, 0), Point::new(5, 5)),
            Err(SchematicError::DiagonalWire { .. })
        ));
        assert!(matches!(
            s.add_wire(Point::new(1, 1), Point::new(1, 1)),
            Err(SchematicError::ZeroLengthWire { .. })
        ));
        assert!(s.add_wire(Point::new(0, 0), Point::new(0, 10)).is_ok());
    }

    #[test]
    fn wire_connects_two_pins_it_touches() {
        let mut s = Schematic::new();
        let led = s.add_component("led", "D1", Point::new(40, 10), Orientation::Deg0).unwrap();
        let res = s.add_component("resistor", "R1", Point::new(20, 20), Orientation::Deg0).unwrap();
        let a = s.component(led).unwrap().pin_position("A").unwrap();
        let one = s.component(res).unwrap().pin_position("1").unwrap();
        s.route(a, one).unwrap();
        let nets = s.resolve_nets();
        assert!(nets.connected((led, "A"), (res, "1")));
        // The resistor's other pin and the LED's cathode are separate nets.
        assert!(!nets.connected((led, "A"), (res, "2")));
        assert!(!nets.connected((res, "1"), (res, "2")));
    }

    #[test]
    fn route_skips_degenerate_segments() {
        let mut s = Schematic::new();
        // Already vertically aligned: a single wire.
        let ids = s.route(Point::new(0, 0), Point::new(0, 10)).unwrap();
        assert_eq!(ids.len(), 1);
        // Diagonal endpoints: exactly two segments and a bend in between.
        let ids = s.route(Point::new(0, 0), Point::new(10, 10)).unwrap();
        assert_eq!(ids.len(), 2);
        // Same point is refused rather than creating a zero-length wire.
        assert!(s.route(Point::new(5, 5), Point::new(5, 5)).is_err());
    }

    #[test]
    fn crossing_wires_without_junction_are_not_connected() {
        let mut s = Schematic::new();
        s.add_wire(Point::new(0, 0), Point::new(0, 10)).unwrap();
        s.add_wire(Point::new(-5, 5), Point::new(5, 5)).unwrap();
        let nets = s.resolve_nets();
        assert!(!same_net(&nets, Point::new(0, 0), Point::new(-5, 5)));
        // Adding the junction connects them.
        s.add_junction(Point::new(0, 5));
        let nets = s.resolve_nets();
        assert!(same_net(&nets, Point::new(0, 0), Point::new(-5, 5)));
    }

    fn same_net(nets: &Nets, a: Point, b: Point) -> bool {
        nets.net_of_point(a).is_some() && nets.net_of_point(a) == nets.net_of_point(b)
    }

    #[test]
    fn pin_spanning_wire_body_connects() {
        let (mut s, _led, res) = wire_to_pin_schematic();
        let one = s.component(res).unwrap().pin_position("1").unwrap();
        // A wire whose body passes exactly through the resistor pin.
        s.add_wire(Point::new(one.x, one.y - 4), Point::new(one.x, one.y + 4)).unwrap();
        let nets = s.resolve_nets();
        let net = nets.net_of_pin(res, "1").unwrap();
        let members = nets.members(net);
        assert!(members.iter().any(|m| matches!(m, ConnectSource::Wire(_))));
    }

    #[test]
    fn removing_component_removes_attached_wires() {
        let (mut s, led, _res) = wire_to_pin_schematic();
        let a = s.component(led).unwrap().pin_position("A").unwrap();
        s.add_wire(a, Point::new(a.x + 10, a.y)).unwrap();
        assert_eq!(s.wires().count(), 1);
        s.remove_component(led).unwrap();
        assert_eq!(s.wires().count(), 0);
    }

    #[test]
    fn pin_positions_follow_orientation_and_mirroring() {
        let mut s = Schematic::new();
        let id = s.add_component("resistor", "R1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let p0 = s.component(id).unwrap().pin_position("1").unwrap();
        let comp = s.component_mut(id).unwrap();
        comp.orientation = Orientation::Deg180;
        let p180 = comp.pin_position("1").unwrap();
        assert_eq!(p0, Point::new(-12, -10));
        assert_eq!(p180, Point::new(12, 10));
        comp.orientation = Orientation::Deg0;
        comp.mirrored = true;
        assert_eq!(comp.pin_position("1").unwrap(), Point::new(12, -10));
    }

    #[test]
    fn unknown_pin_returns_none() {
        let mut s = Schematic::new();
        let id = s.add_component("led", "D1", Point::new(0, 0), Orientation::Deg0).unwrap();
        assert!(s.component(id).unwrap().pin_position("Z").is_none());
    }

    #[test]
    fn mcu_helpers() {
        let mut s = Schematic::new();
        let mcu = s.add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let inst = s.component(mcu).unwrap();
        assert!(inst.is_mcu());
        assert_eq!(inst.mcu_device(), Some("atmega328p"));
        assert!(inst.pin_position("PB5").is_some());
        assert_eq!(std::mem::size_of::<Orientation>(), 1);
    }

    #[test]
    fn bounds_cover_geometry() {
        let mut s = Schematic::new();
        assert!(s.bounds().is_none());
        s.add_component("led", "D1", Point::new(10, 10), Orientation::Deg0).unwrap();
        s.add_wire(Point::new(0, 0), Point::new(30, 0)).unwrap();
        let (min, max) = s.bounds().unwrap();
        // The LED symbol places pins 12 units left of its anchor.
        assert_eq!(min, Point::new(-2, 0));
        assert_eq!(max, Point::new(30, 10));
    }

    #[test]
    fn kind_mapping_is_exhaustive() {
        let mut s = Schematic::new();
        for spec in crate::component::COMPONENT_SPECS {
            let id = s.add_component(spec.id, &format!("X{}", spec.id), Point::new(0, 0), Orientation::Deg0).unwrap();
            assert!(kind_of(s.component(id).unwrap()).is_some());
        }
    }
}
