//! The schematic domain model.
//!
//! A schematic is an explicit graph — **not** a bag of screen coordinates:
//!
//! * [`component`] defines part types with pins and electrical pin types,
//! * [`model`] holds placed component instances, wires and junctions, with a
//!   union-find net resolver so connectivity is derived from the graph,
//! * [`erc`] validates the graph against electrical rules,
//! * [`netlist`] exports a stable, simulation-ready netlist,
//! * [`scenario`] persists a full schematic + simulation scenario as a
//!   versioned JSON file.
//!
//! The canvas is a *view* of this model; the model is the source of truth.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod component;
pub mod erc;
pub mod model;
pub mod netlist;
pub mod scenario;

pub use component::{
    ComponentKind, ComponentSpec, PinDef, PinType, SimClass, Symbol, COMPONENT_SPECS, spec_for,
};
pub use erc::{erc_check, ErcCode, ErcFinding, ErcSeverity};
pub use model::{
    ComponentId, ComponentInstance, Junction, NetId, Orientation, Point, Schematic, SchematicError,
    Wire, WireId,
};
pub use netlist::{export_netlist, Netlist, NetlistEntry};
pub use scenario::{Scenario, ScenarioError, SCENARIO_SCHEMA_VERSION};
