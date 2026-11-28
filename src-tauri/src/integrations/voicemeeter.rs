//! Voicemeeter integration through the "Remote" API (`VoicemeeterRemote64.dll`).
//!
//! The DLL is loaded dynamically (libloading), so the app starts even without
//! Voicemeeter installed and connects as soon as it runs. Every function is called
//! from the engine thread only.
//!
//! Lifecycle:
//! 1. the DLL is found (registry, then the default folders) and loaded;
//! 2. `VBVMR_Login` once - it succeeds even while Voicemeeter is closed;
//! 3. `VBVMR_GetVoicemeeterType` every second until Voicemeeter is running, then a
//!    full read of its state;
//! 4. `VBVMR_IsParametersDirty` at ~30 Hz, re-reading whenever something changed
//!    (the mouse inside Voicemeeter, another remote, ...); an error means
//!    Voicemeeter was closed.

use std::collections::HashMap;
use std::ffi::{c_char, CString};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use libloading::Library;
use serde::Serialize;

use crate::config::{VmBus, VmRecorderCommand};
use crate::profiles::scale::{GAIN_MAX, GAIN_MIN};

const DLL_NAME: &str = "VoicemeeterRemote64.dll";
/// Uninstall key created by the VB-Audio installer (the same GUID for every edition).
const UNINSTALL_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\VB:Voicemeeter {17359A74-1236-5467}";
const DEFAULT_DIRS: [&str; 2] = [r"C:\Program Files (x86)\VB\Voicemeeter", r"C:\Program Files\VB\Voicemeeter"];

const DIRTY_INTERVAL: Duration = Duration::from_millis(33);
/// Voicemeeter applies writes with a delay: during this window a re-read that does
/// not reflect them yet must not overwrite the value we just wrote, otherwise
/// faders and LEDs would briefly snap back to the old one.
const WRITE_GUARD: Duration = Duration::from_millis(400);
const PROBE_INTERVAL: Duration = Duration::from_secs(1);
const TYPE_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const DLL_RETRY_INTERVAL: Duration = Duration::from_secs(10);

/// Voicemeeter pan (`Strip[i].Pan_x`).
pub const PAN_MIN: f32 = -0.5;
pub const PAN_MAX: f32 = 0.5;

// `VBVMR_GetLevel` types.
const LEVEL_INPUT_POST_MUTE: i32 = 2;
const LEVEL_OUTPUT: i32 = 3;

// --- Editions ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VmKind {
    Standard,
    Banana,
    Potato,
}

impl VmKind {
    /// `VBVMR_GetVoicemeeterType` values (4-6 are the x64 variants some versions report).
    fn from_api(value: i32) -> Option<Self> {
        match value {
            1 | 4 => Some(VmKind::Standard),
            2 | 5 => Some(VmKind::Banana),
            3 | 6 => Some(VmKind::Potato),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VmKind::Standard => "Voicemeeter",
            VmKind::Banana => "Banana",
            VmKind::Potato => "Potato",
        }
    }

    fn hardware_strips(self) -> usize {
        match self {
            VmKind::Standard => 2,
            VmKind::Banana => 3,
            VmKind::Potato => 5,
        }
    }

    fn virtual_strip_names(self) -> &'static [&'static str] {
        match self {
            VmKind::Standard => &["VAIO"],
            VmKind::Banana => &["VAIO", "AUX"],
            VmKind::Potato => &["VAIO", "AUX", "VAIO3"],
        }
    }

    pub fn strip_count(self) -> usize {
        self.hardware_strips() + self.virtual_strip_names().len()
    }

    /// Buses in `Bus[i]` index order.
    pub fn buses(self) -> &'static [VmBus] {
        use VmBus::*;
        match self {
            VmKind::Standard => &[A1, B1],
            VmKind::Banana => &[A1, A2, A3, B1, B2],
            VmKind::Potato => &[A1, A2, A3, A4, A5, B1, B2, B3],
        }
    }

    pub fn bus_index(self, bus: VmBus) -> Option<usize> {
        self.buses().iter().position(|b| *b == bus)
    }

    pub fn strip_default_name(self, strip: usize) -> String {
        let hw = self.hardware_strips();
        if strip < hw {
            format!("In {}", strip + 1)
        } else {
            self.virtual_strip_names().get(strip - hw).copied().unwrap_or("?").to_string()
        }
    }

    /// Level channels of an input: 2 per hardware strip, 8 per virtual strip, with
    /// every hardware strip first.
    fn strip_level_channels(self, strip: usize) -> Range<usize> {
        let hw = self.hardware_strips();
        if strip < hw {
            strip * 2..strip * 2 + 2
        } else {
            let start = hw * 2 + (strip - hw) * 8;
            start..start + 8
        }
    }
}

// --- State read from Voicemeeter -----------------------------------------------

#[derive(Debug, Clone, Default, PartialEq)]
pub struct StripState {
    pub gain: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    /// Routing to each bus, in [`VmKind::buses`] order.
    pub routes: Vec<bool>,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BusState {
    pub gain: f32,
    pub mute: bool,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VmState {
    pub kind: VmKind,
    pub strips: Vec<StripState>,
    pub buses: Vec<BusState>,
    pub recorder: RecorderState,
}

/// The built-in player / recorder (Banana, Potato).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RecorderState {
    pub playing: bool,
    pub recording: bool,
    pub paused: bool,
}

impl VmState {
    pub fn strip(&self, strip: u8) -> Option<&StripState> {
        self.strips.get(strip as usize)
    }

    pub fn bus(&self, bus: VmBus) -> Option<&BusState> {
        self.kind.bus_index(bus).and_then(|i| self.buses.get(i))
    }

    /// The label set in Voicemeeter, or the default name (`In 1`, `VAIO`, ...).
    pub fn strip_name(&self, strip: u8) -> String {
        match self.strip(strip) {
            Some(s) if !s.label.trim().is_empty() => s.label.trim().to_string(),
            Some(_) => self.kind.strip_default_name(strip as usize),
            None => format!("Strip {}", strip + 1),
        }
    }

    pub fn bus_name(&self, bus: VmBus) -> String {
        match self.bus(bus) {
            Some(b) if !b.label.trim().is_empty() => b.label.trim().to_string(),
            _ => bus.name().to_string(),
        }
    }
}

// --- Status sent to the frontend -----------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VmStatus {
    pub dll_path: Option<String>,
    pub connected: bool,
    pub kind: Option<VmKind>,
    pub version: Option<String>,
    pub error: Option<String>,
    pub strips: Vec<VmStripInfo>,
    pub buses: Vec<VmBusInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VmStripInfo {
    /// Default name (`In 1`, `VAIO`, ...).
    pub name: String,
    /// The label the user set in Voicemeeter (may be empty).
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VmBusInfo {
    pub bus: VmBus,
    pub label: String,
}

// --- FFI -----------------------------------------------------------------------

// Signatures from VoicemeeterRemote.h: `long` is 32-bit on Windows, and `__stdcall`
// maps to "system".
type FnNoArg = unsafe extern "system" fn() -> i32;
type FnOutLong = unsafe extern "system" fn(*mut i32) -> i32;
type FnGetFloat = unsafe extern "system" fn(*const c_char, *mut f32) -> i32;
type FnSetFloat = unsafe extern "system" fn(*const c_char, f32) -> i32;
type FnGetStringW = unsafe extern "system" fn(*const c_char, *mut u16) -> i32;
type FnGetLevel = unsafe extern "system" fn(i32, i32, *mut f32) -> i32;

struct RemoteApi {
    login: FnNoArg,
    logout: FnNoArg,
    get_type: FnOutLong,
    get_version: FnOutLong,
    is_dirty: FnNoArg,
    get_float: FnGetFloat,
    set_float: FnSetFloat,
    get_string_w: FnGetStringW,
    get_level: FnGetLevel,
    // Must stay loaded for as long as the pointers above exist.
    _lib: Library,
}

unsafe fn symbol<T: Copy>(lib: &Library, name: &[u8]) -> Result<T, String> {
    lib.get::<T>(name).map(|s| *s).map_err(|e| {
        let name = String::from_utf8_lossy(name.strip_suffix(b"\0").unwrap_or(name));
        format!("function {name} is missing from the DLL ({e})")
    })
}

impl RemoteApi {
    fn load(path: &Path) -> Result<Self, String> {
        // SAFETY: the official VB-Audio DLL, loaded from its installation folder.
        let lib = unsafe { Library::new(path) }.map_err(|e| format!("cannot load {}: {e}", path.display()))?;
        // SAFETY: the types match the prototypes in VoicemeeterRemote.h.
        unsafe {
            Ok(RemoteApi {
                login: symbol(&lib, b"VBVMR_Login\0")?,
                logout: symbol(&lib, b"VBVMR_Logout\0")?,
                get_type: symbol(&lib, b"VBVMR_GetVoicemeeterType\0")?,
                get_version: symbol(&lib, b"VBVMR_GetVoicemeeterVersion\0")?,
                is_dirty: symbol(&lib, b"VBVMR_IsParametersDirty\0")?,
                get_float: symbol(&lib, b"VBVMR_GetParameterFloat\0")?,
                set_float: symbol(&lib, b"VBVMR_SetParameterFloat\0")?,
                get_string_w: symbol(&lib, b"VBVMR_GetParameterStringW\0")?,
                get_level: symbol(&lib, b"VBVMR_GetLevel\0")?,
                _lib: lib,
            })
        }
    }

    fn get_float(&self, param: &str) -> Option<f32> {
        let name = CString::new(param).ok()?;
        let mut value = 0.0f32;
        // SAFETY: NUL-terminated name, valid output pointer.
        let rc = unsafe { (self.get_float)(name.as_ptr(), &mut value) };
        (rc == 0).then_some(value)
    }

    fn set_float(&self, param: &str, value: f32) -> bool {
        let Ok(name) = CString::new(param) else {
            return false;
        };
        // SAFETY: NUL-terminated name.
        unsafe { (self.set_float)(name.as_ptr(), value) == 0 }
    }

    /// A text parameter in UTF-16 (labels may contain non-ASCII characters).
    fn get_string(&self, param: &str) -> Option<String> {
        let name = CString::new(param).ok()?;
        // The documentation requires a 512-character buffer.
        let mut buffer = [0u16; 512];
        // SAFETY: NUL-terminated name, and the 512-u16 buffer the API requires.
        let rc = unsafe { (self.get_string_w)(name.as_ptr(), buffer.as_mut_ptr()) };
        if rc != 0 {
            return None;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    }

    fn get_level(&self, kind: i32, channel: usize) -> f32 {
        let mut value = 0.0f32;
        // SAFETY: valid output pointer; an out-of-range channel just returns an error.
        let rc = unsafe { (self.get_level)(kind, channel as i32, &mut value) };
        if rc == 0 {
            value
        } else {
            0.0
        }
    }

    fn running_kind(&self) -> Option<VmKind> {
        let mut value = 0;
        // SAFETY: valid output pointer.
        let rc = unsafe { (self.get_type)(&mut value) };
        if rc == 0 {
            VmKind::from_api(value)
        } else {
            None
        }
    }

    /// Version in `3.1.1.4` form (one byte per component).
    fn version(&self) -> Option<String> {
        let mut value = 0;
        // SAFETY: valid output pointer.
        let rc = unsafe { (self.get_version)(&mut value) };
        (rc == 0).then(|| {
            let v = value as u32;
            format!("{}.{}.{}.{}", v >> 24, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF)
        })
    }
}

/// Where the DLL lives: the registry (uninstall key), then the default folders.
pub fn find_dll() -> Option<PathBuf> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    use winreg::RegKey;

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for flags in [KEY_READ | KEY_WOW64_32KEY, KEY_READ | KEY_WOW64_64KEY] {
        let Ok(key) = hklm.open_subkey_with_flags(UNINSTALL_KEY, flags) else {
            continue;
        };
        let Ok(uninstall) = key.get_value::<String, _>("UninstallString") else {
            continue;
        };
        let exe = PathBuf::from(uninstall.trim().trim_matches('"'));
        if let Some(dll) = exe.parent().map(|dir| dir.join(DLL_NAME)).filter(|p| p.exists()) {
            return Some(dll);
        }
    }
    DEFAULT_DIRS.iter().map(|dir| Path::new(dir).join(DLL_NAME)).find(|p| p.exists())
}

// --- Connection ----------------------------------------------------------------

/// Result of a [`Voicemeeter::poll`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmEvent {
    None,
    Connected,
    Changed,
    Disconnected,
}

pub struct Voicemeeter {
    api: Option<RemoteApi>,
    dll_path: Option<PathBuf>,
    logged_in: bool,
    state: Option<VmState>,
    version: Option<String>,
    error: Option<String>,
    next_dll_retry: Instant,
    next_probe: Instant,
    next_dirty: Instant,
    next_type_check: Instant,
    /// Parameter to (value written, when); see [`WRITE_GUARD`].
    recent_writes: HashMap<String, (f32, Instant)>,
    /// Forces a re-read when the guarded writes expire, in case they hid a change
    /// made inside Voicemeeter meanwhile.
    reread_at: Option<Instant>,
}

impl Voicemeeter {
    pub fn new() -> Self {
        let now = Instant::now();
        let mut vm = Voicemeeter {
            api: None,
            dll_path: None,
            logged_in: false,
            state: None,
            version: None,
            error: None,
            next_dll_retry: now + DLL_RETRY_INTERVAL,
            next_probe: now,
            next_dirty: now,
            next_type_check: now,
            recent_writes: HashMap::new(),
            reread_at: None,
        };
        vm.load_dll();
        vm
    }

    /// An instance without the DLL, holding a frozen state (rendering tests).
    #[cfg(test)]
    pub fn offline(state: Option<VmState>) -> Self {
        let now = Instant::now();
        Voicemeeter {
            api: None,
            dll_path: None,
            logged_in: false,
            state,
            version: None,
            error: None,
            next_dll_retry: now + DLL_RETRY_INTERVAL * 1000,
            next_probe: now,
            next_dirty: now,
            next_type_check: now,
            recent_writes: HashMap::new(),
            reread_at: None,
        }
    }

    fn load_dll(&mut self) {
        let Some(path) = find_dll() else {
            self.error = Some(format!("{DLL_NAME} not found. Is Voicemeeter installed?"));
            return;
        };
        match RemoteApi::load(&path) {
            Ok(api) => {
                log::info!("Voicemeeter: DLL loaded from {}", path.display());
                self.api = Some(api);
                self.error = None;
                self.login();
            }
            Err(e) => self.error = Some(e),
        }
        self.dll_path = Some(path);
    }

    fn login(&mut self) {
        let Some(api) = &self.api else {
            return;
        };
        // SAFETY: a call without arguments.
        match unsafe { (api.login)() } {
            // 0 means connected, 1 connected but Voicemeeter is not running.
            0 | 1 => self.logged_in = true,
            rc => self.error = Some(format!("the Voicemeeter API refused the login (code {rc})")),
        }
    }

    pub fn logout(&mut self) {
        if let (Some(api), true) = (&self.api, self.logged_in) {
            // SAFETY: a call without arguments, after a successful login.
            unsafe { (api.logout)() };
            self.logged_in = false;
        }
    }

    pub fn state(&self) -> Option<&VmState> {
        self.state.as_ref()
    }

    /// The DLL is loaded (Voicemeeter is installed), whether it runs or not.
    pub fn available(&self) -> bool {
        self.api.is_some()
    }

    /// Call this often (~100 Hz): it handles connecting, reconnecting and re-reading.
    pub fn poll(&mut self, now: Instant) -> VmEvent {
        if self.api.is_none() {
            if now >= self.next_dll_retry {
                self.next_dll_retry = now + DLL_RETRY_INTERVAL;
                self.load_dll();
            }
            return VmEvent::None;
        }
        if !self.logged_in {
            if now >= self.next_probe {
                self.next_probe = now + PROBE_INTERVAL;
                self.login();
            }
            return VmEvent::None;
        }

        let Some(current_kind) = self.state.as_ref().map(|s| s.kind) else {
            // Not connected yet: is Voicemeeter running?
            if now < self.next_probe {
                return VmEvent::None;
            }
            self.next_probe = now + PROBE_INTERVAL;
            let api = self.api.as_ref().expect("the API is loaded");
            let Some(kind) = api.running_kind() else {
                return VmEvent::None;
            };
            // The first IsParametersDirty syncs the API's cache.
            // SAFETY: a call without arguments.
            unsafe { (api.is_dirty)() };
            self.version = api.version();
            self.recent_writes.clear();
            self.refresh(kind, now);
            self.error = None;
            self.next_type_check = now + TYPE_CHECK_INTERVAL;
            log::info!("Voicemeeter {} connected (v{})", kind.label(), self.version.as_deref().unwrap_or("?"));
            return VmEvent::Connected;
        };

        // The edition changed (Banana to Potato), or Voicemeeter was closed.
        if now >= self.next_type_check {
            self.next_type_check = now + TYPE_CHECK_INTERVAL;
            match self.api.as_ref().and_then(RemoteApi::running_kind) {
                None => return self.disconnect(),
                Some(kind) if kind != current_kind => {
                    self.recent_writes.clear();
                    self.refresh(kind, now);
                    return VmEvent::Changed;
                }
                Some(_) => {}
            }
        }

        if now < self.next_dirty {
            return VmEvent::None;
        }
        self.next_dirty = now + DIRTY_INTERVAL;
        let api = self.api.as_ref().expect("the API is loaded");
        // SAFETY: a call without arguments.
        match unsafe { (api.is_dirty)() } {
            0 if self.reread_at.is_some_and(|t| now >= t) => {
                self.refresh(current_kind, now);
                VmEvent::Changed
            }
            0 => VmEvent::None,
            1 => {
                self.refresh(current_kind, now);
                VmEvent::Changed
            }
            _ => self.disconnect(),
        }
    }

    /// Re-reads the whole state, keeping values written less than [`WRITE_GUARD`] ago.
    fn refresh(&mut self, kind: VmKind, now: Instant) {
        self.recent_writes.retain(|_, (_, at)| now.duration_since(*at) < WRITE_GUARD);
        self.state = Some(self.read_state(kind, now));
        self.reread_at = self.recent_writes.values().map(|(_, at)| *at + WRITE_GUARD).max();
    }

    fn disconnect(&mut self) -> VmEvent {
        log::info!("Voicemeeter closed");
        self.state = None;
        self.version = None;
        VmEvent::Disconnected
    }

    fn read_state(&self, kind: VmKind, now: Instant) -> VmState {
        let api = self.api.as_ref().expect("the API is loaded");
        let float = |param: String| match self.recent_writes.get(&param) {
            Some((value, at)) if now.duration_since(*at) < WRITE_GUARD => *value,
            _ => api.get_float(&param).unwrap_or(0.0),
        };
        let flag = |param: String| float(param) > 0.5;

        let strips = (0..kind.strip_count())
            .map(|i| StripState {
                gain: float(format!("Strip[{i}].Gain")),
                pan: float(format!("Strip[{i}].Pan_x")),
                mute: flag(format!("Strip[{i}].Mute")),
                solo: flag(format!("Strip[{i}].Solo")),
                routes: kind.buses().iter().map(|b| flag(format!("Strip[{i}].{}", b.name()))).collect(),
                label: api.get_string(&format!("Strip[{i}].Label")).unwrap_or_default(),
            })
            .collect();
        let buses = (0..kind.buses().len())
            .map(|i| BusState {
                gain: float(format!("Bus[{i}].Gain")),
                mute: flag(format!("Bus[{i}].Mute")),
                label: api.get_string(&format!("Bus[{i}].Label")).unwrap_or_default(),
            })
            .collect();
        let recorder = RecorderState {
            playing: flag("Recorder.play".into()),
            recording: flag("Recorder.record".into()),
            paused: flag("Recorder.pause".into()),
        };
        VmState { kind, strips, buses, recorder }
    }

    pub fn status(&self) -> VmStatus {
        let (strips, buses) = match &self.state {
            Some(state) => (
                state
                    .strips
                    .iter()
                    .enumerate()
                    .map(|(i, s)| VmStripInfo { name: state.kind.strip_default_name(i), label: s.label.clone() })
                    .collect(),
                state
                    .kind
                    .buses()
                    .iter()
                    .zip(&state.buses)
                    .map(|(bus, b)| VmBusInfo { bus: *bus, label: b.label.clone() })
                    .collect(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        VmStatus {
            dll_path: self.dll_path.as_ref().map(|p| p.display().to_string()),
            connected: self.state.is_some(),
            kind: self.state.as_ref().map(|s| s.kind),
            version: self.version.clone(),
            error: self.error.clone(),
            strips,
            buses,
        }
    }

    // --- Writing (the cache is updated right away, for instant feedback) -----------

    fn set(&mut self, param: &str, value: f32) -> bool {
        let ok = self.state.is_some() && self.api.as_ref().is_some_and(|api| api.set_float(param, value));
        if ok {
            self.recent_writes.insert(param.to_string(), (value, Instant::now()));
        }
        ok
    }

    pub fn set_strip_gain(&mut self, strip: u8, db: f32) {
        let db = db.clamp(GAIN_MIN, GAIN_MAX);
        if self.set(&format!("Strip[{strip}].Gain"), db) {
            if let Some(s) = self.strip_mut(strip) {
                s.gain = db;
            }
        }
    }

    pub fn set_strip_pan(&mut self, strip: u8, pan: f32) {
        let pan = pan.clamp(PAN_MIN, PAN_MAX);
        if self.set(&format!("Strip[{strip}].Pan_x"), pan) {
            if let Some(s) = self.strip_mut(strip) {
                s.pan = pan;
            }
        }
    }

    pub fn set_bus_gain(&mut self, bus: VmBus, db: f32) {
        let db = db.clamp(GAIN_MIN, GAIN_MAX);
        let Some(index) = self.bus_index(bus) else {
            return;
        };
        if self.set(&format!("Bus[{index}].Gain"), db) {
            if let Some(b) = self.bus_mut(index) {
                b.gain = db;
            }
        }
    }

    pub fn toggle_strip_mute(&mut self, strip: u8) {
        let Some(on) = self.state().and_then(|s| s.strip(strip)).map(|s| !s.mute) else {
            return;
        };
        if self.set(&format!("Strip[{strip}].Mute"), f32::from(u8::from(on))) {
            if let Some(s) = self.strip_mut(strip) {
                s.mute = on;
            }
        }
    }

    pub fn toggle_strip_solo(&mut self, strip: u8) {
        let Some(on) = self.state().and_then(|s| s.strip(strip)).map(|s| !s.solo) else {
            return;
        };
        if self.set(&format!("Strip[{strip}].Solo"), f32::from(u8::from(on))) {
            if let Some(s) = self.strip_mut(strip) {
                s.solo = on;
            }
        }
    }

    pub fn toggle_strip_route(&mut self, strip: u8, bus: VmBus) {
        let Some(index) = self.bus_index(bus) else {
            return;
        };
        let Some(on) = self.state().and_then(|s| s.strip(strip)).and_then(|s| s.routes.get(index)).map(|r| !r) else {
            return;
        };
        if self.set(&format!("Strip[{strip}].{}", bus.name()), f32::from(u8::from(on))) {
            if let Some(route) = self.strip_mut(strip).and_then(|s| s.routes.get_mut(index)) {
                *route = on;
            }
        }
    }

    pub fn toggle_bus_mute(&mut self, bus: VmBus) {
        let Some(index) = self.bus_index(bus) else {
            return;
        };
        let Some(on) = self.state.as_ref().and_then(|s| s.buses.get(index)).map(|b| !b.mute) else {
            return;
        };
        if self.set(&format!("Bus[{index}].Mute"), f32::from(u8::from(on))) {
            if let Some(b) = self.bus_mut(index) {
                b.mute = on;
            }
        }
    }

    /// Player / recorder: PLAY starts playback, REC and PAUSE toggle, STOP stops
    /// everything, and REW / FF seek backwards or forwards.
    pub fn recorder(&mut self, command: VmRecorderCommand) {
        let Some(current) = self.state.as_ref().map(|s| s.recorder) else {
            return;
        };
        let (param, next) = match command {
            VmRecorderCommand::Record if current.recording => {
                ("Recorder.stop", RecorderState { recording: false, playing: false, ..current })
            }
            VmRecorderCommand::Record => ("Recorder.record", RecorderState { recording: true, ..current }),
            VmRecorderCommand::Pause => ("Recorder.pause", RecorderState { paused: !current.paused, ..current }),
            VmRecorderCommand::Play => ("Recorder.play", RecorderState { playing: true, paused: false, ..current }),
            VmRecorderCommand::Stop => ("Recorder.stop", RecorderState::default()),
            VmRecorderCommand::Rewind | VmRecorderCommand::FastForward => (command.param(), current),
        };
        let value = if command == VmRecorderCommand::Pause { f32::from(u8::from(next.paused)) } else { 1.0 };
        if self.set(param, value) {
            if let Some(state) = &mut self.state {
                state.recorder = next;
            }
        }
    }

    fn bus_index(&self, bus: VmBus) -> Option<usize> {
        self.state.as_ref().and_then(|s| s.kind.bus_index(bus))
    }

    fn strip_mut(&mut self, strip: u8) -> Option<&mut StripState> {
        self.state.as_mut().and_then(|s| s.strips.get_mut(strip as usize))
    }

    fn bus_mut(&mut self, index: usize) -> Option<&mut BusState> {
        self.state.as_mut().and_then(|s| s.buses.get_mut(index))
    }

    // --- Levels (meters) -----------------------------------------------------------

    /// Linear peak of an input (post-mute), the maximum across its channels.
    pub fn strip_level(&self, strip: u8) -> f32 {
        let (Some(api), Some(state)) = (&self.api, &self.state) else {
            return 0.0;
        };
        if strip as usize >= state.strips.len() {
            return 0.0;
        }
        state
            .kind
            .strip_level_channels(strip as usize)
            .map(|ch| api.get_level(LEVEL_INPUT_POST_MUTE, ch))
            .fold(0.0, f32::max)
    }

    /// Linear peak of a bus (8 channels per bus).
    pub fn bus_level(&self, bus: VmBus) -> f32 {
        let (Some(api), Some(index)) = (&self.api, self.bus_index(bus)) else {
            return 0.0;
        };
        (index * 8..index * 8 + 8).map(|ch| api.get_level(LEVEL_OUTPUT, ch)).fold(0.0, f32::max)
    }
}

impl Default for Voicemeeter {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Voicemeeter {
    fn drop(&mut self) {
        self.logout();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editions_layout() {
        assert_eq!(VmKind::Banana.strip_count(), 5);
        assert_eq!(VmKind::Potato.strip_count(), 8);
        assert_eq!(VmKind::Standard.strip_count(), 3);
        assert_eq!(VmKind::Banana.bus_index(VmBus::B1), Some(3));
        assert_eq!(VmKind::Potato.bus_index(VmBus::B1), Some(5));
        assert_eq!(VmKind::Banana.bus_index(VmBus::A4), None);
        assert_eq!(VmKind::Banana.strip_default_name(2), "In 3");
        assert_eq!(VmKind::Banana.strip_default_name(3), "VAIO");
        assert_eq!(VmKind::Potato.strip_default_name(7), "VAIO3");
    }

    #[test]
    fn level_channels() {
        // Banana: 3 hardware strips of 2 channels, then the virtual ones with 8 each.
        assert_eq!(VmKind::Banana.strip_level_channels(0), 0..2);
        assert_eq!(VmKind::Banana.strip_level_channels(2), 4..6);
        assert_eq!(VmKind::Banana.strip_level_channels(3), 6..14);
        assert_eq!(VmKind::Banana.strip_level_channels(4), 14..22);
        assert_eq!(VmKind::Potato.strip_level_channels(5), 10..18);
    }

    /// Loads the real DLL when Voicemeeter is installed (ignored otherwise): checks
    /// that every symbol exists and that the login works.
    #[test]
    #[ignore = "requires Voicemeeter to be installed"]
    fn loads_installed_dll() {
        let path = find_dll().expect("DLL not found");
        let api = RemoteApi::load(&path).expect("loading the DLL");
        // SAFETY: calls without arguments.
        let rc = unsafe { (api.login)() };
        assert!(rc == 0 || rc == 1, "login = {rc}");
        unsafe { (api.logout)() };
    }
}
