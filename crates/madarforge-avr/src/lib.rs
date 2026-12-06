//! AVR support data used by the IDE, the programmer and the simulator.
//!
//! This crate is intentionally **data + pure functions**: the Intel HEX reader,
//! the verified register tables needed to drive GPIO from the simulator
//! adapter, and the pin-name mapping used by the schematic MCU symbol.
//!
//! Register offsets below are taken from the public ATmega328P, ATmega16/32 and
//! ATtiny25/45/85 datasheets ("Register Summary" sections) and are covered by
//! unit tests against known constants. Nothing here is derived from proprietary
//! material or from disassembly.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod hex;
pub mod pinmap;
pub mod registers;

pub use hex::{HexError, IntelHex};
pub use pinmap::{pin_for_portbit, PinRef};
pub use registers::RegisterMap;
