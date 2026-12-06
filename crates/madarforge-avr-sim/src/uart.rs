//! UART console decoding.
//!
//! simavr enables `AVR_UART_FLAG_STDIO` by default, so every byte the firmware
//! writes to `UDR0` is printed to the engine's stdout as a line
//! (`avr_uart.c`, `avr_uart_write`, `LOG_OUTPUT`). MadarForge reconstructs the
//! byte stream from those lines and splits it into display lines with
//! timestamps for the virtual serial monitor.
//!
//! This is real firmware output, not synthetic text: it only appears if the
//! firmware actually transmitted bytes.

/// One received UART line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UartLine {
    /// Milliseconds since simulation start, if the caller supplied a clock.
    pub time_ms: u64,
    /// Line content without the trailing newline.
    pub text: String,
}

/// Converts raw stdout chunks into [`UartLine`]s.
#[derive(Debug, Default, Clone)]
pub struct UartDecoder {
    current: String,
    time_ms: u64,
    /// Maximum retained length of one line, to bound memory on a firmware that
    /// never sends a newline.
    max_line_len: usize,
}

impl UartDecoder {
    /// Create a decoder with a default 4 KiB line limit.
    pub fn new() -> Self {
        Self { max_line_len: 4096, ..Self::default() }
    }

    /// Advance the internal clock (driven by the event loop).
    pub fn set_time(&mut self, time_ms: u64) {
        self.time_ms = time_ms;
    }

    /// Feed one engine chunk; returns completed lines.
    ///
    /// Only printable ASCII plus `\r` and `\n` is accepted. simavr wraps
    /// firmware output inside terminal escape sequences (green/normal), so
    /// ANSI escape sequences and non-printable bytes are stripped first.
    pub fn feed(&mut self, chunk: &str) -> Vec<UartLine> {
        let mut lines = Vec::new();
        let mut stripping_ansi = false;
        for ch in chunk.chars() {
            if stripping_ansi {
                if ch.is_ascii_alphabetic() {
                    stripping_ansi = false;
                }
                continue;
            }
            match ch {
                '\u{1b}' => stripping_ansi = true,
                '\n' => {
                    let text = std::mem::take(&mut self.current);
                    lines.push(UartLine { time_ms: self.time_ms, text });
                }
                '\r' => {}
                c if c.is_ascii_graphic() || c == ' ' || c == '\t' => {
                    if self.current.len() < self.max_line_len {
                        self.current.push(c);
                    }
                }
                _ => {}
            }
        }
        lines
    }

    /// Remaining partial line (used when the simulation stops mid-line).
    pub fn finish(&mut self) -> Option<UartLine> {
        if self.current.is_empty() {
            None
        } else {
            let text = std::mem::take(&mut self.current);
            Some(UartLine { time_ms: self.time_ms, text })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_plain_lines() {
        let mut d = UartDecoder::new();
        d.set_time(42);
        let lines = d.feed("MadarForge UART echo\nrx: A\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "MadarForge UART echo");
        assert_eq!(lines[0].time_ms, 42);
        assert_eq!(lines[1].text, "rx: A");
    }

    #[test]
    fn strips_simavr_color_escapes() {
        let mut d = UartDecoder::new();
        let lines = d.feed("\u{1b}[32mHello\u{1b}[0m\n");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello");
    }

    #[test]
    fn crlf_becomes_one_line() {
        let mut d = UartDecoder::new();
        let lines = d.feed("a\r\nb\r\n");
        assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn partial_lines_are_completed_later() {
        let mut d = UartDecoder::new();
        assert!(d.feed("hel").is_empty());
        let lines = d.feed("lo\n");
        assert_eq!(lines[0].text, "hello");
    }

    #[test]
    fn finish_returns_trailing_partial_line() {
        let mut d = UartDecoder::new();
        d.feed("no newline");
        let last = d.finish().unwrap();
        assert_eq!(last.text, "no newline");
        assert!(d.finish().is_none());
    }

    #[test]
    fn line_length_is_bounded() {
        let mut d = UartDecoder::new();
        d.max_line_len = 8;
        let lines = d.feed(&format!("{}\n", "x".repeat(1000)));
        assert_eq!(lines[0].text.len(), 8);
    }

    #[test]
    fn non_ascii_noise_is_dropped() {
        let mut d = UartDecoder::new();
        let lines = d.feed("ab\u{0}\u{7}cd\n");
        assert_eq!(lines[0].text, "abcd");
    }
}
