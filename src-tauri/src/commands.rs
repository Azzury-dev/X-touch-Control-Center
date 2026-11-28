//! Tauri commands called by the frontend.
//!
//! The configuration commands change the [`ConfigStore`] (saved right away),
//! publish `config-changed`, then notify the engine.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_autostart::ManagerExt;

use crate::config::{
    AbletonSettings, Action, AppConfig, AppKind, ConfigStore, ControlId, Layer, Modifier, ObsSettings, Preset,
    Profile, Slot, UiSettings,
};
use crate::integrations::ableton::AbletonStatus;
use crate::integrations::obs::ObsStatus;
use crate::engine::{EngineHandle, EngineMsg, TestCommand};
use crate::events::{self, XTouchStatus};
use crate::integrations::voicemeeter::VmStatus;
use crate::integrations::winaudio::WinAudioStatus;
use crate::mackie::LcdColor;
use crate::midi::device::{self, MidiPorts};
use crate::surface::SurfaceSnapshot;

type Store<'a> = State<'a, Arc<ConfigStore>>;
type Engine<'a> = State<'a, EngineHandle>;

/// Applies a configuration change, publishes it and reloads the profile.
fn commit(
    app: &AppHandle,
    store: &ConfigStore,
    engine: &EngineHandle,
    change: impl FnOnce(&mut AppConfig) -> Result<(), String>,
) -> Result<AppConfig, String> {
    let config = store.update(change)?;
    let _ = app.emit(events::CONFIG_CHANGED, &config);
    engine.send(EngineMsg::ConfigChanged)?;
    Ok(config)
}

// --- State ---------------------------------------------------------------------

#[tauri::command]
pub fn get_xtouch_status(engine: Engine) -> XTouchStatus {
    engine.xtouch_status()
}

#[tauri::command]
pub fn get_vm_status(engine: Engine) -> VmStatus {
    engine.vm_status()
}

#[tauri::command]
pub fn get_win_audio_status(engine: Engine) -> WinAudioStatus {
    engine.win_audio_status()
}

#[tauri::command]
pub fn get_surface(engine: Engine) -> SurfaceSnapshot {
    engine.surface()
}

#[tauri::command]
pub fn get_config(store: Store) -> AppConfig {
    store.get()
}

#[tauri::command]
pub fn list_midi_ports() -> Result<MidiPorts, String> {
    device::list_ports()
}

// --- Profiles ------------------------------------------------------------------

#[tauri::command]
pub fn set_active_profile(app: AppHandle, store: Store, engine: Engine, id: String) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| c.set_active(&id))
}

#[tauri::command]
pub fn set_layer(engine: Engine, layer: usize) -> Result<(), String> {
    engine.send(EngineMsg::SetLayer(layer))
}

/// Adds a profile, gives it the first free F key and makes it active.
fn add_profile(c: &mut AppConfig, mut profile: Profile) {
    profile.id = c.unique_id(&profile.name);
    let id = profile.id.clone();
    c.profiles.push(profile);
    c.assign_fkey(&id);
    c.active_profile = id;
}

/// A new profile (empty, or from a preset which also sets its kind), made active.
#[tauri::command]
pub fn create_profile(
    app: AppHandle,
    store: Store,
    engine: Engine,
    name: String,
    preset: Option<Preset>,
    kind: Option<AppKind>,
) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| {
        let layers = preset.map(Preset::layers).unwrap_or_else(|| vec![Layer::new("Layer 1")]);
        let kind = preset.map(Preset::app).or(kind).unwrap_or(AppKind::Voicemeeter);
        add_profile(c, Profile { id: String::new(), name, app: kind, layers });
        Ok(())
    })
}

#[tauri::command]
pub fn duplicate_profile(app: AppHandle, store: Store, engine: Engine, id: String) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| {
        let mut copy = c.profile(&id).ok_or_else(|| format!("unknown profile: {id}"))?.clone();
        copy.name = format!("{} (copy)", copy.name);
        add_profile(c, copy);
        Ok(())
    })
}

/// Format of an exported profile file.
const PROFILE_FORMAT: &str = "xtouch-control-center/profile";

#[derive(Serialize, Deserialize)]
struct ProfileFile {
    format: String,
    version: u32,
    profile: Profile,
}

#[tauri::command]
pub fn export_profile(store: Store, id: String, path: String) -> Result<(), String> {
    let config = store.get();
    let profile = config.profile(&id).ok_or_else(|| format!("unknown profile: {id}"))?.clone();
    let file = ProfileFile { format: PROFILE_FORMAT.into(), version: config.version, profile };
    let json = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("cannot write {path}: {e}"))
}

/// Imports an exported profile (or a bare profile JSON) as the new active profile.
#[tauri::command]
pub fn import_profile(app: AppHandle, store: Store, engine: Engine, path: String) -> Result<AppConfig, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let profile = match serde_json::from_str::<ProfileFile>(&text) {
        Ok(file) if file.format == PROFILE_FORMAT => file.profile,
        _ => serde_json::from_str::<Profile>(&text).map_err(|e| format!("this file is not an X-Touch Control Center profile ({e})"))?,
    };
    commit(&app, &store, &engine, |c| {
        add_profile(c, profile);
        Ok(())
    })
}

#[tauri::command]
pub fn delete_profile(app: AppHandle, store: Store, engine: Engine, id: String) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| {
        if c.profiles.len() <= 1 {
            return Err("the last profile cannot be deleted".into());
        }
        c.profiles.retain(|p| p.id != id);
        Ok(())
    })
}

#[tauri::command]
pub fn rename_profile(app: AppHandle, store: Store, engine: Engine, id: String, name: String) -> Result<AppConfig, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("the name cannot be empty".into());
    }
    commit(&app, &store, &engine, |c| {
        c.profile_mut(&id)?.name = name;
        Ok(())
    })
}

/// Replaces a profile's layers with a preset's (and adopts its kind).
#[tauri::command]
pub fn load_preset(app: AppHandle, store: Store, engine: Engine, id: String, preset: Preset) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| {
        let profile = c.profile_mut(&id)?;
        profile.layers = preset.layers();
        profile.app = preset.app();
        Ok(())
    })
}

// --- OBS / Ableton connections -------------------------------------------------

#[tauri::command]
pub fn get_obs_status(engine: Engine) -> ObsStatus {
    engine.obs_status()
}

#[tauri::command]
pub fn get_ableton_status(engine: Engine) -> AbletonStatus {
    engine.ableton_status()
}

#[tauri::command]
pub fn set_obs_settings(app: AppHandle, store: Store, engine: Engine, settings: ObsSettings) -> Result<AppConfig, String> {
    if settings.host.trim().is_empty() {
        return Err("the OBS host is empty".into());
    }
    commit(&app, &store, &engine, |c| {
        c.obs = ObsSettings { host: settings.host.trim().to_string(), ..settings };
        Ok(())
    })
}

#[tauri::command]
pub fn set_ableton_settings(
    app: AppHandle,
    store: Store,
    engine: Engine,
    settings: AbletonSettings,
) -> Result<AppConfig, String> {
    if settings.is_configured() && settings.to_live == settings.from_live {
        return Err("pick two different ports, one for each direction".into());
    }
    commit(&app, &store, &engine, |c| {
        c.ableton = settings;
        Ok(())
    })
}

// --- Layers and bindings -------------------------------------------------------

#[tauri::command]
pub fn add_layer(app: AppHandle, store: Store, engine: Engine, id: String) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| {
        let profile = c.profile_mut(&id)?;
        let name = format!("Layer {}", profile.layers.len() + 1);
        profile.layers.push(Layer::new(name));
        Ok(())
    })
}

#[tauri::command]
pub fn remove_layer(app: AppHandle, store: Store, engine: Engine, id: String, layer: usize) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| {
        let profile = c.profile_mut(&id)?;
        if profile.layers.len() <= 1 {
            return Err("a profile keeps at least one layer".into());
        }
        if layer >= profile.layers.len() {
            return Err("unknown layer".into());
        }
        profile.layers.remove(layer);
        Ok(())
    })
}

#[tauri::command]
pub fn rename_layer(
    app: AppHandle,
    store: Store,
    engine: Engine,
    id: String,
    layer: usize,
    name: String,
) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| {
        let layer = c.profile_mut(&id)?.layers.get_mut(layer).ok_or("unknown layer")?;
        layer.name = name.trim().to_string();
        Ok(())
    })
}

/// An assignable control: anything but the modifier keys.
fn bindable(control: &str) -> Result<ControlId, String> {
    let control: ControlId = control.parse()?;
    match Modifier::of_control(control) {
        Some(_) => Err("SHIFT, OPTION, CONTROL and ALT are used as modifier keys".into()),
        None => Ok(control),
    }
}

/// Assigns, or clears on `None` / `Action::None`.
fn put(bindings: &mut BTreeMap<ControlId, Action>, control: ControlId, action: Option<Action>) {
    match action {
        Some(action) if action != Action::None => {
            bindings.insert(control, action);
        }
        _ => {
            bindings.remove(&control);
        }
    }
}

/// Assigns `action` to `control` in one slot of the layer (`slot` is `""` for a
/// single press with no modifier, or `"shift"`, `"long"`, `"alt+double"`, ...), or
/// clears the binding on `None` / `Action::None`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn set_binding(
    app: AppHandle,
    store: Store,
    engine: Engine,
    id: String,
    layer: usize,
    slot: Option<String>,
    control: String,
    action: Option<Action>,
) -> Result<AppConfig, String> {
    let control = bindable(&control)?;
    let slot: Slot = slot.as_deref().unwrap_or_default().parse()?;
    commit(&app, &store, &engine, |c| {
        let layer = c.profile_mut(&id)?.layers.get_mut(layer).ok_or("unknown layer")?;
        put(layer.slot_mut(slot), control, action);
        layer.slots.retain(|_, bindings| !bindings.is_empty());
        Ok(())
    })
}

/// One binding of a batch (paste, "fill the row").
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingEdit {
    control: String,
    #[serde(default)]
    slot: String,
    action: Option<Action>,
}

/// Several bindings at once (a single save, a single reload).
/// Without `id` these are the global shortcuts (base slot only).
#[tauri::command]
pub fn set_bindings(
    app: AppHandle,
    store: Store,
    engine: Engine,
    id: Option<String>,
    layer: usize,
    edits: Vec<BindingEdit>,
) -> Result<AppConfig, String> {
    let edits = edits
        .into_iter()
        .map(|e| Ok((bindable(&e.control)?, e.slot.parse::<Slot>()?, e.action)))
        .collect::<Result<Vec<_>, String>>()?;
    commit(&app, &store, &engine, |c| {
        match &id {
            None => {
                for (control, slot, action) in edits {
                    if slot != Slot::BASE {
                        return Err("global shortcuts have no slots".into());
                    }
                    put(&mut c.global_bindings, control, action);
                }
            }
            Some(id) => {
                let layer = c.profile_mut(id)?.layers.get_mut(layer).ok_or("unknown layer")?;
                for (control, slot, action) in edits {
                    put(layer.slot_mut(slot), control, action);
                }
                layer.slots.retain(|_, bindings| !bindings.is_empty());
            }
        }
        Ok(())
    })
}

/// A global shortcut (every profile): assign or clear.
#[tauri::command]
pub fn set_global_binding(
    app: AppHandle,
    store: Store,
    engine: Engine,
    control: String,
    action: Option<Action>,
) -> Result<AppConfig, String> {
    let control = bindable(&control)?;
    commit(&app, &store, &engine, |c| {
        put(&mut c.global_bindings, control, action);
        Ok(())
    })
}

/// Text forced on an LCD's top line (empty means automatic).
#[tauri::command]
pub fn set_lcd_label(
    app: AppHandle,
    store: Store,
    engine: Engine,
    id: String,
    layer: usize,
    channel: u8,
    text: String,
) -> Result<AppConfig, String> {
    if !(1..=8).contains(&channel) {
        return Err("channel must be 1 to 8".into());
    }
    commit(&app, &store, &engine, |c| {
        let labels = &mut c.profile_mut(&id)?.layers.get_mut(layer).ok_or("unknown layer")?.lcd_labels;
        let text = text.trim();
        if text.is_empty() {
            labels.remove(&channel);
        } else {
            labels.insert(channel, text.to_string());
        }
        Ok(())
    })
}

/// Color of a layer's LCDs for `channels` (1-8); white is the default color.
#[tauri::command]
pub fn set_lcd_color(
    app: AppHandle,
    store: Store,
    engine: Engine,
    id: String,
    layer: usize,
    channels: Vec<u8>,
    color: LcdColor,
) -> Result<AppConfig, String> {
    if channels.iter().any(|ch| !(1..=8).contains(ch)) {
        return Err("channel must be 1 to 8".into());
    }
    commit(&app, &store, &engine, |c| {
        let colors = &mut c.profile_mut(&id)?.layers.get_mut(layer).ok_or("unknown layer")?.lcd_colors;
        for channel in channels {
            if color == LcdColor::default() {
                colors.remove(&channel);
            } else {
                colors.insert(channel, color);
            }
        }
        Ok(())
    })
}

// --- Application settings ------------------------------------------------------

#[tauri::command]
pub fn set_ui_settings(app: AppHandle, store: Store, engine: Engine, settings: UiSettings) -> Result<AppConfig, String> {
    commit(&app, &store, &engine, |c| {
        c.ui = settings;
        Ok(())
    })
}

/// Autostart when the Windows session opens (minimized to the tray).
#[tauri::command]
pub fn get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    crate::tray::set_autostart(&app, enabled)
}

// --- Diagnostics ---------------------------------------------------------------

#[tauri::command]
pub fn send_test(engine: Engine, cmd: TestCommand) -> Result<(), String> {
    engine.send(EngineMsg::Test(cmd))
}

#[tauri::command]
pub fn reset_surface(engine: Engine) -> Result<(), String> {
    engine.send(EngineMsg::ResetSurface)
}

#[tauri::command]
pub fn run_demo(engine: Engine) -> Result<(), String> {
    engine.run_demo()
}
