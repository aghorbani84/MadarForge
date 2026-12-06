//! Intel HEX reader (public Intel HEX specification, no proprietary code).
//!
//! Supports record types 00 (data), 01 (EOF), 02 (extended segment address),
//! 03 (start segment address, ignored for flash), 04 (extended linear
//! address) and 05 (start linear address, ignored). Rejects malformed
//! checksums, truncated records, and out-of-range addresses instead of
//! silently producing a corrupt image.

use std::fmt;

/// Maximum flash image we are willing to construct (16 MiB, far above any AVR).
const MAX_IMAGE: usize = 16 * 1024 * 1024;

/// Errors produced while parsing Intel HEX.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HexError {
    /// A line has an invalid character.
    #[error("line {line}: invalid hex digit")]
    InvalidDigit {
        /// 1-based line number.
        line: usize,
    },
    /// A line is too short to be a record.
    #[error("line {line}: record too short")]
    TooShort {
        /// 1-based line number.
        line: usize,
    },
    /// Byte count does not match the payload length.
    #[error("line {line}: byte count mismatch (declared {declared}, found {found})")]
    CountMismatch {
        /// 1-based line number.
        line: usize,
        /// Declared byte count.
        declared: usize,
        /// Actual payload length.
        found: usize,
    },
    /// Checksum did not validate.
    #[error("line {line}: checksum mismatch")]
    Checksum {
        /// 1-based line number.
        line: usize,
    },
    /// Unsupported record type.
    #[error("line {line}: unsupported record type {kind:02X}")]
    UnsupportedRecord {
        /// 1-based line number.
        line: usize,
        /// Record type byte.
        kind: u8,
    },
    /// Address outside the supported image.
    #[error("line {line}: address 0x{address:04X} outside supported range")]
    AddressOutOfRange {
        /// 1-based line number.
        line: usize,
        /// Absolute address.
        address: u32,
    },
    /// No EOF record found.
    #[error("missing EOF record")]
    MissingEof,
    /// Data after EOF.
    #[error("line {line}: data after EOF record")]
    DataAfterEof {
        /// 1-based line number.
        line: usize,
    },
}

/// A parsed firmware image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntelHex {
    /// Linear flash image (gaps filled with 0xFF).
    data: Vec<u8>,
    /// Highest address written plus one.
    end: usize,
    /// Lowest address written.
    start: usize,
}

impl IntelHex {
    /// Parse Intel HEX text.
    pub fn parse(text: &str) -> Result<Self, HexError> {
        let mut data: Vec<u8> = Vec::new();
        let mut base: u32 = 0;
        let mut eof = false;
        let mut start = usize::MAX;
        let mut end = 0usize;
        for (idx, raw) in text.lines().enumerate() {
            let line_no = idx + 1;
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if eof {
                return Err(HexError::DataAfterEof { line: line_no });
            }
            if !line.starts_with(':') {
                return Err(HexError::TooShort { line: line_no });
            }
            let bytes = decode_hex(&line[1..]).map_err(|_| HexError::InvalidDigit { line: line_no })?;
            if bytes.len() < 5 {
                return Err(HexError::TooShort { line: line_no });
            }
            let declared = bytes[0] as usize;
            if bytes.len() != declared + 5 {
                return Err(HexError::CountMismatch {
                    line: line_no,
                    declared,
                    found: bytes.len().saturating_sub(5),
                });
            }
            let sum: u8 = bytes.iter().fold(0u8, |acc, b| acc.wrapping_add(*b));
            if sum != 0 {
                return Err(HexError::Checksum { line: line_no });
            }
            let addr = u16::from_be_bytes([bytes[1], bytes[2]]) as u32;
            let kind = bytes[3];
            let payload = &bytes[4..4 + declared];
            match kind {
                0x00 => {
                    let absolute = base
                        .checked_add(addr)
                        .ok_or(HexError::AddressOutOfRange { line: line_no, address: base })?;
                    let absolute_usize = absolute as usize;
                    if absolute_usize >= MAX_IMAGE {
                        return Err(HexError::AddressOutOfRange { line: line_no, address: absolute });
                    }
                    let needed = absolute_usize + payload.len();
                    if data.len() < needed {
                        data.resize(needed.max(data.len()), 0xFF);
                    }
                    data[absolute_usize..needed].copy_from_slice(payload);
                    start = start.min(absolute_usize);
                    end = end.max(needed);
                }
                0x01 => eof = true,
                0x02 => {
                    if declared != 2 {
                        return Err(HexError::CountMismatch { line: line_no, declared, found: declared });
                    }
                    base = u16::from_be_bytes([payload[0], payload[1]]) as u32 * 16;
                }
                0x03 => { /* start segment address: not used for flash */ }
                0x04 => {
                    if declared != 2 {
                        return Err(HexError::CountMismatch { line: line_no, declared, found: declared });
                    }
                    base = u16::from_be_bytes([payload[0], payload[1]]) as u32 * 65536;
                }
                0x05 => { /* start linear address: not used for flash */ }
                other => return Err(HexError::UnsupportedRecord { line: line_no, kind: other }),
            }
        }
        if !eof {
            return Err(HexError::MissingEof);
        }
        Ok(Self {
            data,
            end,
            start: if start == usize::MAX { 0 } else { start },
        })
    }

    /// Parse a file from disk.
    pub fn from_file(path: &std::path::Path) -> Result<Self, std::io::Error> {
        let text = std::fs::read_to_string(path)?;
        Self::parse(&text).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))
    }

    /// Number of bytes written by the file (end address).
    pub fn len(&self) -> usize {
        self.end
    }

    /// True when the image has no data records.
    pub fn is_empty(&self) -> bool {
        self.end == 0
    }

    /// Lowest address written.
    pub fn start_address(&self) -> usize {
        self.start
    }

    /// The byte at `address`, or `None` when past the end.
    pub fn byte(&self, address: usize) -> Option<u8> {
        self.data.get(address).copied()
    }

    /// Read a slice; gaps are 0xFF as in flash.
    pub fn read(&self, address: usize, len: usize) -> Vec<u8> {
        (address..address + len)
            .map(|a| self.data.get(a).copied().unwrap_or(0xFF))
            .collect()
    }

    /// Full image (gaps are 0xFF).
    pub fn image(&self) -> &[u8] {
        &self.data
    }

    /// Write the image back as canonical Intel HEX (continuous 16-byte records).
    pub fn to_string_canonical(&self) -> String {
        let mut out = String::new();
        let mut addr = 0usize;
        while addr < self.end {
            let take = (self.end - addr).min(16);
            let base = (addr >> 16) as u16;
            if addr % 65536 == 0 || addr == 0 {
                out.push_str(&record(0x04, 0, &base.to_be_bytes()));
            }
            out.push_str(&record(0x00, (addr & 0xFFFF) as u16, &self.data[addr..addr + take]));
            addr += take;
        }
        out.push_str(":00000001FF\n");
        out
    }
}

fn decode_hex(s: &str) -> Result<Vec<u8>, ()> {
    if s.len() % 2 != 0 {
        return Err(());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for pair in bytes.chunks(2) {
        let hi = (pair[0] as char).to_digit(16).ok_or(())?;
        let lo = (pair[1] as char).to_digit(16).ok_or(())?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

fn record(kind: u8, address: u16, payload: &[u8]) -> String {
    let mut bytes = Vec::with_capacity(payload.len() + 5);
    bytes.push(payload.len() as u8);
    bytes.extend_from_slice(&address.to_be_bytes());
    bytes.push(kind);
    bytes.extend_from_slice(payload);
    let sum = bytes.iter().fold(0u8, |acc, b| acc.wrapping_add(*b));
    let checksum = sum.wrapping_neg();
    bytes.push(checksum);
    let mut out = String::from(":");
    for b in bytes {
        out.push_str(&format!("{b:02X}"));
    }
    out.push('\n');
    out
}

impl fmt::Display for IntelHex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IntelHex({} bytes, {:#X}..{:#X})", self.len(), self.start, self.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Checksums computed independently from the Intel HEX specification.
    const SAMPLE: &str = ":100000000C9434000C943E000C943E000C943E0082\n\
                          :00000001FF\n";

    #[test]
    fn parses_simple_image() {
        let hex = IntelHex::parse(SAMPLE).unwrap();
        assert_eq!(hex.len(), 16);
        assert_eq!(hex.byte(0), Some(0x0C));
        assert!(!hex.is_empty());
    }

    #[test]
    fn checksum_error_is_detected() {
        let bad = ":100000000C9434000C943E000C943E000C943E0083\n:00000001FF\n";
        assert_eq!(IntelHex::parse(bad), Err(HexError::Checksum { line: 1 }));
    }

    #[test]
    fn missing_eof_is_an_error() {
        let without_eof = SAMPLE.replace(":00000001FF\n", "");
        assert_eq!(IntelHex::parse(&without_eof), Err(HexError::MissingEof));
    }

    #[test]
    fn data_after_eof_is_an_error() {
        let text = format!("{SAMPLE}:00000001FF\n");
        assert!(matches!(IntelHex::parse(&text), Err(HexError::DataAfterEof { .. })));
    }

    #[test]
    fn extended_linear_address_is_applied() {
        // Base 0x0001 (>> 16), then data at 0x0000 -> address 0x10000.
        let text = ":020000040001F9\n:02000000AABB99\n:00000001FF\n";
        let hex = IntelHex::parse(text).unwrap();
        assert_eq!(hex.byte(0x10000), Some(0xAA));
        assert_eq!(hex.byte(0x10001), Some(0xBB));
        assert_eq!(hex.start_address(), 0x10000);
    }

    #[test]
    fn truncated_and_malformed_lines_are_rejected() {
        assert!(matches!(IntelHex::parse(":0102"), Err(HexError::TooShort { .. })));
        assert!(matches!(IntelHex::parse(":00000001F"), Err(HexError::InvalidDigit { .. })));
        // Record type 0x06 is not defined by the Intel HEX specification.
        assert!(matches!(
            IntelHex::parse(":020000060001F7\n:00000001FF\n"),
            Err(HexError::UnsupportedRecord { kind: 0x06, .. })
        ));
    }

    #[test]
    fn round_trip_is_stable() {
        let hex = IntelHex::parse(SAMPLE).unwrap();
        let canonical = hex.to_string_canonical();
        let again = IntelHex::parse(&canonical).unwrap();
        assert_eq!(hex.image(), again.image());
    }

    #[test]
    fn read_past_end_returns_flash_erased_value() {
        let hex = IntelHex::parse(SAMPLE).unwrap();
        assert_eq!(hex.read(14, 4), vec![0x3E, 0x00, 0xFF, 0xFF]);
        assert_eq!(hex.byte(9999), None);
    }

    #[test]
    fn display_is_informative() {
        let hex = IntelHex::parse(SAMPLE).unwrap();
        assert!(hex.to_string().contains("16 bytes"));
    }

    #[test]
    fn from_file_works() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fw.hex");
        std::fs::write(&path, SAMPLE).unwrap();
        assert_eq!(IntelHex::from_file(&path).unwrap().len(), 16);
    }
}
