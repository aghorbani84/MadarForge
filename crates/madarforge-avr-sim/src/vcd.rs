//! Parser for simavr's **text** VCD output (`simavr --output -`).
//!
//! simavr prints, for every traced signal change:
//!
//! ```text
//! 123.45678 PB5: 0x0 -> 0x1
//! ```
//!
//! (time in milliseconds since simulation start, from `sim_vcd_file.c`,
//! `_avr_vcd_notify`). The header block (`$timescale`, `$scope`, `$var`, ...)
//! is not printed in text mode. Values are 1-bit for `portpin` traces, so
//! `0x0 -> 0x1` means "went high".
//!
//! The parser is strict: malformed lines are reported to the caller instead of
//! being silently dropped, because a silently wrong trace would produce a
//! plausible-but-false LED animation.

/// Errors produced while parsing text VCD.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VcdTraceError {
    /// A line had the time but no `name: old -> new` payload.
    #[error("malformed trace line: {0}")]
    Malformed(String),
    /// The signal name is empty.
    #[error("trace line has an empty signal name: {0}")]
    EmptySignal(String),
    /// The numeric value could not be parsed.
    #[error("invalid value in trace line: {0}")]
    BadValue(String),
}

/// One parsed change from a text VCD stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VcdChange {
    /// Simulation time in nanoseconds.
    pub time_ns: u64,
    /// Signal name as reported by simavr (e.g. `PB5`).
    pub signal: String,
    /// New logic value (0 or 1 for port pins).
    pub value: u8,
}

/// Incremental text-VCD parser.
#[derive(Debug, Default, Clone)]
pub struct TextVcdParser {
    pending: String,
}

impl TextVcdParser {
    /// Create an empty parser.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a chunk of stdout; returns completed changes.
    pub fn feed(&mut self, chunk: &str) -> Result<Vec<VcdChange>, VcdTraceError> {
        self.pending.push_str(chunk);
        let mut out = Vec::new();
        while let Some(pos) = self.pending.find('\n') {
            let line: String = self.pending.drain(..=pos).collect();
            let line = line.trim_end_matches(['\r', '\n']).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(change) = Self::parse_line(line)? {
                out.push(change);
            }
        }
        Ok(out)
    }

    /// Parse one line, returning a change when the line is a trace record.
    ///
    /// Returns `Ok(None)` for legitimate non-trace output (simavr banners such
    /// as `Loaded 274 .text`, `uart_pty_init: ...`), which the caller forwards
    /// to the log instead.
    pub fn parse_line(line: &str) -> Result<Option<VcdChange>, VcdTraceError> {
        // Trace lines start with a decimal number followed by whitespace.
        let (time_token, rest) = match line.split_once(char::is_whitespace) {
            Some(pair) => pair,
            None => return Ok(None),
        };
        if !time_token.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            return Ok(None);
        }
        let time_ms: f64 = match time_token.parse() {
            Ok(v) => v,
            Err(_) => return Ok(None),
        };
        // "NAME: old -> new"
        let Some((name_part, value_part)) = rest.split_once(':') else {
            return Ok(None);
        };
        let Some((old, new)) = value_part.split_once("->") else {
            // A time-prefixed line that is not a change record: malformed.
            return Err(VcdTraceError::Malformed(line.to_string()));
        };
        let name = name_part.trim();
        if name.is_empty() {
            return Err(VcdTraceError::EmptySignal(line.to_string()));
        }
        let _old = parse_value(old.trim()).ok_or_else(|| VcdTraceError::BadValue(line.to_string()))?;
        let new = parse_value(new.trim()).ok_or_else(|| VcdTraceError::BadValue(line.to_string()))?;
        let time_ns = (time_ms * 1_000_000.0).round() as u64;
        Ok(Some(VcdChange { time_ns, signal: name.to_string(), value: new }))
    }
}

fn parse_value(text: &str) -> Option<u8> {
    let trimmed = text.trim();
    if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok().map(|v| v as u8)
    } else {
        trimmed.parse::<u32>().ok().map(|v| v as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_single_change() {
        let change = TextVcdParser::parse_line("123.45678 PB5: 0x0 -> 0x1").unwrap().unwrap();
        assert_eq!(change.signal, "PB5");
        assert_eq!(change.value, 1);
        assert_eq!(change.time_ns, 123_456_780);
    }

    #[test]
    fn non_trace_banner_lines_are_ignored() {
        assert!(TextVcdParser::parse_line("Loaded 274 .text at address 0x0").unwrap().is_none());
        assert!(TextVcdParser::parse_line("uart_pty_init: ...").unwrap().is_none());
        assert!(TextVcdParser::parse_line("").unwrap().is_none());
    }

    #[test]
    fn malformed_value_is_an_error() {
        let err = TextVcdParser::parse_line("10.0 PB5: 0x0 -> nope").unwrap_err();
        assert!(matches!(err, VcdTraceError::BadValue(_)));
    }

    #[test]
    fn missing_arrow_is_malformed() {
        let err = TextVcdParser::parse_line("10.0 PB5: 1").unwrap_err();
        assert!(matches!(err, VcdTraceError::Malformed(_)));
    }

    #[test]
    fn incremental_feed_handles_partial_lines() {
        let mut parser = TextVcdParser::new();
        assert!(parser.feed("1.0 PB5: 0x0 -> 0").unwrap().is_empty());
        let changes = parser.feed("x1\n2.0 PB5: 0x1 -> 0x0\n").unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].value, 1);
        assert_eq!(changes[1].value, 0);
        assert!(changes[1].time_ns > changes[0].time_ns);
    }

    #[test]
    fn crlf_is_tolerated() {
        let mut parser = TextVcdParser::new();
        let changes = parser.feed("5.5 PD2: 0x1 -> 0x0\r\n").unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].signal, "PD2");
    }

    #[test]
    fn multiple_signals_are_parsed() {
        let mut parser = TextVcdParser::new();
        let changes = parser
            .feed("1.0 PB5: 0x0 -> 0x1\n1.0 PD2: 0x1 -> 0x0\n2.0 PB5: 0x1 -> 0x0\n")
            .unwrap();
        assert_eq!(changes.len(), 3);
        let signals: Vec<&str> = changes.iter().map(|c| c.signal.as_str()).collect();
        assert_eq!(signals, ["PB5", "PD2", "PB5"]);
    }
}
