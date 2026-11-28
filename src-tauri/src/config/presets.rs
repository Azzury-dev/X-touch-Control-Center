//! Presets shipped with the application.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::action::{Action, ObsRef, VmBus, VmRecorderCommand};
use super::control::ControlId;
use super::model::{AbletonSettings, AppConfig, AppKind, Layer, ObsSettings, Profile, UiSettings, CONFIG_VERSION};
use crate::mackie::ids;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Preset {
    VmBanana,
    VmPotato,
    Obs,
    /// Full Mackie relay: no bindings at all.
    Ableton,
}

impl Preset {
    pub fn layers(self) -> Vec<Layer> {
        match self {
            Preset::VmBanana => voicemeeter_banana(),
            Preset::VmPotato => voicemeeter_potato(),
            Preset::Obs => obs(),
            Preset::Ableton => vec![Layer::new("Mackie relay")],
        }
    }

    pub fn app(self) -> AppKind {
        match self {
            Preset::VmBanana | Preset::VmPotato => AppKind::Voicemeeter,
            Preset::Obs => AppKind::Obs,
            Preset::Ableton => AppKind::Ableton,
        }
    }

    pub fn default_name(self) -> &'static str {
        match self {
            Preset::VmBanana => "Voicemeeter",
            Preset::VmPotato => "Voicemeeter Potato",
            Preset::Obs => "OBS",
            Preset::Ableton => "Ableton",
        }
    }

    pub fn profile(self, id: String) -> Profile {
        Profile { id, name: self.default_name().into(), app: self.app(), layers: self.layers() }
    }
}

fn button(base: u8, strip: u8) -> ControlId {
    ControlId::Button(base + strip)
}

/// "One channel is one input" bindings, shared by Banana and Potato: fader = gain,
/// REC = to A1, SOLO = to A2, MUTE = mute, SELECT = to B1, V-Pot rotation = pan,
/// V-Pot push = reset gain to 0 dB.
fn strip_bindings(layer: &mut Layer, strip: u8) {
    let b = &mut layer.bindings;
    b.insert(ControlId::Fader(strip), Action::VmStripGain { strip });
    b.insert(button(ids::REC_BASE, strip), Action::VmStripBus { strip, bus: VmBus::A1 });
    b.insert(button(ids::SOLO_BASE, strip), Action::VmStripBus { strip, bus: VmBus::A2 });
    b.insert(button(ids::MUTE_BASE, strip), Action::VmStripMute { strip });
    b.insert(button(ids::SELECT_BASE, strip), Action::VmStripBus { strip, bus: VmBus::B1 });
    b.insert(button(ids::VPOT_PUSH_BASE, strip), Action::VmStripGainReset { strip });
    b.insert(ControlId::VPot(strip), Action::VmStripPan { strip });
}

/// A channel driving a bus: fader = gain, MUTE = mute, V-Pot push = reset gain to 0 dB.
fn bus_bindings(layer: &mut Layer, fader: u8, bus: VmBus) {
    let b = &mut layer.bindings;
    b.insert(ControlId::Fader(fader), Action::VmBusGain { bus });
    b.insert(button(ids::MUTE_BASE, fader), Action::VmBusMute { bus });
    b.insert(button(ids::VPOT_PUSH_BASE, fader), Action::VmBusGainReset { bus });
}

/// Transport keys drive Voicemeeter's player / recorder.
fn recorder_bindings(layer: &mut Layer) {
    use VmRecorderCommand::*;
    for (note, command) in [
        (ids::REWIND, Rewind),
        (ids::FAST_FORWARD, FastForward),
        (ids::STOP, Stop),
        (ids::PLAY, Play),
        (ids::RECORD, Record),
    ] {
        layer.bindings.insert(ControlId::Button(note), Action::VmRecorder { command });
    }
}

/// Banana: 3 hardware inputs + 2 virtual ones (faders 1-5), buses A1, A2, B1 on
/// faders 6-8 with their MUTE, and B2 on the master (its mute is SOLO 8).
pub fn voicemeeter_banana() -> Vec<Layer> {
    let mut layer = Layer::new("Voicemeeter Banana");
    for strip in 0..5 {
        strip_bindings(&mut layer, strip);
    }
    for (fader, bus) in [(5, VmBus::A1), (6, VmBus::A2), (7, VmBus::B1)] {
        bus_bindings(&mut layer, fader, bus);
    }
    layer.bindings.insert(ControlId::Fader(ids::MASTER_FADER), Action::VmBusGain { bus: VmBus::B2 });
    layer.bindings.insert(button(ids::SOLO_BASE, 7), Action::VmBusMute { bus: VmBus::B2 });
    recorder_bindings(&mut layer);
    vec![layer]
}

/// Potato: layer 1 is the 8 inputs (faders 1-8), layer 2 the 8 buses (A1-A5,
/// B1-B3) with their mute. The master drives bus A1 in both layers, and BANK < >
/// switches layers.
pub fn voicemeeter_potato() -> Vec<Layer> {
    let mut inputs = Layer::new("Inputs");
    for strip in 0..8 {
        strip_bindings(&mut inputs, strip);
    }

    let mut buses = Layer::new("Buses");
    for (fader, bus) in VmBus::ALL.into_iter().enumerate() {
        bus_bindings(&mut buses, fader as u8, bus);
    }

    for layer in [&mut inputs, &mut buses] {
        layer.bindings.insert(ControlId::Fader(ids::MASTER_FADER), Action::VmBusGain { bus: VmBus::A1 });
        layer.bindings.insert(ControlId::Button(ids::BANK_LEFT), Action::LayerPrev);
        layer.bindings.insert(ControlId::Button(ids::BANK_RIGHT), Action::LayerNext);
        recorder_bindings(layer);
    }
    vec![inputs, buses]
}

/// OBS: faders 1-8 are the volume of the first 8 audio sources, MUTE their mute,
/// SELECT 1-8 scenes 1-8, REC (transport) the recording and PLAY the stream.
/// Everything is targeted by position in OBS's lists, so the preset works without
/// OBS running and follows additions / renames.
pub fn obs() -> Vec<Layer> {
    let mut layer = Layer::new("OBS");
    for i in 0..8u8 {
        let slot = ObsRef::Slot(i + 1);
        layer.bindings.insert(ControlId::Fader(i), Action::ObsSourceVolume { source: slot.clone() });
        layer.bindings.insert(button(ids::MUTE_BASE, i), Action::ObsToggleSourceMute { source: slot.clone() });
        layer.bindings.insert(button(ids::SELECT_BASE, i), Action::ObsSwitchScene { scene: slot });
    }
    layer.bindings.insert(ControlId::Button(ids::RECORD), Action::ObsToggleRecord);
    layer.bindings.insert(ControlId::Button(ids::PLAY), Action::ObsToggleStream);
    vec![layer]
}

/// First-launch configuration: Voicemeeter (Banana preset) on F1, OBS on F2 and
/// Ableton on F3.
pub fn default_config() -> AppConfig {
    let profiles = vec![
        Preset::VmBanana.profile("voicemeeter".into()),
        Preset::Obs.profile("obs".into()),
        Preset::Ableton.profile("ableton".into()),
    ];
    let mut config = AppConfig {
        version: CONFIG_VERSION,
        profiles,
        active_profile: "voicemeeter".into(),
        global_bindings: BTreeMap::new(),
        obs: ObsSettings::default(),
        ableton: AbletonSettings::default(),
        ui: UiSettings::default(),
    };
    for id in ["voicemeeter", "obs", "ableton"] {
        config.assign_fkey(id);
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banana_matches_spec_table() {
        let layers = voicemeeter_banana();
        assert_eq!(layers.len(), 1);
        let b = &layers[0].bindings;
        assert_eq!(b[&ControlId::Fader(0)], Action::VmStripGain { strip: 0 });
        assert_eq!(b[&ControlId::Fader(4)], Action::VmStripGain { strip: 4 });
        assert!(!b.contains_key(&"btn.rec.6".parse().unwrap()));
        assert_eq!(b[&"btn.rec.3".parse().unwrap()], Action::VmStripBus { strip: 2, bus: VmBus::A1 });
        assert_eq!(b[&"btn.solo.1".parse().unwrap()], Action::VmStripBus { strip: 0, bus: VmBus::A2 });
        assert_eq!(b[&"btn.select.5".parse().unwrap()], Action::VmStripBus { strip: 4, bus: VmBus::B1 });
        assert_eq!(b[&"vpot_push.2".parse().unwrap()], Action::VmStripGainReset { strip: 1 });
        assert_eq!(b[&"vpot_push.6".parse().unwrap()], Action::VmBusGainReset { bus: VmBus::A1 });
        assert_eq!(b[&"vpot.4".parse().unwrap()], Action::VmStripPan { strip: 3 });
        assert_eq!(b[&"fader.6".parse().unwrap()], Action::VmBusGain { bus: VmBus::A1 });
        assert_eq!(b[&"btn.mute.7".parse().unwrap()], Action::VmBusMute { bus: VmBus::A2 });
        assert_eq!(b[&"fader.8".parse().unwrap()], Action::VmBusGain { bus: VmBus::B1 });
        assert_eq!(b[&"fader.9".parse().unwrap()], Action::VmBusGain { bus: VmBus::B2 });
        assert_eq!(b[&"btn.solo.8".parse().unwrap()], Action::VmBusMute { bus: VmBus::B2 });
        assert_eq!(
            b[&"transport.rec".parse().unwrap()],
            Action::VmRecorder { command: VmRecorderCommand::Record },
            "transport keys drive the Voicemeeter recorder"
        );
    }

    #[test]
    fn potato_has_two_layers() {
        let layers = voicemeeter_potato();
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].bindings[&ControlId::Fader(7)], Action::VmStripGain { strip: 7 });
        assert_eq!(layers[1].bindings[&ControlId::Fader(4)], Action::VmBusGain { bus: VmBus::A5 });
        assert_eq!(layers[1].bindings[&ControlId::Fader(7)], Action::VmBusGain { bus: VmBus::B3 });
        for layer in &layers {
            assert_eq!(layer.bindings[&"btn.bank_right".parse().unwrap()], Action::LayerNext);
            assert_eq!(layer.bindings[&"fader.9".parse().unwrap()], Action::VmBusGain { bus: VmBus::A1 });
        }
    }

    #[test]
    fn obs_preset_matches_spec() {
        let b = &obs()[0].bindings;
        assert_eq!(b[&"fader.1".parse().unwrap()], Action::ObsSourceVolume { source: ObsRef::Slot(1) });
        assert_eq!(b[&"btn.mute.8".parse().unwrap()], Action::ObsToggleSourceMute { source: ObsRef::Slot(8) });
        assert_eq!(b[&"btn.select.3".parse().unwrap()], Action::ObsSwitchScene { scene: ObsRef::Slot(3) });
        assert_eq!(b[&"transport.rec".parse().unwrap()], Action::ObsToggleRecord);
        assert_eq!(b[&"transport.play".parse().unwrap()], Action::ObsToggleStream);
    }

    #[test]
    fn default_config_has_three_profiles_on_f1_f2_f3() {
        let config = default_config();
        assert_eq!(config.fkey_of("voicemeeter"), Some("fkey.1".parse().unwrap()));
        assert_eq!(config.fkey_of("obs"), Some("fkey.2".parse().unwrap()));
        assert_eq!(config.fkey_of("ableton"), Some("fkey.3".parse().unwrap()));
    }

    #[test]
    fn continuous_actions_only_on_continuous_controls() {
        for layer in voicemeeter_banana().iter().chain(voicemeeter_potato().iter()).chain(obs().iter()) {
            for (control, action) in &layer.bindings {
                let continuous_control = matches!(control, ControlId::Fader(_) | ControlId::VPot(_) | ControlId::Jog);
                assert_eq!(continuous_control, action.is_continuous(), "{control} -> {action:?}");
            }
        }
    }
}
