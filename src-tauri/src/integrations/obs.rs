//! OBS integration through the obs-websocket v5 protocol.
//!
//! A deliberately minimal hand-written client (rather than the `obws` crate, which
//! requires OBS 30.2 and the scene / input UUIDs introduced in OBS 30): it only
//! uses requests and events that work **by name**, all available since
//! obs-websocket 5.0.0 - so it works from OBS 28 (websocket 5.0.1) up to current
//! versions.
//!
//! The connection lives in a dedicated thread: it receives the engine's commands
//! over a channel and reports the state and its changes back (active scene, mutes,
//! volumes, stream / recording, levels). On the engine side, [`Obs`] keeps the last
//! known state and applies commands optimistically.
//!
//! The protocol (JSON over WebSocket, with an `op` field): the server sends `Hello`
//! (0), the client answers `Identify` (1, with authentication when asked), the
//! server confirms with `Identified` (2); after that `Request` (6) gets a
//! `RequestResponse` (7), and `Event` (5) messages can arrive at any time.

use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tungstenite::{Message, WebSocket};

use crate::config::{ObsRef, ObsSettings};

/// Delay between two connection attempts.
const RETRY: Duration = Duration::from_secs(3);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// How long we wait for a reply from OBS.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
/// How long we wait for an event between two passes over the engine's commands.
const POLL: Duration = Duration::from_millis(10);
/// As with Voicemeeter: a volume echo older than our last write must not drag the
/// fader back.
const WRITE_GUARD: Duration = Duration::from_millis(400);

const OP_HELLO: u64 = 0;
const OP_IDENTIFY: u64 = 1;
const OP_IDENTIFIED: u64 = 2;
const OP_EVENT: u64 = 5;
const OP_REQUEST: u64 = 6;
const OP_REQUEST_RESPONSE: u64 = 7;
/// Subscriptions: every common event (General through Ui) plus `InputVolumeMeters`,
/// the "high volume" 20 Hz event that feeds the meters.
const EVENT_SUBSCRIPTIONS: u64 = 0x7FF | (1 << 16);

// --- State ---------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObsInput {
    pub name: String,
    pub muted: bool,
    /// Volume as a multiplier (1.0 is 0 dB).
    pub volume: f32,
    /// Recent linear peak (for the meter).
    pub level: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObsState {
    /// Scenes in the order OBS's own UI shows them (top to bottom).
    pub scenes: Vec<String>,
    pub current_scene: String,
    /// Audio sources (inputs that have a volume), in OBS's order.
    pub inputs: Vec<ObsInput>,
    pub streaming: bool,
    pub recording: bool,
}

impl ObsState {
    pub fn scene(&self, scene: &ObsRef) -> Option<&str> {
        match scene {
            ObsRef::Slot(n) => self.scenes.get(usize::from(*n).checked_sub(1)?).map(String::as_str),
            ObsRef::Name(name) => self.scenes.iter().find(|s| *s == name).map(String::as_str),
        }
    }

    pub fn input(&self, source: &ObsRef) -> Option<&ObsInput> {
        match source {
            ObsRef::Slot(n) => self.inputs.get(usize::from(*n).checked_sub(1)?),
            ObsRef::Name(name) => self.inputs.iter().find(|i| i.name == *name),
        }
    }

    fn input_mut(&mut self, name: &str) -> Option<&mut ObsInput> {
        self.inputs.iter_mut().find(|i| i.name == name)
    }
}

/// OBS's fader curve (cubic, as in OBS itself): position (0-1) to multiplier and back.
pub fn fader_to_mul(x: f32) -> f32 {
    x.clamp(0.0, 1.0).powi(3)
}

pub fn mul_to_fader(mul: f32) -> f32 {
    mul.clamp(0.0, 1.0).cbrt()
}

/// A volume as text, within 7 characters (`-12.5dB`, `-inf`).
pub fn format_volume(mul: f32) -> String {
    if mul <= 0.0 {
        return "-inf".into();
    }
    crate::profiles::scale::format_db(20.0 * mul.log10())
}

// --- Messages ------------------------------------------------------------------

/// From the OBS thread to the engine.
#[derive(Debug, Clone)]
pub enum ObsUpdate {
    Connected { state: ObsState, version: String },
    /// The lists changed (scenes, inputs): the whole state was re-read.
    Snapshot(ObsState),
    Scene(String),
    Mute { input: String, muted: bool },
    Volume { input: String, mul: f32 },
    Stream(bool),
    Record(bool),
    Levels(Vec<(String, f32)>),
    Disconnected,
    Failed(String),
}

/// From the engine to the OBS thread.
#[derive(Debug, Clone)]
enum ObsCommand {
    SetScene(String),
    ToggleMute(String),
    SetVolume(String, f32),
    ToggleStream,
    ToggleRecord,
    Configure(ObsSettings),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsStatus {
    pub enabled: bool,
    pub connected: bool,
    pub version: Option<String>,
    pub error: Option<String>,
    pub scenes: Vec<String>,
    pub inputs: Vec<String>,
    pub current_scene: Option<String>,
}

// --- Engine side ---------------------------------------------------------------

pub struct Obs {
    tx: Option<Sender<ObsCommand>>,
    settings: ObsSettings,
    state: Option<ObsState>,
    version: Option<String>,
    error: Option<String>,
    recent_volume: HashMap<String, (f32, Instant)>,
}

impl Obs {
    /// Starts the connection thread. `on_update` is called from that thread.
    pub fn spawn(settings: ObsSettings, on_update: impl Fn(ObsUpdate) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let thread_settings = settings.clone();
        thread::Builder::new()
            .name("obs-websocket".into())
            .spawn(move || run(thread_settings, rx, on_update))
            .expect("spawning the OBS thread");
        Obs { tx: Some(tx), settings, state: None, version: None, error: None, recent_volume: HashMap::new() }
    }

    /// An instance without a connection, holding a frozen state (rendering tests).
    #[cfg(test)]
    pub fn offline(state: Option<ObsState>) -> Self {
        Obs {
            tx: None,
            settings: ObsSettings::default(),
            state,
            version: None,
            error: None,
            recent_volume: HashMap::new(),
        }
    }

    pub fn state(&self) -> Option<&ObsState> {
        self.state.as_ref()
    }

    /// New settings: the thread reconnects when needed.
    pub fn configure(&mut self, settings: ObsSettings) {
        if settings == self.settings {
            return;
        }
        self.settings = settings.clone();
        if !settings.enabled {
            self.state = None;
            self.error = None;
        }
        self.command(ObsCommand::Configure(settings));
    }

    fn command(&self, cmd: ObsCommand) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    /// Applies a message from the thread. `true` when the surface must be redrawn.
    pub fn apply(&mut self, update: ObsUpdate) -> bool {
        match update {
            ObsUpdate::Connected { state, version } => {
                log::info!("OBS {version} connected");
                self.state = Some(state);
                self.version = Some(version);
                self.error = None;
                self.recent_volume.clear();
                true
            }
            ObsUpdate::Snapshot(state) => {
                self.state = Some(state);
                true
            }
            ObsUpdate::Disconnected => {
                self.state = None;
                self.version = None;
                true
            }
            ObsUpdate::Failed(error) => {
                self.state = None;
                self.error = Some(error);
                true
            }
            ObsUpdate::Levels(levels) => {
                if let Some(state) = &mut self.state {
                    for input in &mut state.inputs {
                        input.level = 0.0;
                    }
                    for (name, level) in levels {
                        if let Some(input) = state.input_mut(&name) {
                            input.level = level;
                        }
                    }
                }
                false
            }
            update => {
                let Some(state) = &mut self.state else {
                    return false;
                };
                match update {
                    ObsUpdate::Scene(name) => state.current_scene = name,
                    ObsUpdate::Mute { input, muted } => {
                        if let Some(i) = state.input_mut(&input) {
                            i.muted = muted;
                        }
                    }
                    ObsUpdate::Volume { input, mul } => {
                        let guarded = self
                            .recent_volume
                            .get(&input)
                            .is_some_and(|(_, at)| at.elapsed() < WRITE_GUARD);
                        if guarded {
                            return false;
                        }
                        if let Some(i) = state.input_mut(&input) {
                            i.volume = mul;
                        }
                    }
                    ObsUpdate::Stream(on) => state.streaming = on,
                    ObsUpdate::Record(on) => state.recording = on,
                    _ => {}
                }
                true
            }
        }
    }

    pub fn status(&self) -> ObsStatus {
        ObsStatus {
            enabled: self.settings.enabled,
            connected: self.state.is_some(),
            version: self.version.clone(),
            error: self.error.clone(),
            scenes: self.state.as_ref().map(|s| s.scenes.clone()).unwrap_or_default(),
            inputs: self.state.as_ref().map(|s| s.inputs.iter().map(|i| i.name.clone()).collect()).unwrap_or_default(),
            current_scene: self.state.as_ref().map(|s| s.current_scene.clone()),
        }
    }

    // --- Commands (the state is updated optimistically) ----------------------------

    pub fn set_scene(&mut self, scene: &ObsRef) {
        let Some(state) = &mut self.state else {
            return;
        };
        let Some(name) = state.scene(scene).map(str::to_string) else {
            return;
        };
        state.current_scene = name.clone();
        self.command(ObsCommand::SetScene(name));
    }

    pub fn toggle_mute(&mut self, source: &ObsRef) {
        let Some(name) = self.input_name(source) else {
            return;
        };
        if let Some(input) = self.state.as_mut().and_then(|s| s.input_mut(&name)) {
            input.muted = !input.muted;
        }
        self.command(ObsCommand::ToggleMute(name));
    }

    pub fn set_volume(&mut self, source: &ObsRef, mul: f32) {
        let Some(name) = self.input_name(source) else {
            return;
        };
        let mul = mul.clamp(0.0, 1.0);
        if let Some(input) = self.state.as_mut().and_then(|s| s.input_mut(&name)) {
            input.volume = mul;
        }
        self.recent_volume.insert(name.clone(), (mul, Instant::now()));
        self.command(ObsCommand::SetVolume(name, mul));
    }

    pub fn toggle_stream(&mut self) {
        if self.state.is_some() {
            self.command(ObsCommand::ToggleStream);
        }
    }

    pub fn toggle_record(&mut self) {
        if self.state.is_some() {
            self.command(ObsCommand::ToggleRecord);
        }
    }

    fn input_name(&self, source: &ObsRef) -> Option<String> {
        self.state.as_ref()?.input(source).map(|i| i.name.clone())
    }
}

// --- Connection thread ---------------------------------------------------------

enum SessionEnd {
    /// The connection was lost; we will retry.
    Lost,
    Reconfigure(ObsSettings),
    /// The engine has stopped.
    Closed,
}

fn run(mut settings: ObsSettings, rx: Receiver<ObsCommand>, emit: impl Fn(ObsUpdate)) {
    loop {
        if settings.enabled {
            match Session::connect(&settings) {
                Ok((mut session, version)) => {
                    let end = match session.fetch_state() {
                        Ok(state) => {
                            emit(ObsUpdate::Connected { state, version });
                            session.run(&rx, &emit)
                        }
                        Err(e) => {
                            emit(ObsUpdate::Failed(format!("cannot read OBS's state: {}", e.message())));
                            SessionEnd::Lost
                        }
                    };
                    session.close();
                    emit(ObsUpdate::Disconnected);
                    match end {
                        SessionEnd::Closed => return,
                        SessionEnd::Reconfigure(next) => {
                            settings = next;
                            continue;
                        }
                        SessionEnd::Lost => log::info!("OBS disconnected"),
                    }
                }
                Err(error) => emit(ObsUpdate::Failed(error)),
            }
        }

        // Wait before retrying (or until new settings arrive). Without OBS, commands
        // are ignored.
        let retry_at = Instant::now() + RETRY;
        loop {
            let received = if settings.enabled {
                rx.recv_timeout(retry_at.saturating_duration_since(Instant::now()))
            } else {
                rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match received {
                Ok(ObsCommand::Configure(next)) => {
                    settings = next;
                    break;
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// A failed request: refused by OBS (the volume of a video source, for instance),
/// or a lost connection.
#[derive(Debug)]
enum RequestError {
    Refused(String),
    Connection(String),
}

impl RequestError {
    fn message(&self) -> &str {
        match self {
            RequestError::Refused(m) | RequestError::Connection(m) => m,
        }
    }
}

/// A request OBS refuses becomes `fallback`; a dropped connection stays an error.
fn or_default<T>(result: Result<T, RequestError>, fallback: T) -> Result<T, RequestError> {
    match result {
        Err(RequestError::Refused(_)) => Ok(fallback),
        other => other,
    }
}

/// The obs-websocket authentication response:
/// `base64(sha256(base64(sha256(password + salt)) + challenge))`.
fn auth_response(password: &str, salt: &str, challenge: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD;
    let secret = b64.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    b64.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}

struct Session {
    ws: WebSocket<TcpStream>,
    next_id: u64,
    /// Events received while waiting for a reply, handled afterwards.
    events: VecDeque<Value>,
}

impl Session {
    /// Connects and identifies. Also returns OBS's version.
    fn connect(settings: &ObsSettings) -> Result<(Session, String), String> {
        let unreachable = || {
            format!(
                "cannot reach OBS at {}:{}. Is OBS running with its WebSocket server enabled?",
                settings.host, settings.port
            )
        };
        let addr = (settings.host.as_str(), settings.port)
            .to_socket_addrs()
            .map_err(|e| format!("invalid host '{}': {e}", settings.host))?
            .next()
            .ok_or_else(unreachable)?;
        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|_| unreachable())?;
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(REQUEST_TIMEOUT)).map_err(|e| e.to_string())?;

        let url = format!("ws://{}:{}", settings.host, settings.port);
        let (ws, _) = tungstenite::client::client(url.as_str(), stream)
            .map_err(|e| format!("the server at {}:{} is not obs-websocket ({e})", settings.host, settings.port))?;
        let mut session = Session { ws, next_id: 0, events: VecDeque::new() };

        let hello = session.wait_for(OP_HELLO)?;
        let websocket_version = hello["obsWebSocketVersion"].as_str().unwrap_or("?").to_string();
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": EVENT_SUBSCRIPTIONS });
        if let Some(auth) = hello.get("authentication") {
            if settings.password.is_empty() {
                return Err("OBS requires a password: set it in the app's OBS settings".into());
            }
            let salt = auth["salt"].as_str().unwrap_or_default();
            let challenge = auth["challenge"].as_str().unwrap_or_default();
            identify["authentication"] = json!(auth_response(&settings.password, salt, challenge));
        }
        session.send(OP_IDENTIFY, identify)?;
        session.wait_for(OP_IDENTIFIED)?;

        // From now on reads are short (POLL at most), so commands get served too.
        session.ws.get_mut().set_read_timeout(Some(POLL)).map_err(|e| e.to_string())?;
        let obs_version = session
            .request("GetVersion", Value::Null)
            .ok()
            .and_then(|v| v["obsVersion"].as_str().map(str::to_string))
            .unwrap_or_else(|| "?".into());
        Ok((session, format!("{obs_version} (websocket {websocket_version})")))
    }

    fn close(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }

    fn send(&mut self, op: u64, data: Value) -> Result<(), String> {
        let message = json!({ "op": op, "d": data }).to_string();
        self.ws.send(Message::text(message)).map_err(|e| format!("lost the connection to OBS ({e})"))
    }

    /// The next JSON message, or `None` when nothing arrived within the read timeout.
    fn read(&mut self) -> Result<Option<Value>, String> {
        match self.ws.read() {
            Ok(Message::Text(text)) => {
                serde_json::from_str(text.as_str()).map(Some).map_err(|e| format!("unreadable message from OBS ({e})"))
            }
            Ok(Message::Close(frame)) => Err(match frame.map(|f| u16::from(f.code)) {
                Some(4009) => "OBS refused the password".to_string(),
                Some(4010) => "unsupported obs-websocket protocol version".to_string(),
                Some(code) => format!("OBS closed the connection (code {code})"),
                None => "OBS closed the connection".to_string(),
            }),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(None),
            Err(e) => Err(format!("lost the connection to OBS ({e})")),
        }
    }

    /// Waits for a message with the given `op` (the handshake).
    fn wait_for(&mut self, op: u64) -> Result<Value, String> {
        let deadline = Instant::now() + REQUEST_TIMEOUT;
        loop {
            if let Some(msg) = self.read()? {
                if msg["op"].as_u64() == Some(op) {
                    return Ok(msg["d"].clone());
                }
            }
            if Instant::now() >= deadline {
                return Err("OBS is not answering the identification".into());
            }
        }
    }

    /// A synchronous request: events that arrive meanwhile are set aside.
    fn request(&mut self, kind: &str, data: Value) -> Result<Value, RequestError> {
        self.next_id += 1;
        let id = self.next_id.to_string();
        let mut payload = json!({ "requestType": kind, "requestId": id });
        if !data.is_null() {
            payload["requestData"] = data;
        }
        self.send(OP_REQUEST, payload).map_err(RequestError::Connection)?;

        let deadline = Instant::now() + REQUEST_TIMEOUT;
        loop {
            match self.read().map_err(RequestError::Connection)? {
                Some(msg) if msg["op"].as_u64() == Some(OP_REQUEST_RESPONSE) && msg["d"]["requestId"] == id.as_str() => {
                    let d = &msg["d"];
                    if d["requestStatus"]["result"].as_bool() == Some(true) {
                        return Ok(d["responseData"].clone());
                    }
                    let comment = d["requestStatus"]["comment"].as_str().unwrap_or("refused");
                    return Err(RequestError::Refused(format!("{kind}: {comment}")));
                }
                Some(msg) if msg["op"].as_u64() == Some(OP_EVENT) => self.events.push_back(msg["d"].clone()),
                _ => {}
            }
            if Instant::now() >= deadline {
                return Err(RequestError::Connection(format!("OBS is not answering {kind}")));
            }
        }
    }

    /// Reads every piece of OBS state we need.
    fn fetch_state(&mut self) -> Result<ObsState, RequestError> {
        let scenes = self.request("GetSceneList", Value::Null)?;
        let mut list: Vec<(i64, String)> = scenes["scenes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| Some((s["sceneIndex"].as_i64()?, s["sceneName"].as_str()?.to_string())))
            .collect();
        // obs-websocket numbers scenes from the bottom of the list, so a descending
        // index gives the order shown in the UI.
        list.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
        let current_scene = scenes["currentProgramSceneName"].as_str().unwrap_or_default().to_string();

        let names: Vec<String> = self.request("GetInputList", Value::Null)?["inputs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i["inputName"].as_str().map(str::to_string))
            .collect();
        let mut inputs = Vec::new();
        for name in names {
            // Only audio sources have a volume (OBS refuses the request for the others).
            let volume = match self.request("GetInputVolume", json!({ "inputName": name })) {
                Ok(v) => v["inputVolumeMul"].as_f64().unwrap_or(0.0) as f32,
                Err(RequestError::Refused(_)) => continue,
                Err(e) => return Err(e),
            };
            let muted = or_default(
                self.request("GetInputMute", json!({ "inputName": name }))
                    .map(|v| v["inputMuted"].as_bool().unwrap_or(false)),
                false,
            )?;
            inputs.push(ObsInput { name, muted, volume, level: 0.0 });
        }

        let active = |v: Value| v["outputActive"].as_bool().unwrap_or(false);
        let streaming = or_default(self.request("GetStreamStatus", Value::Null).map(active), false)?;
        let recording = or_default(self.request("GetRecordStatus", Value::Null).map(active), false)?;

        Ok(ObsState { scenes: list.into_iter().map(|(_, name)| name).collect(), current_scene, inputs, streaming, recording })
    }

    /// The connection's loop: the engine's commands, and OBS's events.
    fn run(&mut self, rx: &Receiver<ObsCommand>, emit: &impl Fn(ObsUpdate)) -> SessionEnd {
        loop {
            // Moving a fader sends dozens of volumes: only the last one is kept.
            let mut batch = Vec::new();
            loop {
                match rx.try_recv() {
                    Ok(cmd) => batch.push(cmd),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return SessionEnd::Closed,
                }
            }
            for cmd in coalesce_volumes(batch) {
                let (kind, data) = match cmd {
                    ObsCommand::Configure(settings) => return SessionEnd::Reconfigure(settings),
                    ObsCommand::SetScene(name) => ("SetCurrentProgramScene", json!({ "sceneName": name })),
                    ObsCommand::ToggleMute(name) => ("ToggleInputMute", json!({ "inputName": name })),
                    ObsCommand::SetVolume(name, mul) => {
                        ("SetInputVolume", json!({ "inputName": name, "inputVolumeMul": mul }))
                    }
                    ObsCommand::ToggleStream => ("ToggleStream", Value::Null),
                    ObsCommand::ToggleRecord => ("ToggleRecord", Value::Null),
                };
                match self.request(kind, data) {
                    Ok(_) => {}
                    Err(RequestError::Refused(e)) => log::warn!("OBS: {e}"),
                    Err(RequestError::Connection(_)) => return SessionEnd::Lost,
                }
            }

            // Events received during the requests, then a short wait for the next one.
            while let Some(event) = self.events.pop_front() {
                if self.handle_event(&event, emit).is_err() {
                    return SessionEnd::Lost;
                }
            }
            match self.read() {
                Ok(Some(msg)) if msg["op"].as_u64() == Some(OP_EVENT) => {
                    if self.handle_event(&msg["d"], emit).is_err() {
                        return SessionEnd::Lost;
                    }
                }
                Ok(_) => {}
                Err(_) => return SessionEnd::Lost,
            }
        }
    }

    fn handle_event(&mut self, event: &Value, emit: &impl Fn(ObsUpdate)) -> Result<(), RequestError> {
        let data = &event["eventData"];
        let text = |key: &str| data[key].as_str().unwrap_or_default().to_string();
        let flag = |key: &str| data[key].as_bool().unwrap_or(false);
        match event["eventType"].as_str().unwrap_or_default() {
            "CurrentProgramSceneChanged" => emit(ObsUpdate::Scene(text("sceneName"))),
            "InputMuteStateChanged" => emit(ObsUpdate::Mute { input: text("inputName"), muted: flag("inputMuted") }),
            "InputVolumeChanged" => emit(ObsUpdate::Volume {
                input: text("inputName"),
                mul: data["inputVolumeMul"].as_f64().unwrap_or(0.0) as f32,
            }),
            "StreamStateChanged" => emit(ObsUpdate::Stream(flag("outputActive"))),
            "RecordStateChanged" => emit(ObsUpdate::Record(flag("outputActive"))),
            "InputVolumeMeters" => emit(ObsUpdate::Levels(
                data["inputs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|input| {
                        // inputLevelsMul: one [magnitude, peak, input peak] per channel.
                        let peak = input["inputLevelsMul"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|channel| channel[1].as_f64())
                            .fold(0.0, f64::max);
                        (input["inputName"].as_str().unwrap_or_default().to_string(), peak as f32)
                    })
                    .collect(),
            )),
            "SceneListChanged" | "SceneCreated" | "SceneRemoved" | "SceneNameChanged" | "InputCreated"
            | "InputRemoved" | "InputNameChanged" | "CurrentSceneCollectionChanged" => {
                let state = self.fetch_state()?;
                emit(ObsUpdate::Snapshot(state));
            }
            "ExitStarted" => return Err(RequestError::Connection("OBS is shutting down".into())),
            _ => {}
        }
        Ok(())
    }
}

fn coalesce_volumes(batch: Vec<ObsCommand>) -> Vec<ObsCommand> {
    let mut out: Vec<ObsCommand> = Vec::with_capacity(batch.len());
    for cmd in batch {
        if let ObsCommand::SetVolume(name, _) = &cmd {
            out.retain(|c| !matches!(c, ObsCommand::SetVolume(n, _) if n == name));
        }
        out.push(cmd);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn state() -> ObsState {
        ObsState {
            scenes: vec!["Game".into(), "Break".into()],
            current_scene: "Game".into(),
            inputs: vec![
                ObsInput { name: "Mic".into(), volume: 1.0, ..Default::default() },
                ObsInput { name: "Desktop".into(), volume: 0.125, ..Default::default() },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn refs_resolve_by_slot_and_name() {
        let s = state();
        assert_eq!(s.scene(&ObsRef::Slot(2)), Some("Break"));
        assert_eq!(s.scene(&ObsRef::Slot(0)), None);
        assert_eq!(s.scene(&ObsRef::Slot(3)), None);
        assert_eq!(s.scene(&ObsRef::Name("Game".into())), Some("Game"));
        assert_eq!(s.input(&ObsRef::Slot(2)).map(|i| i.name.as_str()), Some("Desktop"));
        assert!(s.input(&ObsRef::Name("Unknown".into())).is_none());
    }

    #[test]
    fn volume_curve_and_text() {
        assert_eq!(fader_to_mul(1.0), 1.0);
        assert_eq!(fader_to_mul(0.5), 0.125);
        assert!((mul_to_fader(0.125) - 0.5).abs() < 1e-6);
        assert_eq!(format_volume(1.0), "0.0dB");
        assert_eq!(format_volume(0.0), "-inf");
        assert_eq!(format_volume(0.5), "-6.0dB");
    }

    #[test]
    fn optimistic_commands_and_echo_guard() {
        let mut obs = Obs::offline(Some(state()));
        obs.set_scene(&ObsRef::Slot(2));
        assert_eq!(obs.state().unwrap().current_scene, "Break");
        obs.toggle_mute(&ObsRef::Name("Mic".into()));
        assert!(obs.state().unwrap().inputs[0].muted);

        obs.set_volume(&ObsRef::Slot(1), 0.5);
        // An echo carrying an older value right afterwards is ignored.
        assert!(!obs.apply(ObsUpdate::Volume { input: "Mic".into(), mul: 0.3 }));
        assert_eq!(obs.state().unwrap().inputs[0].volume, 0.5);
        // Another source is not guarded.
        assert!(obs.apply(ObsUpdate::Volume { input: "Desktop".into(), mul: 0.9 }));
        assert_eq!(obs.state().unwrap().inputs[1].volume, 0.9);
    }

    #[test]
    fn volume_bursts_keep_only_last_value_per_source() {
        let batch = vec![
            ObsCommand::SetVolume("Mic".into(), 0.1),
            ObsCommand::ToggleStream,
            ObsCommand::SetVolume("Mic".into(), 0.2),
            ObsCommand::SetVolume("Desktop".into(), 0.5),
        ];
        let out = coalesce_volumes(batch);
        assert_eq!(out.len(), 3);
        assert!(matches!(&out[1], ObsCommand::SetVolume(n, v) if n == "Mic" && *v == 0.2));
    }

    /// The official example from the obs-websocket documentation.
    #[test]
    fn authentication_matches_protocol_example() {
        assert_eq!(
            auth_response(
                "supersecretpassword",
                "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
                "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="
            ),
            "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
        );
    }

    /// A fake OBS 28.0.3 server (obs-websocket 5.0.1: replies without UUIDs), with a password.
    #[test]
    fn talks_to_obs_28_websocket_5_0() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let send = |ws: &mut WebSocket<TcpStream>, v: Value| ws.send(Message::text(v.to_string())).unwrap();
            let salt = "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=";
            let challenge = "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=";
            send(
                &mut ws,
                json!({ "op": 0, "d": { "obsWebSocketVersion": "5.0.1", "rpcVersion": 1,
                    "authentication": { "challenge": challenge, "salt": salt } } }),
            );
            let mut requests = Vec::new();
            loop {
                let msg = match ws.read() {
                    Ok(Message::Text(t)) => serde_json::from_str::<Value>(t.as_str()).unwrap(),
                    Ok(_) => continue,
                    Err(_) => break,
                };
                let d = &msg["d"];
                if msg["op"] == 1 {
                    assert_eq!(d["authentication"], "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
                    send(&mut ws, json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } }));
                    continue;
                }
                let kind = d["requestType"].as_str().unwrap().to_string();
                let name = d["requestData"]["inputName"].as_str().unwrap_or_default();
                let (ok, data) = match kind.as_str() {
                    "GetVersion" => (true, json!({ "obsVersion": "28.0.3", "obsWebSocketVersion": "5.0.1" })),
                    "GetSceneList" => (
                        true,
                        json!({ "currentProgramSceneName": "Game", "currentPreviewSceneName": null,
                            "scenes": [ { "sceneIndex": 0, "sceneName": "Break" }, { "sceneIndex": 1, "sceneName": "Game" } ] }),
                    ),
                    "GetInputList" => (
                        true,
                        json!({ "inputs": [
                            { "inputName": "Mic", "inputKind": "wasapi_input_capture", "unversionedInputKind": "wasapi_input_capture" },
                            { "inputName": "Webcam", "inputKind": "dshow_input", "unversionedInputKind": "dshow_input" },
                            { "inputName": "Desktop", "inputKind": "wasapi_output_capture", "unversionedInputKind": "wasapi_output_capture" } ] }),
                    ),
                    "GetInputVolume" if name == "Webcam" => (false, Value::Null),
                    "GetInputVolume" => (true, json!({ "inputVolumeMul": if name == "Mic" { 1.0 } else { 0.5 }, "inputVolumeDb": 0.0 })),
                    "GetInputMute" => (true, json!({ "inputMuted": name == "Desktop" })),
                    "GetStreamStatus" => {
                        // An event slipped in before the reply: it has to be kept.
                        send(&mut ws, json!({ "op": 5, "d": { "eventType": "CurrentProgramSceneChanged",
                            "eventIntent": 4, "eventData": { "sceneName": "Break" } } }));
                        (true, json!({ "outputActive": false }))
                    }
                    "GetRecordStatus" => (true, json!({ "outputActive": true })),
                    _ => (true, Value::Null),
                };
                requests.push(kind.clone());
                let status = if ok {
                    json!({ "result": true, "code": 100 })
                } else {
                    json!({ "result": false, "code": 604, "comment": "not an audio source" })
                };
                send(
                    &mut ws,
                    json!({ "op": 7, "d": { "requestType": kind, "requestId": d["requestId"],
                        "requestStatus": status, "responseData": data } }),
                );
            }
            requests
        });

        let settings = ObsSettings { enabled: true, host: "127.0.0.1".into(), port, password: "supersecretpassword".into() };
        let (mut session, version) = Session::connect(&settings).unwrap();
        assert_eq!(version, "28.0.3 (websocket 5.0.1)");

        let state = session.fetch_state().unwrap();
        assert_eq!(state.scenes, ["Game", "Break"], "the order OBS's UI shows");
        assert_eq!(state.current_scene, "Game");
        let names: Vec<&str> = state.inputs.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Mic", "Desktop"], "the webcam has no volume");
        assert_eq!(state.inputs[1].volume, 0.5);
        assert!(state.inputs[1].muted);
        assert!(state.recording && !state.streaming);
        assert_eq!(session.events.len(), 1, "an event received during a request is set aside");

        session.request("SetInputVolume", json!({ "inputName": "Mic", "inputVolumeMul": 0.3 })).unwrap();
        session.close();
        drop(session);
        let requests = server.join().unwrap();
        assert_eq!(requests.first().map(String::as_str), Some("GetVersion"));
        assert_eq!(requests.last().map(String::as_str), Some("SetInputVolume"));
    }

    #[test]
    fn missing_password_is_explained() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let hello = json!({ "op": 0, "d": { "obsWebSocketVersion": "5.0.1", "rpcVersion": 1,
                "authentication": { "challenge": "c", "salt": "s" } } });
            ws.send(Message::text(hello.to_string())).unwrap();
            let _ = ws.read();
        });
        let settings = ObsSettings { enabled: true, host: "127.0.0.1".into(), port, password: String::new() };
        let error = Session::connect(&settings).err().unwrap();
        assert!(error.contains("password"), "{error}");
    }
}
