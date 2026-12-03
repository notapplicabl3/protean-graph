//! A frame log for a real window, to find what a headless run cannot show. It is off unless
//! `PROTEAN_RUNE_FRAME_LOG` names a file. Then each frame of each window adds one line:
//! the window, the frame's number, its outcome, when it started and when its encoding finished,
//! its cost from the start to that point, the part of that cost before the encode (`update`),
//! the refresh it aimed at and the display's rate. Times are milliseconds from the log's start. Rune's own `RUNE_COMMIT_BUDGET_MS` names the cause of a slow commit.

use rune::{FrameEncoded, FrameOutcome};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The variable that names the log's file.
pub const VARIABLE: &str = "PROTEAN_RUNE_FRAME_LOG";

/// One open log, shared by the windows.
#[derive(Clone)]
pub struct FrameLog {
    out: Arc<Mutex<(BufWriter<File>, Instant, u32)>>,
}

impl FrameLog {
    /// The log that the environment asks for; `None` when it asks for none or the file does not
    /// open.
    pub fn from_env() -> Option<FrameLog> {
        let path = std::env::var_os(VARIABLE)?;
        let file = File::create(path).ok()?;
        Some(FrameLog {
            out: Arc::new(Mutex::new((BufWriter::new(file), Instant::now(), 0))),
        })
    }

    /// The report for one window's frames.
    pub fn recorder(&self, window: &'static str) -> impl FnMut(&FrameEncoded) + 'static {
        let out = self.out.clone();
        move |frame: &FrameEncoded| {
            let Ok(mut guard) = out.lock() else { return };
            let (file, origin, lines) = &mut *guard;
            let ms = |t: Instant| t.saturating_duration_since(*origin).as_secs_f64() * 1000.0;
            let outcome = match frame.outcome() {
                FrameOutcome::Drawn => "drawn",
                FrameOutcome::Unchanged => "unchanged",
                FrameOutcome::Skipped => "skipped",
                _ => "other",
            };
            let cost = frame
                .started()
                .map(|s| frame.at().saturating_duration_since(s).as_secs_f64() * 1000.0);
            let opt = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v:.3}"));
            let _ = writeln!(
                file,
                "{window} {} {outcome} start={} at={:.3} cost={} update={} aim={} hz={}",
                frame.seq(),
                opt(frame.started().map(ms)),
                ms(frame.at()),
                opt(cost),
                opt(frame.update_ms()),
                opt(frame.presents_at().map(ms)),
                opt(frame.refresh_hz()),
            );
            *lines += 1;
            if *lines % 60 == 0 {
                let _ = file.flush();
            }
        }
    }
}
