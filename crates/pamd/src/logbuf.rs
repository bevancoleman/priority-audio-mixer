//! The last log lines, kept in memory so a client (the GUI's Log page, `pamctl log`) can show
//! what the daemon has been doing without reading the journal or a terminal. It is a
//! `tracing` layer, so it records exactly the lines that go to the usual log.

use std::{
    collections::VecDeque,
    fmt::Write as _,
    sync::{Arc, Mutex, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tracing::{Event, Level, Subscriber, field::Visit};
use tracing_subscriber::{Layer, layer::Context};

/// How many lines are kept.
pub const CAPACITY: usize = 1000;

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogLine {
    /// Counts up from 1, so a client can ask for what is newer than what it has.
    pub seq: u64,
    /// Milliseconds since 1970 (UTC).
    pub time_ms: u64,
    /// `ERROR`, `WARN`, `INFO`, `DEBUG` or `TRACE`.
    pub level: &'static str,
    /// The message, with any extra fields as `name=value`.
    pub text: String,
}

#[derive(Debug, Default)]
struct Inner {
    lines: VecDeque<LogLine>,
    last_seq: u64,
}

/// The shared buffer. Clones see the same lines.
#[derive(Debug, Clone, Default)]
pub struct LogBuffer(Arc<Mutex<Inner>>);

/// 0 is the most serious.
fn rank(level: &str) -> u8 {
    match level.to_ascii_uppercase().as_str() {
        "ERROR" => 0,
        "WARN" | "WARNING" => 1,
        "INFO" => 2,
        "DEBUG" => 3,
        _ => 4,
    }
}

impl LogBuffer {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // A panic elsewhere must not stop the log.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Add a line, dropping the oldest when the buffer is full.
    pub fn push(&self, time_ms: u64, level: &'static str, text: String) {
        let mut inner = self.lock();
        inner.last_seq += 1;
        let seq = inner.last_seq;
        if inner.lines.len() == CAPACITY {
            inner.lines.pop_front();
        }
        inner.lines.push_back(LogLine {
            seq,
            time_ms,
            level,
            text,
        });
    }

    /// The sequence number of the newest line, 0 when there are none.
    #[must_use]
    pub fn last_seq(&self) -> u64 {
        self.lock().last_seq
    }

    /// Lines newer than `seq`, at least as serious as `min_level` (`error`, `warn`, `info`,
    /// `debug`), oldest first.
    #[must_use]
    pub fn since(&self, seq: u64, min_level: &str) -> Vec<LogLine> {
        let limit = rank(min_level);
        self.lock()
            .lines
            .iter()
            .filter(|l| l.seq > seq && rank(l.level) <= limit)
            .cloned()
            .collect()
    }
}

/// Collects an event's message and fields into one sentence.
#[derive(Default)]
struct Sentence {
    message: String,
    fields: String,
}

impl Visit for Sentence {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.fields, " {}={value:?}", field.name());
        }
    }
}

impl<S: Subscriber> Layer<S> for LogBuffer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut sentence = Sentence::default();
        event.record(&mut sentence);
        let level = match *event.metadata().level() {
            Level::ERROR => "ERROR",
            Level::WARN => "WARN",
            Level::INFO => "INFO",
            Level::DEBUG => "DEBUG",
            Level::TRACE => "TRACE",
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        self.push(
            now,
            level,
            format!("{}{}", sentence.message, sentence.fields),
        );
    }
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;

    #[test]
    fn the_oldest_lines_are_dropped_when_full() {
        let log = LogBuffer::default();
        for n in 0..CAPACITY as u64 + 5 {
            log.push(n, "INFO", format!("line {n}"));
        }
        let all = log.since(0, "info");
        assert_eq!(all.len(), CAPACITY);
        assert_eq!(all[0].text, "line 5");
        assert_eq!(log.last_seq(), CAPACITY as u64 + 5);
    }

    #[test]
    fn a_client_asks_for_what_is_newer_and_at_least_as_serious() {
        let log = LogBuffer::default();
        log.push(1, "INFO", "one".into());
        log.push(2, "WARN", "two".into());
        log.push(3, "ERROR", "three".into());
        log.push(4, "DEBUG", "four".into());
        let texts = |lines: Vec<LogLine>| lines.into_iter().map(|l| l.text).collect::<Vec<_>>();
        assert_eq!(texts(log.since(1, "info")), ["two", "three"]);
        assert_eq!(texts(log.since(0, "warn")), ["two", "three"]);
        assert_eq!(texts(log.since(0, "error")), ["three"]);
        assert_eq!(
            texts(log.since(0, "debug")),
            ["one", "two", "three", "four"]
        );
        assert_eq!(log.since(4, "debug").len(), 0);
    }

    #[test]
    fn the_layer_records_what_the_daemon_logs_in_one_sentence() {
        let log = LogBuffer::default();
        let subscriber = tracing_subscriber::registry().with(log.clone());
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("`mumble` started speaking (level {:.3})", 0.214);
            tracing::warn!(port = 7, "hotkeys not registered");
        });
        let lines = log.since(0, "debug");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].level, "INFO");
        assert_eq!(lines[0].text, "`mumble` started speaking (level 0.214)");
        assert_eq!(lines[1].level, "WARN");
        assert_eq!(lines[1].text, "hotkeys not registered port=7");
        assert!(lines[0].time_ms > 0 && lines[1].seq == lines[0].seq + 1);
    }
}
