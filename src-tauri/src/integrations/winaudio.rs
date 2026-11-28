//! Volume of Windows applications (the volume mixer) and of the default output,
//! through the Core Audio APIs (COM).
//!
//! The audio sessions of every active output are grouped per application (by
//! executable name: `discord`, `spotify`, `chrome`, ...), so setting "Discord" sets
//! all of its sessions. Everything is called from the engine thread, which is
//! initialized as multithreaded COM.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// How often sessions and volumes are re-read (apps started or closed, the Windows mixer).
const SCAN_INTERVAL: Duration = Duration::from_millis(500);
/// A re-read right after the app wrote a value must not undo it.
const WRITE_GUARD: Duration = Duration::from_millis(400);
/// Key of the default output in `recent_writes`.
const MASTER: &str = "@master";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WinApp {
    /// Lowercased executable name without `.exe` (`system` means system sounds).
    pub id: String,
    /// Display name (`Discord`, `System sounds`).
    pub name: String,
    /// Mixer volume (0-1, like the Windows slider).
    pub volume: f32,
    pub muted: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WinAudioState {
    pub master_volume: f32,
    pub master_muted: bool,
    pub apps: Vec<WinApp>,
}

impl WinAudioState {
    pub fn app(&self, id: &str) -> Option<&WinApp> {
        self.apps.iter().find(|a| a.id == id)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct WinAudioStatus {
    pub available: bool,
    pub error: Option<String>,
    /// Applications that currently have an audio session.
    pub apps: Vec<WinAppInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WinAppInfo {
    pub id: String,
    pub name: String,
}

struct Session {
    app: String,
    volume: ISimpleAudioVolume,
    meter: Option<IAudioMeterInformation>,
}

struct Master {
    volume: IAudioEndpointVolume,
    meter: IAudioMeterInformation,
}

pub struct WinAudio {
    enumerator: Option<IMMDeviceEnumerator>,
    sessions: Vec<Session>,
    master: Option<Master>,
    state: WinAudioState,
    error: Option<String>,
    next_scan: Instant,
    recent_writes: HashMap<String, Instant>,
}

impl WinAudio {
    /// Must be created on the thread that will use it (it initializes COM there).
    pub fn new() -> Self {
        // SAFETY: initializes COM for the current thread; a failure (already
        // initialized another way) does not necessarily stop the rest.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // SAFETY: creates the standard audio device enumerator.
        let enumerator = unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) };
        let mut audio = WinAudio {
            error: enumerator.as_ref().err().map(|e| format!("Windows audio unavailable: {e}")),
            enumerator: enumerator.ok(),
            sessions: Vec::new(),
            master: None,
            state: WinAudioState::default(),
            next_scan: Instant::now(),
            recent_writes: HashMap::new(),
        };
        audio.poll(Instant::now());
        audio
    }

    /// An instance without COM, holding a frozen state (rendering tests).
    #[cfg(test)]
    pub fn offline(state: WinAudioState) -> Self {
        WinAudio {
            enumerator: None,
            sessions: Vec::new(),
            master: None,
            state,
            error: None,
            next_scan: Instant::now() + Duration::from_secs(3600),
            recent_writes: HashMap::new(),
        }
    }

    pub fn state(&self) -> &WinAudioState {
        &self.state
    }

    pub fn status(&self) -> WinAudioStatus {
        WinAudioStatus {
            available: self.enumerator.is_some(),
            error: self.error.clone(),
            apps: self.state.apps.iter().map(|a| WinAppInfo { id: a.id.clone(), name: a.name.clone() }).collect(),
        }
    }

    /// Re-reads sessions and volumes when due. `true` when something changed.
    pub fn poll(&mut self, now: Instant) -> bool {
        if now < self.next_scan || self.enumerator.is_none() {
            return false;
        }
        self.next_scan = now + SCAN_INTERVAL;
        let previous = self.state.clone();
        if let Err(e) = self.scan(now) {
            self.error = Some(format!("cannot read Windows audio: {e}"));
        } else {
            self.error = None;
        }
        self.state != previous
    }

    fn guarded(&self, key: &str, now: Instant) -> bool {
        self.recent_writes.get(key).is_some_and(|at| now.duration_since(*at) < WRITE_GUARD)
    }

    fn scan(&mut self, now: Instant) -> windows::core::Result<()> {
        let Some(enumerator) = &self.enumerator else {
            return Ok(());
        };
        let mut sessions = Vec::new();
        let mut apps: Vec<WinApp> = Vec::new();
        // SAFETY: COM calls on valid interfaces, from the thread that initialized COM.
        unsafe {
            let default = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let master = Master { volume: default.Activate(CLSCTX_ALL, None)?, meter: default.Activate(CLSCTX_ALL, None)? };
            if !self.guarded(MASTER, now) {
                self.state.master_volume = master.volume.GetMasterVolumeLevelScalar()?;
                self.state.master_muted = master.volume.GetMute()?.as_bool();
            }
            self.master = Some(master);

            let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for d in 0..devices.GetCount()? {
                let Ok(manager) = devices.Item(d)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let list = manager.GetSessionEnumerator()?;
                for s in 0..list.GetCount()? {
                    let control = list.GetSession(s)?;
                    if control.GetState()? == AudioSessionStateExpired {
                        continue;
                    }
                    let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    let (id, name) = if control2.IsSystemSoundsSession() == S_OK {
                        ("system".to_string(), "System sounds".to_string())
                    } else {
                        match control2.GetProcessId().ok().filter(|pid| *pid != 0).and_then(process_name) {
                            Some(stem) => (stem.to_lowercase(), display_name(&stem)),
                            None => continue,
                        }
                    };
                    let Ok(volume) = control.cast::<ISimpleAudioVolume>() else {
                        continue;
                    };
                    if !apps.iter().any(|a| a.id == id) {
                        let mut app = WinApp { id: id.clone(), name, volume: volume.GetMasterVolume()?, muted: volume.GetMute()?.as_bool() };
                        // A value the app just wrote: keep ours.
                        if let Some(previous) = self.state.app(&id).filter(|_| self.guarded(&id, now)) {
                            app.volume = previous.volume;
                            app.muted = previous.muted;
                        }
                        apps.push(app);
                    }
                    sessions.push(Session { app: id, meter: control.cast().ok(), volume });
                }
            }
        }
        apps.sort_by_key(|a| a.name.to_lowercase());
        self.state.apps = apps;
        self.sessions = sessions;
        Ok(())
    }

    // --- Writing (the state is updated right away) ---------------------------------

    pub fn set_app_volume(&mut self, id: &str, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        for session in self.sessions.iter().filter(|s| s.app == id) {
            // SAFETY: valid interface; a null event context is allowed.
            let _ = unsafe { session.volume.SetMasterVolume(volume, std::ptr::null()) };
        }
        if let Some(app) = self.state.apps.iter_mut().find(|a| a.id == id) {
            app.volume = volume;
        }
        self.recent_writes.insert(id.to_string(), Instant::now());
    }

    pub fn toggle_app_mute(&mut self, id: &str) {
        let Some(muted) = self.state.app(id).map(|a| !a.muted) else {
            return;
        };
        for session in self.sessions.iter().filter(|s| s.app == id) {
            // SAFETY: valid interface; a null event context is allowed.
            let _ = unsafe { session.volume.SetMute(muted, std::ptr::null()) };
        }
        if let Some(app) = self.state.apps.iter_mut().find(|a| a.id == id) {
            app.muted = muted;
        }
        self.recent_writes.insert(id.to_string(), Instant::now());
    }

    pub fn set_master_volume(&mut self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        if let Some(master) = &self.master {
            // SAFETY: valid interface; a null event context is allowed.
            let _ = unsafe { master.volume.SetMasterVolumeLevelScalar(volume, std::ptr::null()) };
        }
        self.state.master_volume = volume;
        self.recent_writes.insert(MASTER.to_string(), Instant::now());
    }

    pub fn toggle_master_mute(&mut self) {
        let muted = !self.state.master_muted;
        if let Some(master) = &self.master {
            // SAFETY: valid interface; a null event context is allowed.
            let _ = unsafe { master.volume.SetMute(muted, std::ptr::null()) };
        }
        self.state.master_muted = muted;
        self.recent_writes.insert(MASTER.to_string(), Instant::now());
    }

    // --- Levels (meters) -----------------------------------------------------------

    /// An application's current (linear) peak: the maximum across its sessions.
    pub fn app_level(&self, id: &str) -> f32 {
        self.sessions
            .iter()
            .filter(|s| s.app == id)
            .filter_map(|s| s.meter.as_ref())
            // SAFETY: valid interface.
            .filter_map(|m| unsafe { m.GetPeakValue() }.ok())
            .fold(0.0, f32::max)
    }

    pub fn master_level(&self) -> f32 {
        // SAFETY: valid interface.
        self.master.as_ref().and_then(|m| unsafe { m.meter.GetPeakValue() }.ok()).unwrap_or(0.0)
    }
}

impl Default for WinAudio {
    fn default() -> Self {
        Self::new()
    }
}

/// A process's executable name, without its folder or `.exe`.
fn process_name(pid: u32) -> Option<String> {
    // SAFETY: the handle is opened with limited query rights then closed, and the
    // buffer's length is passed along.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size);
        let _ = CloseHandle(handle);
        result.ok()?;
        let path = String::from_utf16_lossy(&buffer[..size as usize]);
        Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned())
    }
}

/// `discord` becomes `Discord`.
pub(crate) fn display_name(stem: &str) -> String {
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names() {
        assert_eq!(display_name("discord"), "Discord");
        assert_eq!(display_name("Spotify"), "Spotify");
        assert_eq!(display_name(""), "");
    }

    #[test]
    fn offline_writes_update_state() {
        let mut audio = WinAudio::offline(WinAudioState {
            master_volume: 0.5,
            master_muted: false,
            apps: vec![WinApp { id: "discord".into(), name: "Discord".into(), volume: 1.0, muted: false }],
        });
        audio.set_app_volume("discord", 0.25);
        audio.toggle_app_mute("discord");
        audio.toggle_master_mute();
        audio.set_master_volume(2.0);
        let state = audio.state();
        assert_eq!(state.app("discord").unwrap().volume, 0.25);
        assert!(state.app("discord").unwrap().muted);
        assert!(state.master_muted);
        assert_eq!(state.master_volume, 1.0, "clamped to 1");
    }

    /// Reads the machine's real audio sessions (ignored by default).
    #[test]
    #[ignore = "depends on the machine"]
    fn lists_real_sessions() {
        let audio = WinAudio::new();
        let status = audio.status();
        assert!(status.available, "{:?}", status.error);
        println!("output: {:.0} %", audio.state().master_volume * 100.0);
        for app in &audio.state().apps {
            println!("{} ({}): {:.0} %, muted = {}", app.name, app.id, app.volume * 100.0, app.muted);
        }
    }
}
