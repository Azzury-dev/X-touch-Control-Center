//! MIDI connection to a device: the X-Touch, and the loopMIDI ports of the
//! Ableton relay.
//!
//! Each device gets its own watcher thread, which:
//! - scans the ports every 2 s (hotplug: plugged in / unplugged);
//! - owns the midir connections (created and dropped on that same thread);
//! - sends the outgoing messages it receives over a channel ([`MidiOut`]).
//!
//! Incoming messages are delivered straight from the midir callback (a WinMM
//! thread) through `on_event`, without going through the watcher: minimal latency.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use serde::Serialize;

/// Port scan interval (hotplug).
const SCAN_INTERVAL: Duration = Duration::from_secs(2);
/// Delay before retrying after a send error.
const RETRY_AFTER_ERROR: Duration = Duration::from_millis(500);
const CLIENT_NAME: &str = "X-Touch Control Center";

/// Events reported by a watcher.
#[derive(Debug, Clone)]
pub enum PortEvent {
    Connected { input: String, output: String },
    Disconnected { reason: String },
    /// Ports found but impossible to open (usually already open in another
    /// application). Only emitted when the error changes.
    ConnectFailed { error: String },
    /// A complete incoming MIDI message.
    Message(Vec<u8>),
}

enum OutMsg {
    Data(Vec<u8>),
    Flush(SyncSender<()>),
}

/// The sending side of a device. Cloneable, usable from any thread.
#[derive(Clone)]
pub struct MidiOut {
    tx: Sender<OutMsg>,
}

impl MidiOut {
    /// An output wired to nothing (tests): messages are dropped.
    pub fn detached() -> Self {
        let (tx, _rx) = mpsc::channel();
        MidiOut { tx }
    }

    /// Sends a message (silently dropped when the device is absent).
    pub fn send(&self, bytes: Vec<u8>) {
        let _ = self.tx.send(OutMsg::Data(bytes));
    }

    /// Waits until the messages already queued have left (at most `timeout`).
    pub fn flush(&self, timeout: Duration) -> bool {
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if self.tx.send(OutMsg::Flush(ack_tx)).is_err() {
            return false;
        }
        ack_rx.recv_timeout(timeout).is_ok()
    }
}

pub type PortMatcher = Box<dyn Fn(&str) -> bool + Send>;
type EventSink = Arc<dyn Fn(PortEvent) + Send + Sync>;

/// Which ports to open for a device.
pub struct PortSpec {
    /// Short name (thread name, logs).
    pub label: String,
    pub input: PortMatcher,
    pub output: PortMatcher,
}

/// Starts a device's watcher. `on_event` is called from the watcher thread
/// (connect / disconnect) and from the MIDI callback (messages), so it has to be
/// fast - typically just pushing into a channel.
pub fn spawn_watcher<F>(spec: PortSpec, on_event: F) -> MidiOut
where
    F: Fn(PortEvent) + Send + Sync + 'static,
{
    let (tx, rx) = mpsc::channel();
    let on_event: EventSink = Arc::new(on_event);
    thread::Builder::new()
        .name(format!("midi-{}", spec.label))
        .spawn(move || Watcher { spec, on_event, conn: None, last_error: None }.run(rx))
        .expect("spawning the MIDI thread");
    MidiOut { tx }
}

struct Connection {
    // Kept alive: closing it would stop the input callback.
    _input: MidiInputConnection<()>,
    output: MidiOutputConnection,
    input_name: String,
    output_name: String,
}

struct Watcher {
    spec: PortSpec,
    on_event: EventSink,
    conn: Option<Connection>,
    last_error: Option<String>,
}

impl Watcher {
    fn run(mut self, rx: Receiver<OutMsg>) {
        let mut next_scan = Instant::now();
        loop {
            if Instant::now() >= next_scan {
                self.scan();
                next_scan = Instant::now() + SCAN_INTERVAL;
            }
            match rx.recv_timeout(next_scan.saturating_duration_since(Instant::now())) {
                Ok(OutMsg::Data(bytes)) => {
                    if !self.write(&bytes) {
                        next_scan = Instant::now() + RETRY_AFTER_ERROR;
                    }
                }
                // The channel is FIFO: once the Flush is read, everything before it is gone.
                Ok(OutMsg::Flush(ack)) => {
                    let _ = ack.send(());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    /// `false` when the send failed (the connection is then closed).
    fn write(&mut self, bytes: &[u8]) -> bool {
        let Some(conn) = self.conn.as_mut() else {
            return true;
        };
        match conn.output.send(bytes) {
            Ok(()) => true,
            Err(e) => {
                self.drop_connection(format!("MIDI send error: {e}"));
                false
            }
        }
    }

    fn scan(&mut self) {
        if let Some(conn) = &self.conn {
            if !still_present(conn) {
                self.drop_connection("device unplugged".into());
            }
            return;
        }

        match self.try_connect() {
            Ok(Some(conn)) => {
                log::info!("[{}] connected: in '{}', out '{}'", self.spec.label, conn.input_name, conn.output_name);
                self.last_error = None;
                let event = PortEvent::Connected {
                    input: conn.input_name.clone(),
                    output: conn.output_name.clone(),
                };
                self.conn = Some(conn);
                (self.on_event)(event);
            }
            Ok(None) => {}
            Err(error) => {
                if self.last_error.as_ref() != Some(&error) {
                    log::warn!("[{}] {error}", self.spec.label);
                    self.last_error = Some(error.clone());
                    (self.on_event)(PortEvent::ConnectFailed { error });
                }
            }
        }
    }

    fn drop_connection(&mut self, reason: String) {
        if self.conn.take().is_some() {
            log::info!("[{}] disconnected: {reason}", self.spec.label);
            (self.on_event)(PortEvent::Disconnected { reason });
        }
    }

    /// `Ok(None)` when the ports are not (all) present.
    fn try_connect(&self) -> Result<Option<Connection>, String> {
        let mut midi_in = MidiInput::new(CLIENT_NAME).map_err(|e| e.to_string())?;
        // Keep SysEx (the surface's replies), ignore clock and active sensing.
        midi_in.ignore(Ignore::TimeAndActiveSense);
        let midi_out = MidiOutput::new(CLIENT_NAME).map_err(|e| e.to_string())?;

        let in_port = midi_in.ports().into_iter().find_map(|p| {
            let name = midi_in.port_name(&p).ok()?;
            (self.spec.input)(name.as_str()).then_some((p, name))
        });
        let out_port = midi_out.ports().into_iter().find_map(|p| {
            let name = midi_out.port_name(&p).ok()?;
            (self.spec.output)(name.as_str()).then_some((p, name))
        });
        let (Some((in_port, input_name)), Some((out_port, output_name))) = (in_port, out_port) else {
            return Ok(None);
        };

        let sink = self.on_event.clone();
        let input = midi_in
            .connect(
                &in_port,
                "xtouch-cc-in",
                move |_stamp, msg, _| sink(PortEvent::Message(msg.to_vec())),
                (),
            )
            .map_err(|e| format!("cannot open the input '{input_name}' ({e}). Is the port already used by another application?"))?;
        let output = midi_out
            .connect(&out_port, "xtouch-cc-out")
            .map_err(|e| format!("cannot open the output '{output_name}' ({e}). Is the port already used by another application?"))?;

        Ok(Some(Connection { _input: input, output, input_name, output_name }))
    }
}

/// Do both ports of the connection still exist? If enumeration fails they are
/// assumed present, so a hiccup never looks like an unplug.
fn still_present(conn: &Connection) -> bool {
    let Ok(ports) = list_ports() else {
        return true;
    };
    ports.inputs.contains(&conn.input_name) && ports.outputs.contains(&conn.output_name)
}

#[derive(Debug, Clone, Serialize)]
pub struct MidiPorts {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}

/// Every MIDI port on the system.
pub fn list_ports() -> Result<MidiPorts, String> {
    let midi_in = MidiInput::new(CLIENT_NAME).map_err(|e| e.to_string())?;
    let midi_out = MidiOutput::new(CLIENT_NAME).map_err(|e| e.to_string())?;
    Ok(MidiPorts {
        inputs: midi_in.ports().iter().filter_map(|p| midi_in.port_name(p).ok()).collect(),
        outputs: midi_out.ports().iter().filter_map(|p| midi_out.port_name(p).ok()).collect(),
    })
}

/// An X-Touch port: the name contains "X-Touch" (case-insensitive), excluding the
/// X-Touch Extender ("X-Touch-Ext").
pub fn is_xtouch_port(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains("x-touch") && !name.contains("ext")
}

pub fn xtouch_spec() -> PortSpec {
    PortSpec {
        label: "xtouch".into(),
        input: Box::new(is_xtouch_port),
        output: Box::new(is_xtouch_port),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xtouch_port_matching() {
        assert!(is_xtouch_port("X-Touch"));
        assert!(is_xtouch_port("X-TOUCH INT"));
        assert!(is_xtouch_port("2- X-Touch"));
        assert!(!is_xtouch_port("X-Touch-Ext"));
        assert!(!is_xtouch_port("loopMIDI Port"));
        assert!(!is_xtouch_port("Microsoft GS Wavetable Synth"));
    }
}
