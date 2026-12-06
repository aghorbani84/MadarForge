//! Versioned, persistent simulation scenario.
//!
//! A scenario couples a schematic with the firmware and simulation parameters.
//! It is saved as `schematics/<name>.json` and is fully self-describing so the
//! simulator can be driven headlessly from the CLI.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::component::spec_for;
use crate::model::{ComponentId, ComponentInstance, Junction, Orientation, Point, Schematic, Wire, WireId};

/// Current scenario schema version.
/// Schema version of the persisted scenario format.
///
/// Bumped to 2 when symbol pin geometry became explicit (`Symbol` + per-pin
/// connect points): a version-1 file stores wire coordinates that were derived
/// from the old left-edge pin ladder, so loading it into the new geometry would
/// silently show disconnected wires. Rejecting the file is honest; guessing is
/// not.
pub const SCENARIO_SCHEMA_VERSION: u32 = 2;

/// Persisted component instance (stable ids).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioComponent {
    /// Instance id.
    pub id: u64,
    /// Type id.
    pub type_id: String,
    /// Reference designator.
    pub reference: String,
    /// Grid position.
    pub position: [i32; 2],
    /// Orientation.
    pub orientation: Orientation,
    /// Mirrored flag.
    #[serde(default)]
    pub mirrored: bool,
    /// Properties.
    #[serde(default)]
    pub properties: std::collections::BTreeMap<String, String>,
}

/// Persisted wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScenarioWire {
    /// Wire id.
    pub id: u64,
    /// Endpoint A.
    pub from: [i32; 2],
    /// Endpoint B.
    pub to: [i32; 2],
}

/// Errors while (de)serializing scenarios.
#[derive(Debug, thiserror::Error)]
pub enum ScenarioError {
    /// JSON parse/serialize error.
    #[error("scenario JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Unsupported schema version.
    #[error("scenario schema {found} is not supported (expected {expected})")]
    SchemaMismatch {
        /// Found version.
        found: u32,
        /// Expected version.
        expected: u32,
    },
    /// Reference to a missing component type.
    #[error("scenario references unknown component type '{0}'")]
    UnknownComponent(String),
    /// Wire is invalid.
    #[error("scenario contains an invalid wire: {0}")]
    InvalidWire(String),
}

/// A saved simulation scenario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    /// Schema version.
    pub schema_version: u32,
    /// Scenario name.
    pub name: String,
    /// Firmware artifact, project-relative (usually `build/<fw>.elf`).
    pub firmware: String,
    /// Simulated clock in Hz.
    pub clock_hz: u32,
    /// Simulation speed multiplier (1.0 = real time).
    pub speed: f32,
    /// Components.
    pub components: Vec<ScenarioComponent>,
    /// Wires.
    pub wires: Vec<ScenarioWire>,
    /// Junctions.
    pub junctions: Vec<[i32; 2]>,
}

impl Scenario {
    /// Build from a schematic.
    pub fn from_schematic(
        name: &str,
        firmware: &str,
        clock_hz: u32,
        schematic: &Schematic,
    ) -> Self {
        let mut components: Vec<ScenarioComponent> = schematic
            .components()
            .map(|c| ScenarioComponent {
                id: c.id.0,
                type_id: c.type_id.clone(),
                reference: c.reference.clone(),
                position: [c.position.x, c.position.y],
                orientation: c.orientation,
                mirrored: c.mirrored,
                properties: c.properties.clone(),
            })
            .collect();
        components.sort_by_key(|c| c.id);
        let mut wires: Vec<ScenarioWire> = schematic
            .wires()
            .map(|w| ScenarioWire {
                id: w.id.0,
                from: [w.from.x, w.from.y],
                to: [w.to.x, w.to.y],
            })
            .collect();
        wires.sort_by_key(|w| w.id);
        let junctions = schematic.junctions().iter().map(|j| [j.position.x, j.position.y]).collect();
        Self {
            schema_version: SCENARIO_SCHEMA_VERSION,
            name: name.to_string(),
            firmware: firmware.to_string(),
            clock_hz,
            speed: 1.0,
            components,
            wires,
            junctions,
        }
    }

    /// Rebuild a schematic from the scenario, validating every reference.
    pub fn to_schematic(&self) -> Result<Schematic, ScenarioError> {
        let mut s = Schematic::new();
        for c in &self.components {
            if spec_for(&c.type_id).is_none() {
                return Err(ScenarioError::UnknownComponent(c.type_id.clone()));
            }
            let _ = c.id; // ids are informational; the schematic assigns fresh ones
            let id = s
                .add_component(&c.type_id, &c.reference, Point::new(c.position[0], c.position[1]), c.orientation)
                .map_err(|e| ScenarioError::InvalidWire(e.to_string()))?;
            if let Some(inst) = s.component_mut(id) {
                inst.mirrored = c.mirrored;
                inst.properties = c.properties.clone();
            }
        }
        for w in &self.wires {
            s.add_wire(
                Point::new(w.from[0], w.from[1]),
                Point::new(w.to[0], w.to[1]),
            )
            .map_err(|e| ScenarioError::InvalidWire(e.to_string()))?;
        }
        for j in &self.junctions {
            s.add_junction(Point::new(j[0], j[1]));
        }
        Ok(s)
    }

    /// Serialize to pretty JSON.
    pub fn to_json(&self) -> Result<String, ScenarioError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Parse JSON, enforcing the schema version.
    pub fn from_json(text: &str) -> Result<Self, ScenarioError> {
        #[derive(Deserialize)]
        struct Probe {
            schema_version: u32,
        }
        let probe: Probe = serde_json::from_str(text)?;
        if probe.schema_version != SCENARIO_SCHEMA_VERSION {
            return Err(ScenarioError::SchemaMismatch {
                found: probe.schema_version,
                expected: SCENARIO_SCHEMA_VERSION,
            });
        }
        Ok(serde_json::from_str(text)?)
    }

    /// Save atomically to `path`.
    pub fn save(&self, path: &Path) -> Result<(), ScenarioError> {
        let text = self.to_json()?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Load from `path`.
    pub fn load(path: &Path) -> Result<Self, ScenarioError> {
        let text = std::fs::read_to_string(path)?;
        Self::from_json(&text)
    }
}

// Keep unused imports intentionally referenced for future extensions.
#[allow(dead_code)]
fn _types(_: ComponentId, _: ComponentInstance, _: Junction, _: Wire, _: WireId) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn blink() -> Schematic {
        let mut s = Schematic::new();
        let mcu = s.add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        // Below the MCU's pin rows, so the route bends below the body instead of
        // running along the pin column (which would short neighbouring pins).
        let led = s.add_component("led", "D1", Point::new(50, 40), Orientation::Deg0).unwrap();
        let pb5 = s.component(mcu).unwrap().pin_position("PB5").unwrap();
        let anode = s.component(led).unwrap().pin_position("A").unwrap();
        s.route(pb5, anode).unwrap();
        s.component_mut(led).unwrap().properties.insert("color".into(), "red".into());
        s
    }

    #[test]
    fn round_trip_preserves_engineering_state() {
        let s = blink();
        let scenario = Scenario::from_schematic("blink", "build/blink.elf", 16_000_000, &s);
        let json = scenario.to_json().unwrap();
        let back = Scenario::from_json(&json).unwrap();
        assert_eq!(scenario.to_json().unwrap(), back.to_json().unwrap());
        let rebuilt = back.to_schematic().unwrap();
        assert_eq!(rebuilt.component_count(), s.component_count());
        assert_eq!(rebuilt.wires().count(), s.wires().count());
        assert_eq!(rebuilt.junctions().len(), s.junctions().len());
        let netlist_a = crate::netlist::export_netlist(&s);
        let netlist_b = crate::netlist::export_netlist(&rebuilt);
        assert!(netlist_b.pins_connected(("U1", "PB5"), ("D1", "A")));
        assert_eq!(netlist_a.nets.len(), netlist_b.nets.len());
    }

    #[test]
    fn schema_mismatch_is_rejected() {
        let s = blink();
        let mut scenario = Scenario::from_schematic("x", "build/x.elf", 8_000_000, &s);
        scenario.schema_version = 7;
        let json = scenario.to_json().unwrap();
        assert!(matches!(
            Scenario::from_json(&json),
            Err(ScenarioError::SchemaMismatch { found: 7, expected: 2 })
        ));
    }

    #[test]
    fn unknown_component_type_is_rejected() {
        let s = blink();
        let mut scenario = Scenario::from_schematic("x", "build/x.elf", 8_000_000, &s);
        scenario.components[0].type_id = "alien".into();
        assert!(matches!(scenario.to_schematic(), Err(ScenarioError::UnknownComponent(_))));
    }

    #[test]
    fn save_and_load_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.json");
        let scenario = Scenario::from_schematic("blink", "build/blink.elf", 16_000_000, &blink());
        scenario.save(&path).unwrap();
        let loaded = Scenario::load(&path).unwrap();
        assert_eq!(loaded.to_json().unwrap(), scenario.to_json().unwrap());
    }

    #[test]
    fn defaults_are_applied_for_new_fields() {
        let json = r#"{"schema_version":2,"name":"x","firmware":"build/x.elf","clock_hz":16000000,"speed":1.0,
            "components":[{"id":1,"type_id":"led","reference":"D1","position":[0,0],"orientation":"deg0"}],
            "wires":[],"junctions":[]}"#;
        let scenario = Scenario::from_json(json).unwrap();
        assert!(scenario.components[0].properties.is_empty());
        assert!(!scenario.components[0].mirrored);
    }
}
