//! Mackie relay to Ableton Live, over two virtual MIDI ports (loopMIDI).
//!
//! In Live: Preferences -> Link, Tempo & MIDI -> "MackieControl" control surface,
//! with its input set to the app's "to Live" port and its output to the "from Live"
//! port. The app sits between the X-Touch and Live:
//! - X-Touch to Live: everything is relayed, except the global shortcuts (F keys);
//! - Live to X-Touch: everything is relayed while the Ableton profile is active, and
//!   always recorded into a shadow mirror ([`AbletonLink::shadow`]), so coming back
//!   to the Ableton profile re-syncs the surface instantly.

use std::time::Duration;

use serde::Serialize;

use crate::config::AbletonSettings;
use crate::mackie::ids;
use crate::midi::device::{self, MidiOut, PortEvent, PortSpec};
use crate::surface::Surface;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AbletonStatus {
    pub configured: bool,
    pub connected: bool,
    pub to_live: String,
    pub from_live: String,
    pub error: Option<String>,
}

pub struct AbletonLink {
    settings: AbletonSettings,
    out: Option<MidiOut>,
    /// What Live would be showing on the surface, even while another profile is active.
    pub shadow: Surface,
    /// Live has already sent enough to fill the LCDs (otherwise force a resync).
    warm: bool,
    status: AbletonStatus,
}

impl AbletonLink {
    /// Opens the ports when `settings` is complete. `on_event` receives Live's messages.
    pub fn new(settings: AbletonSettings, on_event: impl Fn(PortEvent) + Send + Sync + 'static) -> Self {
        let mut link = AbletonLink {
            settings: AbletonSettings::default(),
            out: None,
            shadow: Surface::new(MidiOut::detached()),
            warm: false,
            status: AbletonStatus::default(),
        };
        link.configure(settings, on_event);
        link
    }

    /// A "connected" link with no real ports (tests).
    #[cfg(test)]
    pub fn connected_stub() -> Self {
        AbletonLink {
            settings: AbletonSettings { to_live: "to Live".into(), from_live: "from Live".into() },
            out: None,
            shadow: Surface::new(MidiOut::detached()),
            warm: true,
            status: AbletonStatus { configured: true, connected: true, ..Default::default() },
        }
    }

    /// Switches ports: the old watcher stops once its output is dropped.
    pub fn configure(&mut self, settings: AbletonSettings, on_event: impl Fn(PortEvent) + Send + Sync + 'static) {
        if settings == self.settings && (self.out.is_some() || !settings.is_configured()) {
            return;
        }
        self.out = None;
        self.warm = false;
        self.status = AbletonStatus {
            configured: settings.is_configured(),
            to_live: settings.to_live.clone(),
            from_live: settings.from_live.clone(),
            ..Default::default()
        };
        if settings.is_configured() {
            let (to_live, from_live) = (settings.to_live.clone(), settings.from_live.clone());
            let spec = PortSpec {
                label: "ableton".into(),
                input: Box::new(move |name| name == from_live),
                output: Box::new(move |name| name == to_live),
            };
            self.out = Some(device::spawn_watcher(spec, on_event));
        }
        self.settings = settings;
    }

    pub fn settings(&self) -> &AbletonSettings {
        &self.settings
    }

    pub fn status(&self) -> AbletonStatus {
        self.status.clone()
    }

    pub fn on_port_event(&mut self, event: &PortEvent) {
        match event {
            PortEvent::Connected { .. } => {
                self.status.connected = true;
                self.status.error = None;
            }
            PortEvent::Disconnected { reason } => {
                self.status.connected = false;
                self.status.error = Some(reason.clone());
            }
            PortEvent::ConnectFailed { error } => {
                self.status.connected = false;
                self.status.error = Some(error.clone());
            }
            PortEvent::Message(bytes) => {
                self.shadow.apply_host(bytes);
                if matches!(bytes.as_slice(), [0xF0, 0x00, 0x00, 0x66, 0x14, 0x12, ..]) {
                    self.warm = true;
                }
            }
        }
    }

    /// A message from the surface to Live.
    pub fn send(&self, bytes: &[u8]) {
        if let Some(out) = &self.out {
            out.send(bytes.to_vec());
        }
    }

    /// Activating the Ableton profile with no known state: simulate BANK > then
    /// BANK <, which makes Live resend every fader, LED and LCD. (In that order we end
    /// up back on the bank we started from in the common case, the first one.)
    pub fn request_resync(&self) {
        if self.warm || self.out.is_none() {
            return;
        }
        for note in [ids::BANK_RIGHT, ids::BANK_LEFT] {
            self.send(&[0x90, note, 0x7F]);
            self.send(&[0x90, note, 0x00]);
        }
    }

    pub fn flush(&self, timeout: Duration) {
        if let Some(out) = &self.out {
            out.flush(timeout);
        }
    }
}
