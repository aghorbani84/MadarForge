//! UI-agnostic simulation event stream.
//!
//! The engine adapter produces events; the UI consumes them. Nothing in this
//! module knows about egui, and nothing here fabricates signals: every event
//! originates from simavr output that was actually observed.

use std::time::Duration;

/// A logic-level transition observed on a pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinChange {
    /// Signal name (`PB5`).
    pub signal: String,
    /// New level (0/1).
    pub value: u8,
    /// Simulation timestamp in nanoseconds.
    pub time_ns: u64,
}

/// What kind of event happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimEventKind {
    /// The engine started.
    Started,
    /// A pin changed level.
    Pin(PinChange),
    /// A UART line was received from the firmware.
    UartLine {
        /// Milliseconds since simulation start.
        time_ms: u64,
        /// Line content.
        text: String,
    },
    /// A diagnostic line from the engine (banner, warning, error).
    EngineLog {
        /// Severity of the log line.
        level: EngineLogLevel,
        /// Log text.
        text: String,
    },
    /// The engine exited.
    Exited {
        /// Process exit code, if the process reported one.
        code: Option<i32>,
        /// True when the run was stopped by MadarForge (user stop or cap).
        cancelled: bool,
    },
}

/// Severity of engine log lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EngineLogLevel {
    /// Informational.
    Info,
    /// Warning.
    Warning,
    /// Error.
    Error,
}

/// One event in the simulation stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimEvent {
    /// Monotonic sequence number (helps ordering in the UI log).
    pub seq: u64,
    /// Wall-clock offset since simulation start.
    pub wall: Duration,
    /// Simulation time in nanoseconds, when known.
    pub sim_time_ns: Option<u64>,
    /// Payload.
    pub kind: SimEventKind,
}

impl SimEvent {
    /// Short single-line description for logs.
    pub fn describe(&self) -> String {
        match &self.kind {
            SimEventKind::Started => "engine started".into(),
            SimEventKind::Pin(p) => format!("{} = {}", p.signal, p.value),
            SimEventKind::UartLine { text, .. } => format!("uart: {text}"),
            SimEventKind::EngineLog { level, text } => format!("{level:?}: {text}"),
            SimEventKind::Exited { code, cancelled } => {
                format!("exited code={code:?} cancelled={cancelled}")
            }
        }
    }
}

/// Accumulates pin transitions into time-bucketed waveforms for the scope and
/// logic analyzer. Memory is bounded: only the last `capacity` events per
/// signal are retained.
#[derive(Debug, Clone)]
pub struct WaveformBuffer {
    /// Per-signal transition list.
    pub signals: std::collections::BTreeMap<String, Vec<PinChange>>,
    capacity_per_signal: usize,
}

impl WaveformBuffer {
    /// Create a buffer retaining up to `capacity_per_signal` edges per signal.
    pub fn new(capacity_per_signal: usize) -> Self {
        Self { signals: Default::default(), capacity_per_signal }
    }

    /// Record a change.
    pub fn push(&mut self, change: PinChange) {
        let entry = self.signals.entry(change.signal.clone()).or_default();
        entry.push(change);
        if entry.len() > self.capacity_per_signal {
            let excess = entry.len() - self.capacity_per_signal;
            entry.drain(..excess);
        }
    }

    /// Signals tracked.
    pub fn signal_names(&self) -> Vec<&str> {
        self.signals.keys().map(|s| s.as_str()).collect()
    }

    /// Current level of a signal (last observed value).
    pub fn level(&self, signal: &str) -> Option<u8> {
        self.signals.get(signal).and_then(|v| v.last()).map(|c| c.value)
    }

    /// Count of observed high→low and low→high edges.
    pub fn edge_counts(&self, signal: &str) -> (usize, usize) {
        let mut rising = 0;
        let mut falling = 0;
        let mut prev: Option<u8> = None;
        for change in self.signals.get(signal).into_iter().flatten() {
            if let Some(p) = prev {
                if p == 0 && change.value == 1 {
                    rising += 1;
                } else if p == 1 && change.value == 0 {
                    falling += 1;
                }
            }
            prev = Some(change.value);
        }
        (rising, falling)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(sig: &str, value: u8, time_ns: u64) -> PinChange {
        PinChange { signal: sig.into(), value, time_ns }
    }

    #[test]
    fn buffer_tracks_level_and_edges() {
        let mut buf = WaveformBuffer::new(64);
        for (i, v) in [1u8, 0, 1, 0, 1].iter().enumerate() {
            buf.push(change("PB5", *v, i as u64 * 1000));
        }
        assert_eq!(buf.level("PB5"), Some(1));
        assert_eq!(buf.edge_counts("PB5"), (2, 2));
        assert_eq!(buf.signal_names(), vec!["PB5"]);
    }

    #[test]
    fn buffer_is_bounded() {
        let mut buf = WaveformBuffer::new(4);
        for i in 0..100u64 {
            buf.push(change("PB5", (i % 2) as u8, i));
        }
        assert_eq!(buf.signals["PB5"].len(), 4);
        assert_eq!(buf.signals["PB5"].last().unwrap().time_ns, 99);
    }

    #[test]
    fn unknown_signal_is_none() {
        let buf = WaveformBuffer::new(8);
        assert!(buf.level("PB5").is_none());
        assert_eq!(buf.edge_counts("PB5"), (0, 0));
    }

    #[test]
    fn describe_is_readable() {
        let ev = SimEvent {
            seq: 1,
            wall: Duration::from_millis(2),
            sim_time_ns: Some(1000),
            kind: SimEventKind::Pin(change("PB5", 1, 1000)),
        };
        assert_eq!(ev.describe(), "PB5 = 1");
    }
}
