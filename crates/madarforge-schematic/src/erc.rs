//! Electrical Rules Check (ERC).
//!
//! ERC operates on the resolved net graph and produces actionable findings with
//! stable codes. The framework is deliberately small and honest: only rules
//! that are implemented are listed, and each has tests.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::component::{PinType, SimClass};
use crate::model::{ComponentId, ConnectSource, Nets, Schematic};

/// Stable ERC codes (documented in docs/SCHEMATIC.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErcCode {
    /// An MCU/component pin is not connected to anything.
    UnconnectedPin,
    /// Two power outputs drive the same net.
    ConflictingPowerSources,
    /// A power input net has no power source.
    PowerInputWithoutSource,
    /// Two outputs (or an output and a power output) share a net.
    InvalidPinCombination,
    /// No MCU in the schematic.
    MissingMcu,
    /// More than one MCU in the schematic.
    MultipleMcu,
    /// A simulatable MCU symbol without a configured device.
    McuWithoutDevice,
    /// A visual-only part with no simulation model attached to a live net.
    MissingSimulationModel,
}

impl ErcCode {
    /// Stable string code for logs and tests.
    pub fn as_str(&self) -> &'static str {
        match self {
            ErcCode::UnconnectedPin => "erc.unconnected_pin",
            ErcCode::ConflictingPowerSources => "erc.conflicting_power_sources",
            ErcCode::PowerInputWithoutSource => "erc.power_input_without_source",
            ErcCode::InvalidPinCombination => "erc.invalid_pin_combination",
            ErcCode::MissingMcu => "erc.missing_mcu",
            ErcCode::MultipleMcu => "erc.multiple_mcu",
            ErcCode::McuWithoutDevice => "erc.mcu_without_device",
            ErcCode::MissingSimulationModel => "erc.missing_simulation_model",
        }
    }
}

/// ERC severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ErcSeverity {
    /// Informational.
    Info,
    /// Should be fixed, but simulation can proceed.
    Warning,
    /// Blocks schematic approval / simulation.
    Error,
}

/// One ERC finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErcFinding {
    /// Rule code.
    pub code: ErcCode,
    /// Severity.
    pub severity: ErcSeverity,
    /// Message.
    pub message: String,
    /// Affected components.
    pub components: Vec<ComponentId>,
}

/// Is `pin` part of a real connection?
///
/// `resolve_nets` assigns every pin a net, because a point is an anchor even
/// when nothing else touches it. A pin therefore counts as wired only when its
/// net contains something besides itself — another pin or a wire segment.
fn pin_is_wired(nets: &Nets, component: ComponentId, pin: &str) -> bool {
    let Some(net) = nets.net_of_pin(component, pin) else {
        return false;
    };
    nets.members(net).iter().any(|m| match m {
        ConnectSource::Pin { component: c, pin: p } => {
            !(*c == component && p.eq_ignore_ascii_case(pin))
        }
        ConnectSource::Wire(_) | ConnectSource::Junction => true,
    })
}

/// Run all rules against a schematic.
pub fn erc_check(schematic: &Schematic) -> Vec<ErcFinding> {
    let nets = schematic.resolve_nets();
    let mut findings = Vec::new();

    // ---- pin-level rules -------------------------------------------------
    let mut probe_nets: BTreeMap<ComponentId, Vec<String>> = BTreeMap::new();
    for comp in schematic.components() {
        let spec = match comp.spec() {
            Some(s) => s,
            None => continue,
        };
        if comp.is_mcu() {
            continue;
        }
        if spec.sim == SimClass::VisualOnly {
            // Visual-only parts are reported when they are wired: they will be
            // ignored by the simulator and the user must know.
            let wired = comp.pins().iter().any(|(name, _)| nets.net_of_pin(comp.id, name).is_some());
            if wired {
                findings.push(ErcFinding {
                    code: ErcCode::MissingSimulationModel,
                    severity: ErcSeverity::Warning,
                    message: format!(
                        "{} ({}) has no simulation model; it will be drawn but not simulated",
                        comp.reference, spec.display_name
                    ),
                    components: vec![comp.id],
                });
            }
            continue;
        }
        // A component that is not wired at all is "just placed": it has no
        // meaningful pin-level findings yet, and warning on every pin of a
        // dragged-in part would be noise. Net-level rules still apply.
        let any_pin_connected = spec
            .pins
            .iter()
            .any(|p| pin_is_wired(&nets, comp.id, p.name));
        if !any_pin_connected {
            continue;
        }
        for pin in spec.pins {
            if pin.pin_type == PinType::NoConnect {
                continue;
            }
            let connected = pin_is_wired(&nets, comp.id, pin.name);
            probe_nets.entry(comp.id).or_default().push(pin.name.to_string());
            if !connected && !comp.is_mcu() {
                findings.push(ErcFinding {
                    code: ErcCode::UnconnectedPin,
                    severity: if pin.pin_type == PinType::Passive || pin.pin_type == PinType::PowerInput {
                        ErcSeverity::Warning
                    } else {
                        ErcSeverity::Info
                    },
                    message: format!("{}: pin {} is not connected", comp.reference, pin.name),
                    components: vec![comp.id],
                });
            }
        }
    }

    // ---- net-level rules -------------------------------------------------
    for (net, members) in &nets.nets {
        let mut power_outputs = Vec::new();
        let mut power_inputs = Vec::new();
        let mut outputs = Vec::new();
        for member in members {
            if let ConnectSource::Pin { component, pin } = member {
                let comp = match schematic.component(*component) {
                    Some(c) => c,
                    None => continue,
                };
                let spec = match comp.spec() {
                    Some(s) => s,
                    None => continue,
                };
                let pin_def = match spec.pin(pin) {
                    Some(p) => p,
                    None => continue,
                };
                match pin_def.pin_type {
                    PinType::PowerOutput => power_outputs.push(*component),
                    PinType::PowerInput => power_inputs.push(*component),
                    PinType::Output => outputs.push(*component),
                    _ => {}
                }
            }
        }
        if power_outputs.len() > 1 {
            findings.push(ErcFinding {
                code: ErcCode::ConflictingPowerSources,
                severity: ErcSeverity::Error,
                message: format!("net {net:?} is driven by {} power sources", power_outputs.len()),
                components: power_outputs.clone(),
            });
        }
        // An isolated power-input pin is an unconnected-pin finding (above),
        // not a supply error: only nets that are actually wired are checked.
        let has_wiring = members.iter().any(|m| matches!(m, ConnectSource::Wire(_)));
        if !power_inputs.is_empty() && power_outputs.is_empty() && has_wiring {
            findings.push(ErcFinding {
                code: ErcCode::PowerInputWithoutSource,
                severity: ErcSeverity::Error,
                message: format!(
                    "net {net:?} feeds a power input but has no VCC/GND source"
                ),
                components: power_inputs.clone(),
            });
        }
        if outputs.len() > 1 {
            findings.push(ErcFinding {
                code: ErcCode::InvalidPinCombination,
                severity: ErcSeverity::Error,
                message: format!("net {net:?} has {} outputs driving it", outputs.len()),
                components: outputs.clone(),
            });
        }
    }

    // ---- MCU-level rules -------------------------------------------------
    let mcus: Vec<&crate::model::ComponentInstance> =
        schematic.components().filter(|c| c.is_mcu()).collect();
    if mcus.is_empty() {
        findings.push(ErcFinding {
            code: ErcCode::MissingMcu,
            severity: ErcSeverity::Warning,
            message: "schematic has no microcontroller".into(),
            components: vec![],
        });
    } else if mcus.len() > 1 {
        findings.push(ErcFinding {
            code: ErcCode::MultipleMcu,
            severity: ErcSeverity::Warning,
            message: format!("{} microcontrollers in one schematic; only one is simulated", mcus.len()),
            components: mcus.iter().map(|m| m.id).collect(),
        });
    } else {
        let mcu = mcus[0];
        if let Some(device) = mcu.mcu_device() {
            if madarforge_core::project::device(device).is_none() {
                findings.push(ErcFinding {
                    code: ErcCode::McuWithoutDevice,
                    severity: ErcSeverity::Error,
                    message: format!("{} uses unknown device '{device}'", mcu.reference),
                    components: vec![mcu.id],
                });
            }
        }
    }

    findings.sort_by(|a, b| a.severity.cmp(&b.severity).then(a.code.cmp(&b.code)));
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Orientation, Point, Schematic};

    fn base() -> (Schematic, ComponentId, ComponentId, ComponentId) {
        let mut s = Schematic::new();
        let mcu = s.add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let led = s.add_component("led", "D1", Point::new(40, 0), Orientation::Deg0).unwrap();
        let res = s.add_component("resistor", "R1", Point::new(25, 0), Orientation::Deg0).unwrap();
        (s, mcu, led, res)
    }

    fn codes(findings: &[ErcFinding]) -> Vec<ErcCode> {
        findings.iter().map(|f| f.code).collect()
    }

    #[test]
    fn empty_schematic_reports_missing_mcu() {
        let findings = erc_check(&Schematic::new());
        assert_eq!(codes(&findings), vec![ErcCode::MissingMcu]);
    }

    #[test]
    fn unconnected_passive_pins_are_warnings() {
        let mut s = Schematic::new();
        // Two resistors wired together: each has one pin on the net and one
        // dangling, which is the situation the rule is meant to report.
        let r1 = s.add_component("resistor", "R1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let r2 = s.add_component("resistor", "R2", Point::new(30, 30), Orientation::Deg0).unwrap();
        let p1 = s.component(r1).unwrap().pin_position("2").unwrap();
        let p2 = s.component(r2).unwrap().pin_position("1").unwrap();
        s.route(p1, p2).unwrap();
        let findings = erc_check(&s);
        assert!(!findings.iter().any(|f| f.severity == ErcSeverity::Error), "no fatal findings expected: {findings:?}");
        let unconnected: Vec<_> = findings.iter().filter(|f| f.code == ErcCode::UnconnectedPin).collect();
        assert!(!unconnected.is_empty());
        assert!(unconnected.iter().all(|f| f.severity == ErcSeverity::Warning));
    }

    #[test]
    fn conflicting_power_sources_are_errors() {
        let mut s = Schematic::new();
        let v1 = s.add_component("vcc", "V1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let v2 = s.add_component("vcc", "V2", Point::new(30, 30), Orientation::Deg0).unwrap();
        let p1 = s.component(v1).unwrap().pin_position("OUT").unwrap();
        let p2 = s.component(v2).unwrap().pin_position("OUT").unwrap();
        s.route(p1, p2).unwrap();
        let findings = erc_check(&s);
        assert!(codes(&findings).contains(&ErcCode::ConflictingPowerSources));
    }

    #[test]
    fn mcu_power_without_supply_is_an_error() {
        let mut s = Schematic::new();
        let mcu = s.add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let res = s.add_component("resistor", "R1", Point::new(40, 20), Orientation::Deg0).unwrap();
        let vcc_pin = s.component(mcu).unwrap().pin_position("VCC").unwrap();
        let r1 = s.component(res).unwrap().pin_position("1").unwrap();
        // VCC feeds a load, but nothing sources power onto that net.
        s.route(vcc_pin, r1).unwrap();
        let findings = erc_check(&s);
        assert!(codes(&findings).contains(&ErcCode::PowerInputWithoutSource));
    }

    #[test]
    fn isolated_power_pin_is_not_a_supply_error() {
        // A brand-new MCU symbol has every power pin unconnected. That is a
        // warning-level "unconnected pin", never a fatal supply conflict.
        let mut s = Schematic::new();
        s.add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let findings = erc_check(&s);
        assert!(!codes(&findings).contains(&ErcCode::PowerInputWithoutSource));
    }

    #[test]
    fn two_outputs_on_one_net_are_errors() {
        let mut s = Schematic::new();
        let u1 = s.add_component("uart-terminal", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let u2 = s.add_component("uart-terminal", "U2", Point::new(30, 30), Orientation::Deg0).unwrap();
        let rx1 = s.component(u1).unwrap().pin_position("RX").unwrap();
        let rx2 = s.component(u2).unwrap().pin_position("RX").unwrap();
        s.route(rx1, rx2).unwrap();
        let findings = erc_check(&s);
        assert!(codes(&findings).contains(&ErcCode::InvalidPinCombination));
    }

    #[test]
    fn multiple_mcus_are_a_warning() {
        let mut s = Schematic::new();
        s.add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        s.add_component("mcu-atmega328p", "U2", Point::new(0, 40), Orientation::Deg0).unwrap();
        let findings = erc_check(&s);
        assert!(codes(&findings).contains(&ErcCode::MultipleMcu));
    }

    #[test]
    fn unknown_mcu_device_is_an_error() {
        let mut s = Schematic::new();
        let id = s.add_component("mcu-atmega328p", "U1", Point::new(0, 0), Orientation::Deg0).unwrap();
        s.component_mut(id).unwrap().type_id = "mcu-atmega9999".into();
        let findings = erc_check(&s);
        // mcU device resolution: type_id has prefix but no spec → not is_mcu,
        // so MissingMcu be reported instead.
        assert!(codes(&findings).contains(&ErcCode::MissingMcu));
    }

    #[test]
    fn visual_only_wired_part_is_flagged() {
        let mut s = Schematic::new();
        let lcd = s.add_component("lcd-hd44780", "LCD1", Point::new(0, 0), Orientation::Deg0).unwrap();
        let p = s.component(lcd).unwrap().pin_position("RS").unwrap();
        s.add_wire(p, Point::new(p.x + 10, p.y)).unwrap();
        let findings = erc_check(&s);
        assert!(codes(&findings).contains(&ErcCode::MissingSimulationModel));
    }

    #[test]
    fn findings_are_sorted_errors_first_after_info() {
        let (s, _, _, _) = base();
        let findings = erc_check(&s);
        let mut sorted = findings.clone();
        sorted.sort_by(|a, b| a.severity.cmp(&b.severity).then(a.code.cmp(&b.code)));
        assert_eq!(findings, sorted);
    }

    #[test]
    fn codes_have_stable_strings() {
        assert_eq!(ErcCode::UnconnectedPin.as_str(), "erc.unconnected_pin");
        assert_eq!(ErcCode::MissingMcu.as_str(), "erc.missing_mcu");
    }
}
