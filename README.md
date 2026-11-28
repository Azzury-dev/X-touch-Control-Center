# X-Touch Control Center

Windows desktop app to configure and drive a **Behringer X-Touch** in **Mackie Control (MC)** mode with Voicemeeter, OBS and Ableton Live: the surface is drawn on screen, actions are assigned by drag and drop, and the hardware shows the state of the application it drives in real time.

Stack: Tauri v2 · Rust · React + TypeScript + Vite · Tailwind CSS · dnd-kit · lucide · midir · libloading · tungstenite.

> **Current state: v1.0.** X-Touch (detection, hotplug, full Mackie protocol), **Voicemeeter** (Standard / Banana / Potato), **OBS** (obs-websocket v5), **Ableton Live relay** (Mackie over loopMIDI), saved profiles and layers, profile switching from the F keys, LCD colors, JSON import and export, and a visual editor with live 3D rendering.

## Requirements

- Windows 10 or 11
- Rust (MSVC toolchain) + Visual Studio Build Tools (C++)
- Node.js 20.19+
- WebView2 (already present on Windows 11)
- Tauri CLI: nothing to install, the project's `@tauri-apps/cli` package provides `npm run tauri` (for `cargo tauri` instead: `cargo install tauri-cli --version "^2" --locked`)
- **Voicemeeter** (Standard, Banana or Potato) installed from vb-audio.com. The app finds `VoicemeeterRemote64.dll` on its own (registry, then `C:\Program Files (x86)\VB\Voicemeeter\`).
- **OBS 28 or newer** (obs-websocket v5 is built in) with its WebSocket server enabled: OBS → Tools → WebSocket Server Settings. The app speaks the protocol directly (not the `obws` crate, which requires OBS 30.2 or newer) and only uses calls available since obs-websocket 5.0.
- **loopMIDI** (Tobias Erichsen) for the Ableton relay: two virtual MIDI ports.

### Setting up the X-Touch

Power the X-Touch on while holding the **SELECT button of channel 1**, pick the **MC** (Mackie Control) mode and the **USB** interface, then confirm.

> Only this app should use the X-Touch. With Windows' legacy MIDI stack a port can only be opened by one application at a time: if Ableton, Voicemeeter (MacroButtons) or anything else already opened it, the app reports "X-Touch unavailable". With the **Windows MIDI Service** (recent Windows 11) several applications can open it together without an error, so disable the X-Touch in the MIDI settings of the other applications (for Live, see below), otherwise they react to your moves too.

## Running

```bash
npm install
npm run tauri dev
```

> If `cargo` is "not recognized" right after installing Rust, restart VS Code (or your terminal) completely: it kept the old PATH.

Tests:

```bash
cd src-tauri
cargo test                    # protocol, config, presets, rendering, curves, ...
cargo test -- --ignored       # plus loading the real Voicemeeter DLL (if installed)
```

## Usage

The interface: a **rail** on the left (Editor, Profiles, Connections, Diagnostics, Settings) and a **top bar** showing the active profile (clicking another profile activates it on the surface) and the state of the connections (a click opens the Connections page).

- **Editor**, in three columns:
  - **Library** (left, collapsible): every action, grouped per application (Voicemeeter, OBS, Windows, System, Profiles and layers), with a global search. Drag an action onto a control, or select a control and then click the action.
  - **The surface** in the middle: the real state of the X-Touch (motors, LEDs, LCDs, meters, main display). Bindings are colored per application, and the status bar at the bottom describes the control under the pointer.
  - **Inspector** (right): the selected control's action, its form (strip, bus, scene, macro, ...), the copy / paste / fill tools, what the control does in the other slots, and the channel's LCD.
  - At the top of the editor: the profile's **layers** (click to show one on the surface, double-click to rename, `+` to add), **Globals**, **Learn** and the **3D** view.
- **Profiles**: one card per profile — activate, edit, rename, pick its **F key** on the surface, duplicate, export to JSON, replace with a preset, delete. "New profile" (empty or from a preset) and "Import" at the top.
- **Global shortcuts** (the **Globals** button in the editor): active in every profile and taking priority over the layers — the F keys that switch profiles are among them. On the rendered surface they carry a purple chip.
- **Layers**: a profile can have several layers; BANK ◀ ▶ on the surface switches between them.
- **LCD colors**: click a display (or the channel's fader) → the "Display" section of the inspector: 8 colors (including "off"), one per channel and per layer, or the same one for all 8 displays. They are sent with the Behringer SysEx `72` (X-Touch firmware 1.22 and up).
- **Learn**: touch a control on the surface to select it in the editor.
- **Connections**: state and settings for the X-Touch, Voicemeeter, OBS (host, port, password), Ableton (loopMIDI ports) and Windows audio.
- **Continuous** actions (gain, pan, volume) go on faders, V-Pots and the jog wheel. **Toggle** actions (mute, solo, routing, layers, macros, ...) go on buttons and V-Pot pushes.
- **Copy / paste**: `Ctrl+C` / `Ctrl+V` on the selected control (or the inspector's buttons). "Copy the channel" / "Paste the channel" moves a whole strip (V-Pot, push, REC, SOLO, MUTE, SELECT, fader) and shifts the targets: channel 1 pasted onto channel 3 drives strip 3.
- **Fill all 8 channels**: drag an action while holding `Shift` (or use the inspector's "Fill all 8 channels" button) → the whole row is bound, one strip or OBS source per channel (for example "Mute In 1" dropped with Shift on MUTE 1 gives MUTE 1 to 8).
- **Diagnostics**: hardware tests (LEDs, motors, LCDs, main display, note scanner, demo), the MIDI log, and the list of ports.

The configuration is saved on every change to `%APPDATA%\com.xtouch-cc.desktop\config.json` (an unreadable file is set aside as `.bak`).

### Slots: modifier keys, long press, double press

The floating "Slot / Gesture" bar above the surface chooses what is being edited:

- **SHIFT, OPTION, CONTROL, ALT**: while the key is held on the surface, its slot replaces the layer's bindings (the key's LED lights up, its name appears on the main display, and the motors / LEDs / LCDs follow). A control with nothing bound in the slot keeps its usual action — in the editor those "inherited" actions are shown dimmed. Clicking SHIFT (or another modifier) in the rendered surface also opens its slot. These 4 keys are no longer assignable (in the Ableton profile they stay with Live).
- **Long press** (~0.6 s) and **double press** (< 0.3 s between the two presses): available on buttons and V-Pot pushes, and combinable with a modifier. A button that only has a single press always reacts instantly; if it also has a double press, the single press waits for the end of the 0.3 s window.
- **Critical actions** (OBS stream and recording, and any macro containing one): the button must be **held for ~1 s** (its LED blinks and the main display reads "HOLD"; releasing early cancels). This can be turned off in the settings. Placed on a double press, a critical action fires immediately (the gesture is already deliberate); on a long press, it still needs the 1 s hold.

### Macros and system actions

- **Macro** (the "System" section of the library, or the "Macro" type in the inspector): a sequence of actions run from a single press, with **delays** in between. Every toggle action is allowed (OBS scene, mute, routing, the Voicemeeter player, a keyboard shortcut, opening an application, switching profile, ...). A macro that switches profile carries on under the new one.
- **Open an application**: a program, shortcut, file, folder or web address ("Browse..."), with optional arguments.
- **Keyboard shortcut**: captured by pressing it (for example `ctrl+shift+m` to mute your mic in Discord) or picked from the media keys (play / pause, next track, volume, ...), then sent to Windows.
- **LEDs**: every bound button lights its LED.
  - Play / pause: lit while a player is playing (Spotify, a browser, ... through Windows' media controls).
  - Mute: lit when the Windows output is muted.
  - Open an application: lit as long as the application runs (an `.exe`, or a resolved `.lnk` shortcut).
  - Macro: lit while it runs.
  - Stateless actions (next / previous track, other shortcuts, 0 dB, ◀◀ ▶▶ ■ of the Voicemeeter player, a web address, ...): lit while the button is pressed.

### Volume of Windows applications

The "Windows" section of the library: volume and mute of the **default output** and of each **application** in the Windows volume mixer (Discord, Spotify, a browser, a game, ...), on a fader, a V-Pot or a button. Every audio session of an application (across every output) is set together, changes made in the Windows mixer are read back (~2 times per second), and the meters follow the application's level. A closed application keeps its binding (its display shows `--`) and is targeted by its executable name without `.exe`.

### Tray icon and starting with Windows

- Closing the window minimizes it to the **notification area**: the surface stays driven. Clicking the icon reopens it; right-clicking offers Open / Start with Windows / **Quit**.
- **Start with Windows** (the Settings page or the tray menu): the app starts when the session opens, straight into the tray. Turn it on from the installed build (under `npm run tauri dev` it is the development executable that would be registered).
- Launching the app while it is already running simply shows its window again (only one instance can open the X-Touch).

## Voicemeeter

- Automatic connection when Voicemeeter starts, reconnection if it is closed or restarted, and detection of the edition (including a change of edition).
- Changes made with the mouse inside Voicemeeter are read at ~30 Hz (`IsParametersDirty`), so the motors, LEDs and LCDs follow.
- Faders: a console-style curve (0 dB at 75 % of the travel, +12 dB at the top, −60 dB at the bottom).
- LCDs: the strip's label in Voicemeeter on the top line (or its default name), the value below (dB or pan). The main display shows the detected edition, then the value of the last control moved, which is handy for the master since it has no LCD.
- Meters: the real levels (inputs post-mute, bus outputs).
- The built-in player / recorder (Banana, Potato): play, stop, record, pause, rewind and fast forward. The PLAY / REC LEDs follow its state.
- No feedback loop: the motor of a fader being touched (or moved less than 300 ms ago) receives no command; the value is re-applied on release, and motor echoes are filtered out.

### Presets

**Voicemeeter Banana** (3 hardware inputs + 2 virtual ones, buses A1-A3, B1-B2)

| Control | Action |
|---|---|
| Faders 1-5 | Gain of strips 1-5 |
| REC 1-5 | Strip → A1 |
| SOLO 1-5 | Strip → A2 |
| MUTE 1-5 | Strip mute |
| SELECT 1-5 | Strip → B1 |
| V-Pot 1-5 | Strip pan |
| V-Pot push 1-8 | Set the channel's gain to 0 dB (the fader moves back on its own) |
| Fader 6 + MUTE 6 | Gain / mute of bus A1 |
| Fader 7 + MUTE 7 | Gain / mute of bus A2 |
| Fader 8 + MUTE 8 | Gain / mute of bus B1 |
| Master fader + SOLO 8 | Gain / mute of bus B2 |
| Transport ◀◀ ▶▶ ■ ▶ ● | Voicemeeter's player / recorder |

> Routing to B2 has no dedicated button left in this preset (the V-Pot push does the 0 dB reset), but the library offers it ("to B2") so you can place it wherever you like.

**Voicemeeter Potato** (5 hardware inputs + 3 virtual ones, buses A1-A5, B1-B3), with two layers:

- **Inputs**: the same logic as Banana across the 8 channels (faders 1-8, REC → A1, SOLO → A2, MUTE, SELECT → B1, V-Pot = pan, V-Pot push = 0 dB).
- **Buses**: faders 1-8 are the gain of buses A1-A5 and B1-B3, MUTE 1-8 their mute, and the V-Pot push resets to 0 dB.
- In both layers: the master drives bus A1, BANK ◀ ▶ switches to the previous / next layer (the assignment display shows which one), and the transport drives Voicemeeter's player.

## OBS

1. In OBS: Tools → WebSocket Server Settings → check "Enable WebSocket server" (port 4455 by default; "Show Connect Info" gives the password).
2. In the app: the **Connections** page → OBS card: host, port, password.
3. It reconnects automatically every 3 s if OBS is closed or restarted.

Scenes and sources are targeted **by position** (#1 is the first one in OBS's list, so the binding follows additions and renames) or **by name**. OBS faders use the same cubic curve as OBS itself (top = 0 dB). The meters are fed by OBS's levels, and the main display shows the active scene.

**OBS preset** (the profile created on F2 by default):

| Control | Action |
|---|---|
| Faders 1-8 | Volume of audio sources 1-8 |
| MUTE 1-8 | Mute of audio sources 1-8 |
| SELECT 1-8 | Scenes 1-8 (the LED marks the active scene) |
| REC (transport) | Start / stop the recording |
| PLAY (transport) | Start / stop the stream |

## Ableton Live (Mackie relay)

1. In **loopMIDI**, create two ports, for example "XTCC to Live" and "Live to XTCC".
2. In the app: the **Connections** page → Ableton card: "To Live" = "XTCC to Live", "From Live" = "Live to XTCC".
3. In **Live**: Preferences → Link, Tempo & MIDI → control surface **MackieControl**, Input = "XTCC to Live", Output = "Live to XTCC".
4. Still in Live, under **MIDI Ports**: turn off **Track**, **Sync** and **Remote** for both the input **and** the output of **X-Touch**, and **Track** for "XTCC to Live" (otherwise the Mackie buttons, which are notes, play sounds on the armed tracks).

> ⚠ With the **Windows MIDI Service** (recent Windows 11) several applications can open the X-Touch at the same time. If Live listens to it directly (step 4 forgotten), your moves play notes in Live even in the Voicemeeter and OBS profiles, and Live can drive its own LEDs / LCDs / motors alongside the app. Only this app should talk to the X-Touch; Live goes through the loopMIDI ports.

While the Ableton profile (F3 by default) is active, **everything** is relayed both ways, modifier keys included, except the global shortcuts (F1 / F2 / F3, ...) which stay intercepted to switch profiles. Live's messages are recorded even while another profile is active, so coming back to Ableton re-syncs the surface instantly. If Live has not sent anything yet, the app simulates BANK ▶ then BANK ◀ to make it resend everything (in that order we end up back on the starting bank in the common case, the first one).

## Architecture

```
src-tauri/src/
  lib.rs                 Tauri entry point (single instance, autostart, close to tray)
  tray.rs                notification area icon, start with Windows
  engine.rs              real-time thread (~100 Hz): X-Touch, Voicemeeter, active profile, publishing to the UI
  surface.rs             mirror of the surface: only sends changes, handles touch / echo, full resend on connect
  commands.rs            Tauri commands (config, profiles, layers, bindings, diagnostics)
  events.rs              events emitted to the frontend
  config/                ControlId ("fader.1", "btn.mute.3", ...), Action, profiles / layers, presets, JSON persistence
  profiles/              the ProfileRuntime trait: BindingRuntime (bindings -> actions -> surface rendering,
                         modifiers), AbletonRuntime (Mackie relay), gestures (long / double /
                         confirmation), shared actions and the macro queue, curves
  integrations/
    voicemeeter.rs       FFI to VoicemeeterRemote64.dll (libloading), state, levels
    obs.rs               hand-written obs-websocket v5 client (dedicated thread, tungstenite): connection,
                         authentication, requests and events by name -> OBS 28 through 31+
    ableton.rs           loopMIDI ports to and from Live, plus a shadow mirror of what Live displays
    winaudio.rs          volume of Windows applications and of the default output (Core Audio, COM)
    system.rs            opening an application (ShellExecute), keyboard shortcuts (SendInput)
  midi/device.rs         one watcher thread per device: hotplug every 2 s, sending messages
  mackie/                the Mackie protocol: notes / CCs, decoding, encoding, descriptions
src/
  App.tsx                layout (navigation rail, top bar, pages)
  shell/                 rail, top bar (profiles, connection statuses)
  editor/                the Editor page: library, inspector, action and macro forms, slots
  pages/                 Profiles, Connections, Diagnostics, Settings
  xtouch/                3D rendering of the surface (layout, styles, view with drop targets)
  components/            UI primitives (ui), toasts and dialogs, action colors / icons, hardware tests, MIDI log
  lib/                   api.ts (types + commands / events), actions.ts (catalog), mackie.ts
  hooks/useBackend.ts    real-time state (config, Voicemeeter, surface, activity)
```

Messages from the surface go straight from the MIDI callback to the engine thread, which calls Voicemeeter without going through the frontend: the fader-to-Voicemeeter latency stays on the order of a millisecond.

## Mackie Control protocol (summary)

| Element | Message |
|---|---|
| Faders 1-8 + master | Pitch Bend on channels 1-9 (`E0`-`E8`), 14-bit. Sending the same message back moves the motor |
| Fader touch | Note `0x68`-`0x70`, velocity 127 / 0. No motor feedback while the fader is touched |
| Buttons | Note On, velocity 127 / 0: REC `00`-`07`, SOLO `08`-`0F`, MUTE `10`-`17`, SELECT `18`-`1F`, V-Pot push `20`-`27`, F1-F8 `36`-`3D`, Bank ◀▶ `2E`/`2F`, Channel ◀▶ `30`/`31`, transport `5B`-`5F` |
| LEDs | Note On on the button's own note: `7F` lit, `00` off, `01` blinking |
| V-Pots | CC `10`-`17`, relative: `01`-`0F` clockwise, `41`-`4F` counter-clockwise |
| Rings | CC `30`-`37`, value `(mode << 4) \| position` (0-11), bit 6 = center LED |
| Meters | Channel Pressure `D0`, `(channel << 4) \| level` (0-12), to be refreshed at ~10 Hz |
| LCDs | SysEx `F0 00 00 66 14 12 <offset> <ASCII> F7`, top 0-55, bottom 56-111, 7 chars per channel |
| Main display | CC `40`-`49` = timecode (`40` is the rightmost digit), CC `4B`/`4A` = left/right assignment. A 6-bit code (`A`-`Z` = `01`-`1A`, digits = ASCII), bit 6 = dot |
| LEDs of the right-hand section | Same Note On messages: encoder assign `28`-`2D`, the row under the F keys `3E`-`45`, modify `46`-`49`, automation `4A`-`4F`, utility `50`-`53`, transport `54`-`5F`, navigation `2E`-`33` and `60`-`65`, the SMPTE/BEATS/RUDE SOLO indicators `71`-`73`. NAME/VALUE (`34`) and SMPTE/BEATS (`35`) have no LED (verified on the hardware) |
| LCD colors | SysEx `F0 00 00 66 14 72 <8 colors> F7` — **experimental**, not officially documented |

## Contributing

Issues and pull requests are welcome. A few conventions:

- `cargo test` (in `src-tauri`) and `npm run build` must pass; `cargo fmt` and `cargo clippy` keep the Rust side tidy.
- Code, comments and UI strings are in English.
- UI work follows the house rules in `src/index.css`: a single accent color, spacing in multiples of 4 px, click targets of at least 44 px, and text lines of 65 characters at most.
- Hardware behavior is easy to get wrong without the device: say in the pull request whether you could test on a real X-Touch, Voicemeeter, OBS or Live.

## Releases

Pushing a `v*` tag builds the Windows installer on GitHub Actions and opens a
draft release with it attached:

```bash
git tag v1.1.0
git push origin v1.1.0
```

The tag is the only place a version lives. `.github/workflows/release.yml`
writes it into `tauri.conf.json` before building, so it ends up on the
installer, in Windows' installed-programs list, and on the Settings page, which
reads it back at runtime. Nothing has to be bumped by hand.

Review the draft release, then publish it. The workflow can also be run manually
(Actions → Release → Run workflow): it builds the installer and attaches it to
the run without creating a release, which is a cheap way to check that a release
would build.

The installer is not code signed, so Windows SmartScreen warns on first run:
pick "More info", then "Run anyway".

## License

MIT — see [LICENSE](LICENSE).

Behringer, X-Touch, Voicemeeter, OBS and Ableton Live are trademarks of their respective owners. This project is not affiliated with any of them.
