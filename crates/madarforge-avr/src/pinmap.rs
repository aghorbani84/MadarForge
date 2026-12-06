//! Pin naming for the schematic MCU symbol and the simulator adapter.
//!
//! AVR port-bit names (`PB5`, `PD2`, …) are the only names MadarForge uses
//! electrically; physical package pin numbers are deliberately **not** modelled
//! yet because they differ per package and must be verified per device
//! datasheet. [`pin_for_portbit`] translates a symbolic pin to the register the
//! simulator must observe.

/// A symbolic MCU pin, e.g. port B bit 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PinRef {
    /// Port letter (A–L).
    pub port: char,
    /// Bit index 0–7.
    pub bit: u8,
}

impl PinRef {
    /// Construct a pin reference; port must be an ASCII letter and bit < 8.
    pub fn new(port: char, bit: u8) -> Option<Self> {
        let port = port.to_ascii_uppercase();
        if port.is_ascii_uppercase() && bit < 8 {
            Some(Self { port, bit })
        } else {
            None
        }
    }

    /// Symbolic name (`PB5`).
    pub fn name(&self) -> String {
        format!("P{}{}", self.port, self.bit)
    }
}

/// Parse a symbolic pin (`PB5`, `pd2`, `PB 5`) into a [`PinRef`].
pub fn pin_for_portbit(input: &str) -> Option<PinRef> {
    let compact: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let mut chars = compact.chars();
    let Some(first) = chars.next() else { return None };
    if !first.eq_ignore_ascii_case(&'p') {
        return None;
    }
    let port = chars.next()?.to_ascii_uppercase();
    let bit_char = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let bit = bit_char.to_digit(10)? as u8;
    PinRef::new(port, bit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_forms() {
        assert_eq!(pin_for_portbit("PB5"), PinRef::new('B', 5));
        assert_eq!(pin_for_portbit("pd2"), PinRef::new('D', 2));
        assert_eq!(pin_for_portbit("P B 5"), PinRef::new('B', 5));
        assert_eq!(pin_for_portbit("PB5").unwrap().name(), "PB5");
    }

    #[test]
    fn rejects_invalid() {
        assert!(pin_for_portbit("PB9").is_none());
        assert!(pin_for_portbit("B5").is_none());
        assert!(pin_for_portbit("PB51").is_none());
        assert!(pin_for_portbit("P15").is_none());
        assert!(pin_for_portbit("").is_none());
        assert!(PinRef::new('1', 0).is_none());
    }
}
