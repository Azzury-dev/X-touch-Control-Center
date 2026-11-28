//! Events emitted to the frontend: names and payloads.

use std::time::Instant;

use serde::Serialize;

/// X-Touch connection status. Payload: [`XTouchStatus`].
pub const XTOUCH_STATUS: &str = "xtouch-status";
/// Batch of MIDI log entries (every 50 ms). Payload: `Vec<MidiLogEntry>`.
pub const MIDI_LOG: &str = "midi-log";
/// Configuration changed. Payload: `AppConfig`.
pub const CONFIG_CHANGED: &str = "config-changed";
/// State shown on the surface (~30 Hz while it changes). Payload: `SurfaceSnapshot`.
pub const SURFACE_STATE: &str = "surface-state";
/// Voicemeeter status. Payload: `VmStatus`.
pub const VM_STATUS: &str = "vm-status";
/// OBS status (connection, scenes, sources). Payload: `ObsStatus`.
pub const OBS_STATUS: &str = "obs-status";
/// Status of the Ableton ports. Payload: `AbletonStatus`.
pub const ABLETON_STATUS: &str = "ableton-status";
/// Windows audio (applications currently playing sound). Payload: `WinAudioStatus`.
pub const WIN_AUDIO_STATUS: &str = "win-audio-status";
/// A physical control was just touched (Learn mode, highlight). Payload: [`ControlActivity`].
pub const CONTROL_ACTIVITY: &str = "control-activity";

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct XTouchStatus {
    pub connected: bool,
    pub input_port: Option<String>,
    pub output_port: Option<String>,
    /// Last connection error (e.g. the port is already open in another application).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ControlActivity {
    /// Text id of the control (`btn.mute.1`, ...).
    pub control: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogDir {
    In,
    Out,
    Info,
}

#[derive(Debug, Clone, Serialize)]
pub struct MidiLogEntry {
    pub id: u64,
    /// Milliseconds since the engine started.
    pub t: f64,
    pub dir: LogDir,
    /// Bytes as hex (empty for an `Info` entry).
    pub raw: String,
    pub desc: String,
}

/// Past this, the oldest entries of a batch are dropped.
const LOG_MAX_PENDING: usize = 1000;

/// Log entries waiting to be sent to the frontend.
pub struct LogBuffer {
    entries: Vec<MidiLogEntry>,
    next_id: u64,
    started: Instant,
}

impl LogBuffer {
    pub fn new() -> Self {
        LogBuffer { entries: Vec::new(), next_id: 0, started: Instant::now() }
    }

    pub fn push(&mut self, dir: LogDir, raw: String, desc: String) {
        if self.entries.len() >= LOG_MAX_PENDING {
            self.entries.remove(0);
        }
        self.next_id += 1;
        self.entries.push(MidiLogEntry {
            id: self.next_id,
            t: self.started.elapsed().as_secs_f64() * 1000.0,
            dir,
            raw,
            desc,
        });
    }

    pub fn take(&mut self) -> Vec<MidiLogEntry> {
        std::mem::take(&mut self.entries)
    }
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self::new()
    }
}
