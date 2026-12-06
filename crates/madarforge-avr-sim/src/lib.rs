//! Simulation backend: a real `simavr` process adapter.
//!
//! # What is real here
//!
//! This module drives the upstream **simavr** engine; it never animates a
//! firmware on its own. The adapter:
//!
//! * builds a validated argument vector for `simavr` (no shell, bounded run);
//! * requests the MCU's GPIO pins as VCD traces using simavr's documented
//!   `--add-trace` / `--output` interface, parsed back into pin-change events
//!   ([`vcd`]);
//! * captures the MCU's UART bytes from simavr's console output ([`uart`]);
//! * turns both into a UI-agnostic event stream plus per-pin waveform data for
//!   the virtual oscilloscope and logic analyzer.
//!
//! Capabilities we do **not** claim: analog/mixed-signal simulation (no analog
//! engine is attached yet), and peripheral fidelity beyond what the selected
//! simavr core implements.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod engine;
pub mod events;
pub mod model;
pub mod uart;
pub mod vcd;

pub use engine::{SimError, SimLaunch, SimavrEngine, TraceCapability};
pub use events::{PinChange, SimEvent, SimEventKind};
pub use model::{pin_changes_from_netlist, PinBinding};
pub use uart::{UartDecoder, UartLine};
pub use vcd::{VcdTraceError, TextVcdParser};

/// MCU names accepted by `simavr -m`, derived from the verified device table.
pub fn simavr_core_for(device_id: &str) -> Option<&'static str> {
    madarforge_core::project::device(device_id).map(|d| d.sim_core)
}

/// True when the device has a simavr core we exercise in integration tests.
pub fn is_simulation_verified(device_id: &str) -> bool {
    matches!(simavr_core_for(device_id), Some(core) if !core.is_empty())
}
