//! Actions that can be assigned to a control.

use serde::{Deserialize, Serialize};

/// A Voicemeeter bus, identified by name (stable across editions, unlike the
/// `Bus[i]` index which depends on Banana / Potato).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum VmBus {
    A1,
    A2,
    A3,
    A4,
    A5,
    B1,
    B2,
    B3,
}

impl VmBus {
    pub const ALL: [VmBus; 8] = [VmBus::A1, VmBus::A2, VmBus::A3, VmBus::A4, VmBus::A5, VmBus::B1, VmBus::B2, VmBus::B3];

    /// Voicemeeter name, also used in parameter paths (`Strip[i].A1`).
    pub fn name(self) -> &'static str {
        match self {
            VmBus::A1 => "A1",
            VmBus::A2 => "A2",
            VmBus::A3 => "A3",
            VmBus::A4 => "A4",
            VmBus::A5 => "A5",
            VmBus::B1 => "B1",
            VmBus::B2 => "B2",
            VmBus::B3 => "B3",
        }
    }
}

/// An OBS scene or source: by **position** in OBS's list (1 is the first one, and
/// it follows additions / renames) or by **name**. In JSON: `2` or `"Mic"`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ObsRef {
    Slot(u8),
    Name(String),
}

/// Command for Voicemeeter's built-in player / recorder (Banana, Potato).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VmRecorderCommand {
    Play,
    Stop,
    Record,
    Pause,
    Rewind,
    FastForward,
}

impl VmRecorderCommand {
    /// Matching Voicemeeter parameter (writing 1 triggers the command).
    pub fn param(self) -> &'static str {
        match self {
            VmRecorderCommand::Play => "Recorder.play",
            VmRecorderCommand::Stop => "Recorder.stop",
            VmRecorderCommand::Record => "Recorder.record",
            VmRecorderCommand::Pause => "Recorder.pause",
            VmRecorderCommand::Rewind => "Recorder.rew",
            VmRecorderCommand::FastForward => "Recorder.ff",
        }
    }
}

/// Action triggered by a control. Strip indices are 0-based (`Strip[i]`).
///
/// - **Continuous** actions (gain, pan, volume): faders, V-Pots, jog.
/// - **Toggle** actions (mute, solo, routing, layers, macros, ...): buttons, V-Pot pushes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    None,
    VmStripGain { strip: u8 },
    VmStripMute { strip: u8 },
    VmStripSolo { strip: u8 },
    VmStripBus { strip: u8, bus: VmBus },
    VmStripPan { strip: u8 },
    VmBusGain { bus: VmBus },
    VmBusMute { bus: VmBus },
    /// Resets the gain to 0 dB (on a button: the motorized fader follows).
    VmStripGainReset { strip: u8 },
    VmBusGainReset { bus: VmBus },
    ObsSwitchScene { scene: ObsRef },
    ObsToggleSourceMute { source: ObsRef },
    ObsSourceVolume { source: ObsRef },
    ObsToggleStream,
    ObsToggleRecord,
    VmRecorder { command: VmRecorderCommand },
    /// Volume / mute of an application in the Windows volume mixer (`app` is the
    /// executable name without `.exe`, lowercased; `system` means system sounds).
    WinAppVolume { app: String },
    WinAppMute { app: String },
    /// Volume / mute of the default Windows audio output.
    WinMasterVolume,
    WinMasterMute,
    /// Opens an application, a file, a folder or a web address.
    LaunchApp {
        target: String,
        #[serde(default)]
        args: String,
    },
    /// Keyboard shortcut sent to Windows ("ctrl+shift+m", "playpause", ...).
    KeyPress { keys: String },
    /// Pause between two macro steps.
    Delay { ms: u32 },
    /// Sequence of actions run in order.
    Macro {
        #[serde(default)]
        name: String,
        steps: Vec<Action>,
    },
    /// Next / previous layer of the profile (BANK < > buttons by default).
    LayerNext,
    LayerPrev,
    SwitchProfile { profile_id: String },
}

impl Action {
    /// Action driven by a value (fader, V-Pot) rather than by a press.
    pub fn is_continuous(&self) -> bool {
        matches!(
            self,
            Action::VmStripGain { .. }
                | Action::VmStripPan { .. }
                | Action::VmBusGain { .. }
                | Action::ObsSourceVolume { .. }
                | Action::WinAppVolume { .. }
                | Action::WinMasterVolume
        )
    }

    /// Action an accidental press must not trigger (starting or stopping an OBS
    /// stream or recording), including inside a macro.
    pub fn is_critical(&self) -> bool {
        match self {
            Action::ObsToggleStream | Action::ObsToggleRecord => true,
            Action::Macro { steps, .. } => steps.iter().any(Action::is_critical),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_shape() {
        let action = Action::VmStripBus { strip: 2, bus: VmBus::B1 };
        let json = serde_json::to_string(&action).unwrap();
        assert_eq!(json, r#"{"type":"vmStripBus","strip":2,"bus":"B1"}"#);
        assert_eq!(serde_json::from_str::<Action>(&json).unwrap(), action);

        assert_eq!(serde_json::to_string(&Action::LayerNext).unwrap(), r#"{"type":"layerNext"}"#);
        let switch = Action::SwitchProfile { profile_id: "obs".into() };
        assert_eq!(serde_json::to_string(&switch).unwrap(), r#"{"type":"switchProfile","profileId":"obs"}"#);
    }

    #[test]
    fn macros_and_system_actions() {
        let json = r#"{"type":"macro","name":"Live ON","steps":[
            {"type":"obsSwitchScene","scene":"Intro"},
            {"type":"delay","ms":500},
            {"type":"launchApp","target":"C:\\Apps\\chat.exe"},
            {"type":"keyPress","keys":"ctrl+shift+m"},
            {"type":"obsToggleStream"}]}"#;
        let action: Action = serde_json::from_str(json).unwrap();
        let Action::Macro { name, steps } = &action else { panic!("expected a macro") };
        assert_eq!(name, "Live ON");
        assert_eq!(steps[2], Action::LaunchApp { target: r"C:\Apps\chat.exe".into(), args: String::new() });
        assert!(action.is_critical(), "contains a stream toggle");
        assert!(!Action::Macro { name: String::new(), steps: vec![Action::Delay { ms: 1 }] }.is_critical());

        let rec = Action::VmRecorder { command: VmRecorderCommand::FastForward };
        assert_eq!(serde_json::to_string(&rec).unwrap(), r#"{"type":"vmRecorder","command":"fastForward"}"#);
        assert!(Action::WinAppVolume { app: "discord".into() }.is_continuous());
        assert!(!Action::WinAppMute { app: "discord".into() }.is_continuous());
    }

    #[test]
    fn obs_refs_by_slot_or_name() {
        let by_slot = Action::ObsSwitchScene { scene: ObsRef::Slot(2) };
        assert_eq!(serde_json::to_string(&by_slot).unwrap(), r#"{"type":"obsSwitchScene","scene":2}"#);
        let by_name: Action = serde_json::from_str(r#"{"type":"obsSourceVolume","source":"Mic"}"#).unwrap();
        assert_eq!(by_name, Action::ObsSourceVolume { source: ObsRef::Name("Mic".into()) });
        assert!(by_name.is_continuous());
    }
}
