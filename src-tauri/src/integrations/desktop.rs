//! Windows desktop state used by the LEDs of the "system" actions:
//! - whether media is playing (through Windows' media controls: Spotify, a browser,
//!   a video player, ...) drives the LED of the play / pause key;
//! - which applications are running drives the LED of "open an application".
//!
//! Polled from the engine thread (COM is already initialized as multithreaded).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use windows::core::{Interface, HSTRING};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

const MEDIA_INTERVAL: Duration = Duration::from_millis(300);
/// Right after a media key, re-read quickly so the LED follows the press.
const MEDIA_NUDGE: Duration = Duration::from_millis(120);
const PROCESS_INTERVAL: Duration = Duration::from_secs(2);

pub struct Desktop {
    media: Option<GlobalSystemMediaTransportControlsSessionManager>,
    media_playing: bool,
    /// Running executables, lowercased and without `.exe`.
    running: HashSet<String>,
    next_media: Instant,
    next_processes: Instant,
    /// The executables an "open an application" target may stand for (`None` when it
    /// is not an application: a web address, a folder, ...). Computed once per target.
    targets: RefCell<HashMap<String, Option<Vec<String>>>>,
    live: bool,
}

impl Desktop {
    /// Must be created on the thread that will use it.
    pub fn new() -> Self {
        // SAFETY: initializes COM for the current thread (usually already done, which
        // makes this a no-op).
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let media = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.join());
        if let Err(e) = &media {
            log::warn!("Windows media controls unavailable: {e}");
        }
        let now = Instant::now();
        let mut desktop = Desktop {
            media: media.ok(),
            media_playing: false,
            running: HashSet::new(),
            next_media: now,
            next_processes: now,
            targets: RefCell::new(HashMap::new()),
            live: true,
        };
        desktop.poll(now);
        desktop
    }

    /// A frozen state, with no system calls (rendering tests).
    #[cfg(test)]
    pub fn offline(media_playing: bool, running: &[&str]) -> Self {
        let later = Instant::now() + Duration::from_secs(3600);
        Desktop {
            media: None,
            media_playing,
            running: running.iter().map(|s| s.to_string()).collect(),
            next_media: later,
            next_processes: later,
            targets: RefCell::new(HashMap::new()),
            live: false,
        }
    }

    pub fn media_playing(&self) -> bool {
        self.media_playing
    }

    /// A media key was just sent: re-read the state very soon.
    pub fn nudge_media(&mut self) {
        if self.live {
            self.next_media = self.next_media.min(Instant::now() + MEDIA_NUDGE);
        }
    }

    /// Is the application `target` opens currently running? `None` when `target` is
    /// not an application (a web address, a file, a folder); the LED then follows the press.
    pub fn app_running(&self, target: &str) -> Option<bool> {
        let key = target.trim().to_lowercase();
        let mut cache = self.targets.borrow_mut();
        let candidates = cache.entry(key).or_insert_with(|| if self.live { app_candidates(target) } else { offline_candidates(target) });
        candidates.as_ref().map(|names| names.iter().any(|n| self.running.contains(n)))
    }

    /// Re-reads whatever is due. `true` when something changed (LEDs need a refresh).
    pub fn poll(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if now >= self.next_media {
            self.next_media = now + MEDIA_INTERVAL;
            if let Some(manager) = &self.media {
                let playing = media_playing(manager);
                changed |= playing != self.media_playing;
                self.media_playing = playing;
            }
        }
        if now >= self.next_processes {
            self.next_processes = now + PROCESS_INTERVAL;
            let running = running_processes();
            changed |= running != self.running;
            self.running = running;
        }
        changed
    }
}

impl Default for Desktop {
    fn default() -> Self {
        Self::new()
    }
}

fn session_playing(session: &GlobalSystemMediaTransportControlsSession) -> bool {
    session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .is_ok_and(|status| status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

/// Whether the "current" session is playing (the one the media keys drive), or
/// failing that any session at all.
fn media_playing(manager: &GlobalSystemMediaTransportControlsSessionManager) -> bool {
    if let Ok(session) = manager.GetCurrentSession() {
        return session_playing(&session);
    }
    manager
        .GetSessions()
        .map(|list| (0..list.Size().unwrap_or(0)).filter_map(|i| list.GetAt(i).ok()).any(|s| session_playing(&s)))
        .unwrap_or(false)
}

/// Names of every process (lowercased, without `.exe`).
fn running_processes() -> HashSet<String> {
    let mut names = HashSet::new();
    // SAFETY: the snapshot is read entry by entry then closed; `dwSize` is set.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return names;
        };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            names.insert(stem(&String::from_utf16_lossy(&entry.szExeFile[..len])));
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    names
}

/// `C:\...\Discord.exe` becomes `discord`.
fn stem(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn extension(target: &str) -> Option<String> {
    Path::new(target).extension().map(|e| e.to_string_lossy().to_lowercase())
}

/// Executables a target may match, without any system call.
fn offline_candidates(target: &str) -> Option<Vec<String>> {
    let target = target.trim();
    if target.is_empty() || target.contains("://") {
        return None;
    }
    let bare_name = !target.contains(['\\', '/']);
    match extension(target).as_deref() {
        Some("exe") | Some("lnk") => Some(vec![stem(target)]),
        // A bare "discord" is an executable name; a path without an extension is a folder.
        None if bare_name => Some(vec![stem(target)]),
        _ => None,
    }
}

/// Like [`offline_candidates`], but it also reads what a `.lnk` shortcut points to.
fn app_candidates(target: &str) -> Option<Vec<String>> {
    let mut names = offline_candidates(target)?;
    if extension(target).as_deref() == Some("lnk") {
        if let Some((path, args)) = shortcut_target(target.trim()) {
            // Launchers like "Update.exe --processStart Discord.exe": the second one is
            // the process that matters.
            let started = args
                .split_whitespace()
                .skip_while(|a| !a.eq_ignore_ascii_case("--processStart"))
                .nth(1)
                .map(|exe| stem(exe.trim_matches('"')));
            match started {
                Some(exe) => names.push(exe),
                None if extension(&path).as_deref() == Some("exe") => names.push(stem(&path)),
                None => {}
            }
        }
    }
    names.retain(|n| !n.is_empty());
    Some(names)
}

/// The program and arguments of a Windows shortcut.
fn shortcut_target(lnk: &str) -> Option<(String, String)> {
    // SAFETY: the shell COM objects are only used on this thread, and each buffer's
    // length is passed along.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(lnk), STGM_READ).ok()?;
        let mut path = [0u16; 1024];
        link.GetPath(&mut path, std::ptr::null_mut(), 0).ok()?;
        let mut args = [0u16; 1024];
        let _ = link.GetArguments(&mut args);
        let text = |buf: &[u16]| String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())]);
        Some((text(&path), text(&args)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_targets() {
        let desktop = Desktop::offline(false, &["discord", "obs64"]);
        assert_eq!(desktop.app_running(r"C:\Program Files\obs-studio\bin\64bit\obs64.exe"), Some(true));
        assert_eq!(desktop.app_running(r"C:\Users\me\Desktop\Discord.lnk"), Some(true), "the shortcut's name");
        assert_eq!(desktop.app_running("spotify.exe"), Some(false));
        assert_eq!(desktop.app_running("https://twitch.tv"), None, "a web address");
        assert_eq!(desktop.app_running(r"C:\Music\set.mp3"), None, "a file");
        assert_eq!(desktop.app_running(r"C:\Users\me\Documents"), None, "a folder");
        assert_eq!(desktop.app_running("discord"), Some(true), "a bare name");
        assert_eq!(desktop.app_running(""), None);
    }

    /// Reads the real state of this machine (ignored by default).
    #[test]
    #[ignore = "depends on the machine"]
    fn reads_real_state() {
        let desktop = Desktop::new();
        println!("media playing: {}", desktop.media_playing());
        println!("{} processes, explorer = {:?}", desktop.running.len(), desktop.app_running("explorer.exe"));
        assert!(desktop.running.contains("explorer"));
    }
}
