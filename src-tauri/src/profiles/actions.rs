//! Execution of the actions shared by every profile (Voicemeeter, OBS, Windows,
//! applications, keyboard shortcuts, macros) and the state of their LEDs.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::{Ctx, Outcome};
use crate::config::{Action, VmRecorderCommand};
use crate::events::LogDir;
use crate::integrations::desktop::Desktop;
use crate::integrations::obs::{Obs, ObsState};
use crate::integrations::system;
use crate::integrations::voicemeeter::{VmState, Voicemeeter};
use crate::integrations::winaudio::{WinAudio, WinAudioState};

/// How many macros may run at once; past that, new ones are ignored.
const MAX_RUNNING_MACROS: usize = 16;
/// Steps of a macro, nested macros included.
const MAX_MACRO_STEPS: usize = 256;
const MAX_MACRO_DEPTH: usize = 8;

/// State of the driven applications (`None` means not connected).
#[derive(Clone, Copy)]
pub(crate) struct Apps<'a> {
    pub vm: Option<&'a VmState>,
    pub obs: Option<&'a ObsState>,
    pub win: &'a WinAudioState,
    pub desktop: &'a Desktop,
}

impl<'a> Apps<'a> {
    pub fn of(vm: &'a Voicemeeter, obs: &'a Obs, win: &'a WinAudio, desktop: &'a Desktop) -> Self {
        Apps { vm: vm.state(), obs: obs.state(), win: win.state(), desktop }
    }
}

/// Media keys whose LED follows a Windows state.
fn is_play_pause_key(keys: &str) -> bool {
    matches!(keys.trim().to_ascii_lowercase().as_str(), "playpause" | "mediaplaypause" | "play")
}

fn is_mute_key(keys: &str) -> bool {
    matches!(keys.trim().to_ascii_lowercase().as_str(), "mute" | "volumemute" | "audiovolumemute")
}

fn is_media_key(keys: &str) -> bool {
    is_play_pause_key(keys)
        || matches!(
            keys.trim().to_ascii_lowercase().as_str(),
            "next" | "nexttrack" | "mediatracknext" | "prev" | "previous" | "prevtrack" | "mediatrackprevious" | "stop" | "mediastop"
        )
}

/// Runs a one-shot action (a press) that does not depend on the profile. Macros are
/// queued by the runtime ([`MacroQueue`]), and layers are its business too.
pub fn execute(ctx: &mut Ctx, action: &Action) -> Outcome {
    match action {
        Action::VmStripMute { strip } => ctx.vm.toggle_strip_mute(*strip),
        Action::VmStripSolo { strip } => ctx.vm.toggle_strip_solo(*strip),
        Action::VmStripBus { strip, bus } => ctx.vm.toggle_strip_route(*strip, *bus),
        Action::VmBusMute { bus } => ctx.vm.toggle_bus_mute(*bus),
        Action::VmStripGainReset { strip } => ctx.vm.set_strip_gain(*strip, 0.0),
        Action::VmBusGainReset { bus } => ctx.vm.set_bus_gain(*bus, 0.0),
        Action::VmRecorder { command } => ctx.vm.recorder(*command),
        Action::ObsSwitchScene { scene } => ctx.obs.set_scene(scene),
        Action::ObsToggleSourceMute { source } => ctx.obs.toggle_mute(source),
        Action::ObsToggleStream => ctx.obs.toggle_stream(),
        Action::ObsToggleRecord => ctx.obs.toggle_record(),
        Action::WinAppMute { app } => ctx.win.toggle_app_mute(app),
        Action::WinMasterMute => ctx.win.toggle_master_mute(),
        Action::LaunchApp { target, args } => {
            ctx.surface.log.push(LogDir::Info, String::new(), format!("Opening '{target}'"));
            if let Err(e) = system::launch_detached(target, args) {
                report(ctx, e);
            }
        }
        Action::KeyPress { keys } => {
            if let Err(e) = system::send_keys(keys) {
                report(ctx, e);
            }
            if is_media_key(keys) {
                ctx.desktop.nudge_media();
            }
        }
        Action::SwitchProfile { profile_id } => return Outcome::SwitchProfile(profile_id.clone()),
        _ => {}
    }
    Outcome::None
}

fn report(ctx: &mut Ctx, error: String) {
    log::warn!("{error}");
    ctx.surface.log.push(LogDir::Info, String::new(), format!("Action failed: {error}"));
}

/// The LED of an action placed on a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Led {
    /// Follows a state (mute, active scene, playback, a running application, ...).
    State(bool),
    /// A stateless action (next track, 0 dB, a keyboard shortcut, ...): lit while the
    /// button is pressed, and while a macro runs.
    Momentary,
    /// Profile-specific (layers): the runtime decides.
    Runtime,
}

/// LED of a one-shot action.
pub(crate) fn led_of(action: &Action, apps: Apps, active_profile: &str) -> Led {
    let on = match action {
        Action::VmStripMute { strip } => apps.vm.and_then(|v| v.strip(*strip)).is_some_and(|s| s.mute),
        Action::VmStripSolo { strip } => apps.vm.and_then(|v| v.strip(*strip)).is_some_and(|s| s.solo),
        Action::VmStripBus { strip, bus } => apps
            .vm
            .and_then(|v| {
                let index = v.kind.bus_index(*bus)?;
                v.strip(*strip)?.routes.get(index).copied()
            })
            .unwrap_or(false),
        Action::VmBusMute { bus } => apps.vm.and_then(|v| v.bus(*bus)).is_some_and(|b| b.mute),
        Action::VmRecorder { command } => match command {
            VmRecorderCommand::Play => apps.vm.is_some_and(|v| v.recorder.playing),
            VmRecorderCommand::Record => apps.vm.is_some_and(|v| v.recorder.recording),
            VmRecorderCommand::Pause => apps.vm.is_some_and(|v| v.recorder.paused),
            VmRecorderCommand::Stop | VmRecorderCommand::Rewind | VmRecorderCommand::FastForward => return Led::Momentary,
        },
        Action::VmStripGainReset { .. } | Action::VmBusGainReset { .. } => return Led::Momentary,
        Action::ObsSwitchScene { scene } => apps.obs.is_some_and(|o| o.scene(scene) == Some(o.current_scene.as_str())),
        Action::ObsToggleSourceMute { source } => apps.obs.and_then(|o| o.input(source)).is_some_and(|i| i.muted),
        Action::ObsToggleStream => apps.obs.is_some_and(|o| o.streaming),
        Action::ObsToggleRecord => apps.obs.is_some_and(|o| o.recording),
        Action::WinAppMute { app } => apps.win.app(app).is_some_and(|a| a.muted),
        Action::WinMasterMute => apps.win.master_muted,
        Action::SwitchProfile { profile_id } => profile_id == active_profile,
        Action::KeyPress { keys } if is_play_pause_key(keys) => apps.desktop.media_playing(),
        Action::KeyPress { keys } if is_mute_key(keys) => apps.win.master_muted,
        Action::KeyPress { .. } | Action::Macro { .. } => return Led::Momentary,
        Action::LaunchApp { target, .. } => return apps.desktop.app_running(target).map_or(Led::Momentary, Led::State),
        Action::LayerNext | Action::LayerPrev => return Led::Runtime,
        _ => false,
    };
    Led::State(on)
}

/// A running macro: the remaining steps, and when the next one is due.
struct Run {
    steps: VecDeque<Action>,
    resume_at: Instant,
    /// The button that started it (its LED stays lit while the macro runs).
    origin: Option<u8>,
}

impl Run {
    /// Delays at the head of the queue start now, right after the previous step.
    fn start_delays(&mut self, now: Instant) {
        while let Some(Action::Delay { ms }) = self.steps.front() {
            self.resume_at = self.resume_at.max(now) + Duration::from_millis(u64::from(*ms));
            self.steps.pop_front();
        }
    }
}

/// The macros currently running. It lives in the engine, so a macro that switches
/// profile carries on under the next one.
#[derive(Default)]
pub struct MacroQueue {
    runs: Vec<Run>,
}

impl MacroQueue {
    /// Starts a macro, flattening nested ones. `origin` is the note of the button
    /// that started it.
    pub fn start(&mut self, steps: &[Action], now: Instant, origin: Option<u8>) {
        if self.runs.len() >= MAX_RUNNING_MACROS {
            log::warn!("too many macros running: ignored");
            return;
        }
        let mut flat = VecDeque::new();
        flatten(steps, &mut flat, 0);
        if !flat.is_empty() {
            self.runs.push(Run { steps: flat, resume_at: now, origin });
        }
    }

    /// Next step due right now (delays are handled here).
    pub fn next_due(&mut self, now: Instant) -> Option<Action> {
        let mut due = None;
        for run in self.runs.iter_mut().filter(|r| r.resume_at <= now) {
            run.start_delays(now);
            if run.resume_at > now {
                continue;
            }
            if let Some(step) = run.steps.pop_front() {
                run.start_delays(now);
                due = Some(step);
                break;
            }
        }
        self.runs.retain(|r| !r.steps.is_empty());
        due
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// A macro started by this button is still running.
    pub fn running_from(&self, note: u8) -> bool {
        self.runs.iter().any(|r| r.origin == Some(note))
    }
}

fn flatten(steps: &[Action], out: &mut VecDeque<Action>, depth: usize) {
    for step in steps {
        if out.len() >= MAX_MACRO_STEPS {
            return;
        }
        match step {
            Action::Macro { steps, .. } if depth < MAX_MACRO_DEPTH => flatten(steps, out, depth + 1),
            Action::Macro { .. } | Action::None => {}
            step => out.push_back(step.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delay(ms: u32) -> Action {
        Action::Delay { ms }
    }

    #[test]
    fn macro_steps_wait_for_delays() {
        let t0 = Instant::now();
        let mut queue = MacroQueue::default();
        let inner = Action::Macro { name: "in".into(), steps: vec![Action::LayerPrev, delay(0), Action::ObsToggleRecord] };
        queue.start(&[Action::LayerNext, delay(100), inner, Action::None], t0, Some(0x5e));
        assert!(queue.running_from(0x5e));

        assert_eq!(queue.next_due(t0), Some(Action::LayerNext));
        assert_eq!(queue.next_due(t0), None, "a 100 ms delay");
        let t1 = t0 + Duration::from_millis(100);
        assert_eq!(queue.next_due(t1), Some(Action::LayerPrev), "the nested macro is flattened");
        assert_eq!(queue.next_due(t1), Some(Action::ObsToggleRecord), "a zero delay runs at once");
        assert_eq!(queue.next_due(t1), None);
        assert!(queue.is_empty());
    }

    #[test]
    fn macros_run_side_by_side() {
        let t0 = Instant::now();
        let mut queue = MacroQueue::default();
        queue.start(&[delay(50), Action::LayerNext], t0, None);
        queue.start(&[Action::LayerPrev], t0, None);
        assert_eq!(queue.next_due(t0), Some(Action::LayerPrev), "the first one waits, the second goes");
        assert_eq!(queue.next_due(t0 + Duration::from_millis(60)), Some(Action::LayerNext));
        assert!(queue.is_empty());
    }
}
