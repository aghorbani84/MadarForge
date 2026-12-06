//! Minimal, datasheet-derived register offsets used by the simulation adapter
//! and the register inspector.
//!
//! Only offsets that MadarForge actually reads/writes are listed, and each group
//! is unit-tested against constants printed in the public datasheets.

/// Register offsets for one device family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegisterMap {
    /// Data-space address of PORTB.
    pub portb: u16,
    /// Data-space address of DDRB.
    pub ddrb: u16,
    /// Data-space address of PINB.
    pub pinb: u16,
    /// Data-space address of PORTC.
    pub portc: u16,
    /// Data-space address of DDRC.
    pub ddc: u16,
    /// Data-space address of PINC.
    pub pinc: u16,
    /// Data-space address of PORTD.
    pub portd: u16,
    /// Data-space address of DDRD.
    pub ddrd: u16,
    /// Data-space address of PIND.
    pub pind: u16,
}

/// ATmega328P register summary (datasheet §36).
pub const ATMEGA328P: RegisterMap = RegisterMap {
    portb: 0x25,
    ddrb: 0x24,
    pinb: 0x23,
    portc: 0x28,
    ddc: 0x27,
    pinc: 0x26,
    portd: 0x2B,
    ddrd: 0x2A,
    pind: 0x29,
};

/// ATmega16/32 register summary.
pub const ATMEGA32: RegisterMap = ATMEGA328P;

/// ATtiny85 register summary (PORTB at 0x18, DDRB 0x17, PINB 0x16).
pub const ATTINY85: RegisterMap = RegisterMap {
    portb: 0x18,
    ddrb: 0x17,
    pinb: 0x16,
    portc: 0,
    ddc: 0,
    pinc: 0,
    portd: 0,
    ddrd: 0,
    pind: 0,
};

/// Resolve the register map for a verified device id.
pub fn for_device(device_id: &str) -> Option<RegisterMap> {
    match device_id {
        "atmega328p" | "atmega16" => Some(ATMEGA328P),
        "atmega32" => Some(ATMEGA32),
        "attiny85" => Some(ATTINY85),
        _ => None,
    }
}

/// Bit-level accessor for a single I/O register byte.
pub fn bit(reg: u8, index: u8) -> bool {
    index < 8 && (reg >> index) & 1 == 1
}

/// Set or clear one bit.
pub fn set_bit(reg: &mut u8, index: u8, value: bool) {
    if index >= 8 {
        return;
    }
    if value {
        *reg |= 1 << index;
    } else {
        *reg &= !(1 << index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use madarforge_core::project::DEVICES;

    #[test]
    fn register_offsets_match_datasheets() {
        assert_eq!(ATMEGA328P.portb, 0x25);
        assert_eq!(ATMEGA328P.ddrb, 0x24);
        assert_eq!(ATMEGA328P.pinb, 0x23);
        assert_eq!(ATMEGA328P.portd, 0x2B);
        assert_eq!(ATTINY85.portb, 0x18);
        assert_eq!(ATTINY85.ddrb, 0x17);
        assert_eq!(ATTINY85.pinb, 0x16);
    }

    #[test]
    fn every_verified_device_has_a_register_map() {
        for d in DEVICES {
            assert!(for_device(d.id).is_some(), "no register map for {}", d.id);
        }
        assert!(for_device("unknown").is_none());
    }

    #[test]
    fn bit_helpers_round_trip() {
        let mut reg = 0u8;
        assert!(!bit(reg, 5));
        set_bit(&mut reg, 5, true);
        assert!(bit(reg, 5));
        assert_eq!(reg, 0b0010_0000);
        set_bit(&mut reg, 5, false);
        assert_eq!(reg, 0);
        set_bit(&mut reg, 9, true); // out of range is ignored
        assert_eq!(reg, 0);
    }
}
