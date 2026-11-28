//! Real-time engine: a dedicated thread owns the surface, the integrations
//! (Voicemeeter, OBS, Ableton) and the active profile. It receives the X-Touch's
//! messages (straight from the MIDI callback), those of OBS and Live, and the
//! frontend's commands; it runs at ~100 Hz for polling (Voicemeeter, meters,
//! pending motor moves, UI snapshots).

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use parking_lot::RwLock;
use serde::Deserialize;
use tauri::{AppHandle, Emitter};

use crate::config::{AbletonSettings, AppConfig, ConfigStore, ControlId};
use crate::events::{self, ControlActivity, LogDir, XTouchStatus};
use crate::integrations::ableton::{AbletonLink, AbletonStatus};
use crate::integrations::desktop::Desktop;
use crate::integrations::obs::{Obs, ObsStatus, ObsUpdate};
use crate::integrations::voicemeeter::{VmEvent, VmStatus, Voicemeeter};
use crate::integrations::winaudio::{WinAudio, WinAudioStatus};
use crate::mackie::{self, describe, encode, ids, LcdLine, LedState, MackieEvent, RingMode};
use crate::midi::device::{self, MidiOut, PortEvent};
use crate::profiles::{self, Ctx, MacroQueue, Outcome, ProfileRuntime};
use crate::surface::{Surface, SurfaceSnapshot};

const TICK: Duration = Duration::from_millis(10);
const SNAPSHOT_INTERVAL: Duration = Duration::from_millis(33);
const LOG_FLUSH_INTERVAL: Duration = Duration::from_millis(50);
const STATUS_INTERVAL: Duration = Duration::from_secs(1);
/// A single control never reports its activity more often than this (V-Pots, faders).
const ACTIVITY_THROTTLE: Duration = Duration::from_millis(150);

/// Profile context: borrows the engine's fields one by one, so the runtime stays
/// borrowable alongside them.
macro_rules! ctx {
    ($engine:expr, $now:expr) => {
        Ctx {
            surface: &mut $engine.surface,
            vm: &mut $engine.vm,
            obs: &mut $engine.obs,
            ableton: &mut $engine.ableton,
            win: &mut $engine.win,
            desktop: &mut $engine.desktop,
            macros: &mut $engine.macros,
            protect_critical: $engine.protect_critical,
            now: $now,
        }
    };
}

pub enum EngineMsg {
    XTouch(PortEvent),
    Obs(ObsUpdate),
    Ableton(PortEvent),
    Test(TestCommand),
    ResetSurface,
    /// The configuration changed (an edit, the active profile, settings): reload everything.
    ConfigChanged,
    SetLayer(usize),
    Shutdown(SyncSender<()>),
}

/// Test commands sent from the Diagnostic page.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TestCommand {
    Led { note: u8, state: LedState },
    AllLeds { state: LedState },
    Fader { index: u8, value: u16 },
    Lcd { channel: u8, line: LcdLine, text: String },
    LcdFullLine { line: LcdLine, text: String },
    Meter { channel: u8, level: u8 },
    VPotRing { index: u8, mode: RingMode, position: u8, center: bool },
    LcdColors { colors: Vec<u8> },
    Timecode { text: String },
    Assignment { text: String },
    Raw { bytes: Vec<u8> },
}

/// Last published state, for the frontend's `get_*` commands at startup.
#[derive(Default)]
struct Shared {
    xtouch: XTouchStatus,
    vm: VmStatus,
    obs: ObsStatus,
    ableton: AbletonStatus,
    win: WinAudioStatus,
    surface: SurfaceSnapshot,
}

/// Handle to the engine, shared with the Tauri commands.
#[derive(Clone)]
pub struct EngineHandle {
    tx: Sender<EngineMsg>,
    shared: Arc<RwLock<Shared>>,
    demo_running: Arc<AtomicBool>,
}

impl EngineHandle {
    pub fn send(&self, msg: EngineMsg) -> Result<(), String> {
        self.tx.send(msg).map_err(|_| "the engine has stopped".to_string())
    }

    pub fn xtouch_status(&self) -> XTouchStatus {
        self.shared.read().xtouch.clone()
    }

    pub fn vm_status(&self) -> VmStatus {
        self.shared.read().vm.clone()
    }

    pub fn obs_status(&self) -> ObsStatus {
        self.shared.read().obs.clone()
    }

    pub fn ableton_status(&self) -> AbletonStatus {
        self.shared.read().ableton.clone()
    }

    pub fn win_audio_status(&self) -> WinAudioStatus {
        self.shared.read().win.clone()
    }

    pub fn surface(&self) -> SurfaceSnapshot {
        self.shared.read().surface.clone()
    }

    pub fn run_demo(&self) -> Result<(), String> {
        if !self.shared.read().xtouch.connected {
            return Err("X-Touch not connected".into());
        }
        if self.demo_running.swap(true, Ordering::SeqCst) {
            return Err("a demo is already running".into());
        }
        let tx = self.tx.clone();
        let running = self.demo_running.clone();
        let spawned = thread::Builder::new().name("xtouch-demo".into()).spawn(move || {
            demo(&tx);
            running.store(false, Ordering::SeqCst);
        });
        if let Err(e) = spawned {
            self.demo_running.store(false, Ordering::SeqCst);
            return Err(e.to_string());
        }
        Ok(())
    }

    /// Cleans the surface, releases the integrations and stops the engine. Blocks for
    /// at most `timeout`.
    pub fn shutdown(&self, timeout: Duration) {
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if self.tx.send(EngineMsg::Shutdown(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(timeout);
        }
    }
}

/// Starts the X-Touch MIDI watcher and the engine thread.
pub fn spawn(app: AppHandle, store: Arc<ConfigStore>) -> EngineHandle {
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(RwLock::new(Shared::default()));

    let midi_tx = tx.clone();
    let out = device::spawn_watcher(device::xtouch_spec(), move |event| {
        let _ = midi_tx.send(EngineMsg::XTouch(event));
    });

    let thread_shared = shared.clone();
    let thread_tx = tx.clone();
    thread::Builder::new()
        .name("xtouch-engine".into())
        .spawn(move || Engine::new(app, store, thread_shared, thread_tx, out).run(rx))
        .expect("spawning the engine thread");

    EngineHandle { tx, shared, demo_running: Arc::new(AtomicBool::new(false)) }
}

/// Callback for Live's messages, feeding the engine's channel.
fn ableton_sink(tx: &Sender<EngineMsg>) -> impl Fn(PortEvent) + Send + Sync + 'static {
    let tx = tx.clone();
    move |event| {
        let _ = tx.send(EngineMsg::Ableton(event));
    }
}

struct Engine {
    app: AppHandle,
    store: Arc<ConfigStore>,
    shared: Arc<RwLock<Shared>>,
    tx: Sender<EngineMsg>,
    surface: Surface,
    /// Created on this thread: the Voicemeeter API is only called from here.
    vm: Voicemeeter,
    obs: Obs,
    ableton: AbletonLink,
    /// Created on this thread (COM).
    win: WinAudio,
    /// Created on this thread (COM / WinRT).
    desktop: Desktop,
    macros: MacroQueue,
    protect_critical: bool,
    runtime: Box<dyn ProfileRuntime>,
    last_activity: HashMap<ControlId, Instant>,
    snapshot_dirty: bool,
}

impl Engine {
    fn new(
        app: AppHandle,
        store: Arc<ConfigStore>,
        shared: Arc<RwLock<Shared>>,
        tx: Sender<EngineMsg>,
        out: MidiOut,
    ) -> Self {
        let config = store.get();
        let obs_tx = tx.clone();
        let obs = Obs::spawn(config.obs.clone(), move |update| {
            let _ = obs_tx.send(EngineMsg::Obs(update));
        });
        let ableton = AbletonLink::new(config.ableton.clone(), ableton_sink(&tx));
        let runtime = profiles::runtime_for(config.active().clone(), config.global_bindings.clone(), 0);
        let mut surface = Surface::new(out);
        surface.set_host_mode(runtime.is_relay());
        Engine {
            app,
            store,
            shared,
            tx,
            surface,
            vm: Voicemeeter::new(),
            obs,
            ableton,
            win: WinAudio::new(),
            desktop: Desktop::new(),
            macros: MacroQueue::default(),
            protect_critical: config.ui.protect_critical,
            runtime,
            last_activity: HashMap::new(),
            snapshot_dirty: true,
        }
    }

    fn run(mut self, rx: Receiver<EngineMsg>) {
        self.sync();
        self.publish_statuses();
        let mut next_tick = Instant::now();
        let mut next_snapshot = Instant::now();
        let mut next_log = Instant::now();
        let mut next_status = Instant::now() + STATUS_INTERVAL;

        loop {
            match rx.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
                Ok(EngineMsg::Shutdown(ack)) => {
                    self.shutdown();
                    let _ = ack.send(());
                    return;
                }
                Ok(msg) => self.handle(msg),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }

            let now = Instant::now();
            if now < next_tick {
                continue;
            }
            next_tick = now + TICK;

            let vm_event = self.vm.poll(now);
            if vm_event != VmEvent::None {
                self.sync();
            }
            let win_changed = self.win.poll(now);
            if win_changed || self.desktop.poll(now) {
                self.sync();
            }
            if vm_event != VmEvent::None || win_changed || now >= next_status {
                next_status = now + STATUS_INTERVAL;
                self.publish_statuses();
            }
            let outcome = self.runtime.poll(&mut ctx!(self, now));
            if let Outcome::SwitchProfile(id) = outcome {
                self.switch_profile(&id);
            }
            self.surface.tick();

            if now >= next_snapshot {
                next_snapshot = now + SNAPSHOT_INTERVAL;
                self.publish_snapshot();
            }
            if now >= next_log {
                next_log = now + LOG_FLUSH_INTERVAL;
                let batch = self.surface.log.take();
                if !batch.is_empty() {
                    let _ = self.app.emit(events::MIDI_LOG, batch);
                }
            }
        }
    }

    fn handle(&mut self, msg: EngineMsg) {
        match msg {
            EngineMsg::XTouch(event) => self.on_port_event(event),
            EngineMsg::Obs(update) => {
                if self.obs.apply(update) {
                    self.sync();
                    self.publish_statuses();
                }
            }
            EngineMsg::Ableton(event) => self.on_ableton_event(event),
            EngineMsg::Test(cmd) => self.on_test(cmd),
            EngineMsg::ResetSurface => {
                self.info("Surface reset, then profile resynchronization".into());
                self.surface.reset(true);
                self.sync();
            }
            EngineMsg::ConfigChanged => self.reload(),
            EngineMsg::SetLayer(layer) => {
                if self.runtime.set_layer(layer) {
                    self.snapshot_dirty = true;
                    self.sync();
                }
            }
            EngineMsg::Shutdown(_) => unreachable!("handled in run()"),
        }
    }

    /// Re-syncs the whole surface with the active profile.
    fn sync(&mut self) {
        self.runtime.sync_surface(&mut ctx!(self, Instant::now()));
    }

    /// Configuration changed: active profile, global shortcuts, OBS / Ableton settings.
    fn reload(&mut self) {
        let config = self.store.get();
        self.protect_critical = config.ui.protect_critical;
        self.obs.configure(config.obs.clone());
        self.configure_ableton(config.ableton.clone());

        let profile = config.active().clone();
        if profile.id == self.runtime.profile_id() && profile.app == self.runtime.app() {
            self.runtime.update(profile, config.global_bindings);
        } else {
            // Profile change: new runtime, and the profile's name on the LCDs.
            self.info(format!("Active profile: {}", profile.name));
            self.runtime = profiles::runtime_for(profile, config.global_bindings, 0);
            self.runtime.announce();
            self.surface.set_host_mode(self.runtime.is_relay());
            if self.runtime.is_relay() {
                self.ableton.request_resync();
            }
        }
        self.snapshot_dirty = true;
        self.sync();
        self.publish_statuses();
    }

    fn configure_ableton(&mut self, settings: AbletonSettings) {
        let sink = ableton_sink(&self.tx);
        self.ableton.configure(settings, sink);
    }

    fn switch_profile(&mut self, id: &str) {
        match self.store.update(|c| c.set_active(id)) {
            Ok(config) => {
                self.publish_config(&config);
                self.reload();
            }
            Err(e) => self.info(format!("Cannot switch profile: {e}")),
        }
    }

    // --- X-Touch events -----------------------------------------------------------

    fn on_port_event(&mut self, event: PortEvent) {
        match event {
            PortEvent::Message(bytes) => self.on_midi_in(&bytes),
            PortEvent::Connected { input, output } => {
                self.info(format!("X-Touch connected (input '{input}', output '{output}')"));
                self.set_xtouch_status(XTouchStatus {
                    connected: true,
                    input_port: Some(input),
                    output_port: Some(output),
                    error: None,
                });
                self.surface.set_connected(true);
            }
            PortEvent::Disconnected { reason } => {
                self.info(format!("X-Touch disconnected: {reason}"));
                self.surface.set_connected(false);
                self.set_xtouch_status(XTouchStatus::default());
            }
            PortEvent::ConnectFailed { error } => {
                self.info(format!("Cannot connect: {error}"));
                self.set_xtouch_status(XTouchStatus { error: Some(error), ..Default::default() });
            }
        }
    }

    fn on_midi_in(&mut self, bytes: &[u8]) {
        let Some(event) = mackie::decode(bytes) else {
            return;
        };
        let accepted = self.surface.on_input(&event);
        let mut desc = describe::describe_event(&event);
        if !accepted {
            desc.push_str(" (motor echo ignored)");
        }
        self.surface.log.push(LogDir::In, describe::hex(bytes), desc);
        if !accepted {
            return;
        }
        // The surface's identity replies always go to Live (the relay forwards them
        // anyway while it is active).
        if ids::is_handshake(bytes) && !self.runtime.is_relay() {
            self.ableton.send(bytes);
            return;
        }
        self.signal_activity(&event);

        let outcome = self.runtime.on_control_event(&mut ctx!(self, Instant::now()), &event, bytes);
        if let Outcome::SwitchProfile(id) = outcome {
            self.switch_profile(&id);
        }
    }

    /// A message from Live: always into the shadow mirror, and onto the surface when
    /// the Ableton profile is active.
    fn on_ableton_event(&mut self, event: PortEvent) {
        self.ableton.on_port_event(&event);
        match event {
            PortEvent::Message(bytes) => {
                // Live never reconfigures the surface: going offline, in particular,
                // would stop it from sending anything at all, in every profile.
                if ids::is_surface_config(&bytes) {
                    self.info(format!("Live asked the X-Touch for '{}': ignored", ids::surface_config_name(&bytes)));
                    return;
                }
                if !self.runtime.is_relay() {
                    // Live's handshake is forwarded even outside the Ableton profile,
                    // otherwise Live may consider the surface gone.
                    if ids::is_handshake(&bytes) {
                        self.surface.forward(&bytes);
                    }
                    return;
                }
                // The LEDs of global shortcuts stay owned by the app.
                if let [0x90, note, _] = bytes.as_slice() {
                    if self.runtime.intercepts(ControlId::Button(*note)) {
                        return;
                    }
                }
                self.surface.apply_host(&bytes);
            }
            PortEvent::Connected { .. } => {
                self.info("Ableton: loopMIDI ports opened".into());
                if self.runtime.is_relay() {
                    self.ableton.request_resync();
                    self.sync();
                }
                self.publish_statuses();
            }
            PortEvent::Disconnected { .. } | PortEvent::ConnectFailed { .. } => {
                if self.runtime.is_relay() {
                    self.sync();
                }
                self.publish_statuses();
            }
        }
    }

    /// Tells the frontend a control was touched (Learn mode, highlight).
    fn signal_activity(&mut self, event: &MackieEvent) {
        let relevant = match event {
            MackieEvent::Button { pressed, .. } => *pressed,
            MackieEvent::FaderTouch { touched, .. } => *touched,
            MackieEvent::Fader { .. } | MackieEvent::VPot { .. } | MackieEvent::Jog { .. } => true,
            _ => false,
        };
        let Some(control) = ControlId::from_event(event).filter(|_| relevant) else {
            return;
        };
        let now = Instant::now();
        let throttled = !matches!(event, MackieEvent::Button { .. } | MackieEvent::FaderTouch { .. })
            && self.last_activity.get(&control).is_some_and(|t| now.duration_since(*t) < ACTIVITY_THROTTLE);
        if throttled {
            return;
        }
        self.last_activity.insert(control, now);
        let _ = self.app.emit(events::CONTROL_ACTIVITY, ControlActivity { control: control.to_string() });
    }

    // --- Publishing to the frontend -----------------------------------------------

    fn set_xtouch_status(&mut self, status: XTouchStatus) {
        self.shared.write().xtouch = status.clone();
        let _ = self.app.emit(events::XTOUCH_STATUS, status);
    }

    /// Voicemeeter / OBS / Ableton / Windows audio statuses, only emitted on change.
    fn publish_statuses(&mut self) {
        let vm = self.vm.status();
        let obs = self.obs.status();
        let ableton = self.ableton.status();
        let win = self.win.status();
        let mut shared = self.shared.write();
        if shared.win != win {
            shared.win = win.clone();
            let _ = self.app.emit(events::WIN_AUDIO_STATUS, win);
        }
        if shared.vm != vm {
            shared.vm = vm.clone();
            let _ = self.app.emit(events::VM_STATUS, vm);
        }
        if shared.obs != obs {
            shared.obs = obs.clone();
            let _ = self.app.emit(events::OBS_STATUS, obs);
        }
        if shared.ableton != ableton {
            shared.ableton = ableton.clone();
            let _ = self.app.emit(events::ABLETON_STATUS, ableton);
        }
    }

    fn publish_snapshot(&mut self) {
        let changed = self.surface.take_changed();
        if !changed && !std::mem::take(&mut self.snapshot_dirty) {
            return;
        }
        self.snapshot_dirty = false;
        let snapshot = self.surface.snapshot(self.runtime.profile_id(), self.runtime.layer());
        self.shared.write().surface = snapshot.clone();
        let _ = self.app.emit(events::SURFACE_STATE, snapshot);
    }

    fn publish_config(&self, config: &AppConfig) {
        let _ = self.app.emit(events::CONFIG_CHANGED, config);
    }

    fn info(&mut self, desc: String) {
        log::info!("{desc}");
        self.surface.log.push(LogDir::Info, String::new(), desc);
    }

    // --- Test commands ------------------------------------------------------------

    fn on_test(&mut self, cmd: TestCommand) {
        if !self.surface.is_connected() {
            return;
        }
        if let TestCommand::Raw { bytes } = &cmd {
            // A MIDI message starts with a status byte (bit 7 set).
            if bytes.first().map_or(true, |b| b & 0x80 == 0) {
                self.info("Invalid raw message: it must start with a status byte (0x80 or more)".into());
                return;
            }
        }
        let s = &mut self.surface;
        match cmd {
            TestCommand::Led { note, state } => s.set_led(note, state),
            TestCommand::AllLeds { state } => s.set_all_leds(state),
            TestCommand::Fader { index, value } => s.set_fader(index, value),
            TestCommand::Lcd { channel, line, text } => s.set_lcd(channel, line, &text),
            TestCommand::LcdFullLine { line, text } => s.set_lcd_line(line, &text),
            TestCommand::Meter { channel, level } => s.set_meter(channel, level),
            TestCommand::VPotRing { index, mode, position, center } => s.set_ring(index, mode, position, center),
            TestCommand::LcdColors { colors } => {
                let mut packed = [7u8; 8];
                for (slot, color) in packed.iter_mut().zip(colors) {
                    *slot = color;
                }
                s.set_lcd_colors(packed);
            }
            TestCommand::Timecode { text } => s.set_timecode(&text, true),
            TestCommand::Assignment { text } => s.set_assignment(&text, true),
            TestCommand::Raw { bytes } => s.send_raw(&bytes),
        }
    }

    fn shutdown(&mut self) {
        if self.surface.is_connected() {
            self.surface.reset(false);
            self.surface.flush_output(Duration::from_millis(500));
        }
        self.ableton.flush(Duration::from_millis(100));
        self.vm.logout();
    }
}

/// Hardware demo (~15 s): LCDs, main display, a chase across every LED, a wave on
/// the motors, the rings and the meters. It goes through the engine, so it honors
/// fader touch. The profile takes over again at the end.
fn demo(tx: &Sender<EngineMsg>) {
    let send = |cmd: TestCommand| {
        let _ = tx.send(EngineMsg::Test(cmd));
    };
    let pause = |ms: u64| thread::sleep(Duration::from_millis(ms));
    let led = |note: u8, state: LedState| TestCommand::Led { note, state };

    // LCDs
    for ch in 0..ids::NUM_STRIPS {
        send(TestCommand::Lcd { channel: ch, line: LcdLine::Top, text: "DEMO".into() });
        send(TestCommand::Lcd { channel: ch, line: LcdLine::Bottom, text: format!("Ch {}", ch + 1) });
    }

    // Main display: a scrolling banner, then every digit with its dot
    send(TestCommand::Assignment { text: "XT".into() });
    let banner: Vec<char> = format!("{0:10}X-TOUCH CONTROL CENTER{0:10}", "").chars().collect();
    for window in banner.windows(encode::TIMECODE_DIGITS) {
        send(TestCommand::Timecode { text: window.iter().collect() });
        pause(90);
    }
    send(TestCommand::Timecode { text: "0.1.2.3.4.5.6.7.8.9.".into() });
    pause(700);

    // Chase across every LED
    let notes: Vec<u8> = ids::led_notes().collect();
    for &note in &notes {
        send(led(note, LedState::On));
        pause(14);
    }
    for &note in &notes {
        send(led(note, LedState::Off));
        pause(8);
    }

    // Wave across the 9 motors: the sin(pi*t) envelope starts at 0 and comes back.
    const STEPS: u32 = 90;
    for step in 0..=STEPS {
        let t = step as f32 / STEPS as f32;
        let envelope = (t * PI).sin();
        for f in 0..ids::NUM_FADERS {
            let phase = t * TAU * 1.5 - f as f32 * 0.5;
            let level = (1.0 - phase.cos()) * 0.5 * envelope;
            send(TestCommand::Fader { index: f, value: (level * encode::FADER_MAX as f32) as u16 });
        }
        pause(25);
    }

    // Rings: a sweep, then the 4 modes
    let ring = |index: u8, mode: RingMode, position: u8| TestCommand::VPotRing { index, mode, position, center: false };
    for position in (1..=encode::RING_POSITIONS).chain((0..encode::RING_POSITIONS).rev()) {
        for i in 0..ids::NUM_STRIPS {
            send(ring(i, RingMode::Dot, position));
        }
        pause(35);
    }
    for mode in [RingMode::Dot, RingMode::BoostCut, RingMode::Wrap, RingMode::Spread] {
        for i in 0..ids::NUM_STRIPS {
            send(ring(i, mode, 3 + i));
        }
        pause(400);
    }

    // Meters (at least ~10 Hz to keep them lit)
    for frame in 0..40 {
        for ch in 0..ids::NUM_STRIPS {
            let wave = ((frame as f32 * 0.35 + ch as f32 * 0.7).sin() + 1.0) * 0.5;
            send(TestCommand::Meter { channel: ch, level: (wave * encode::METER_MAX as f32).round() as u8 });
        }
        pause(60);
    }

    // Every LED blinking, then back to the profile
    send(TestCommand::AllLeds { state: LedState::Blink });
    pause(1500);
    let _ = tx.send(EngineMsg::ResetSurface);
}
