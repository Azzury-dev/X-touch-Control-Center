//! Mirror of the X-Touch: what is (or should be) shown on the surface.
//!
//! - Every setter compares against the mirror and only sends what changed.
//! - While the surface is disconnected the mirror is still updated, with nothing
//!   sent; everything is then pushed at once on (re)connection.
//! - Faders never get a motor command while one is touched (or was just moved);
//!   the target is stored and applied on release.
//!   In MC mode the X-Touch pulls a released fader back to the **last position it
//!   received from the computer**, so the final position must always be sent on
//!   release - hence tracking what was sent separately (`sent`).
//! - The mirror also feeds the frontend's live preview ([`SurfaceSnapshot`]).

use std::time::{Duration, Instant};

use serde::Serialize;

use crate::events::{LogBuffer, LogDir};
use crate::mackie::encode::{self, LCD_LINE_LEN, LCD_STRIP_WIDTH};
use crate::mackie::{describe, ids, LcdColor, LcdLine, LedState, RingMode};
use crate::midi::device::MidiOut;

const FADERS: usize = ids::NUM_FADERS as usize;
const STRIPS: usize = ids::NUM_STRIPS as usize;
/// 10 timecode digits + 2 assignment digits (index is CC - 0x40).
const SEGMENTS: usize = 12;

/// How long the motor stays idle after a move by hand (this also covers surfaces
/// whose touch sensor is disabled).
const HAND_HOLD: Duration = Duration::from_millis(300);
/// A fader message received right after a motor command, with the fader untouched
/// and a nearby value, is a motor echo and is ignored.
const ECHO_WINDOW: Duration = Duration::from_millis(300);
const ECHO_TOLERANCE: u16 = 160;
/// Difference (out of 16383) below which the motor stays put: the faders really
/// resolve about 10 bits, and Voicemeeter rounds the gains it reports back.
const MOTOR_DEADBAND: u16 = 16;

pub struct Surface {
    out: MidiOut,
    connected: bool,
    /// Displayed position: the motor's, or the hand's during a move.
    faders: [u16; FADERS],
    /// Last position sent to the surface (the one it pulls the fader back to on release).
    sent: [Option<u16>; FADERS],
    /// Target received from the application while the hand was on the fader.
    pending: [Option<u16>; FADERS],
    touched: [bool; FADERS],
    last_hand: [Option<Instant>; FADERS],
    last_motor: [Option<Instant>; FADERS],
    leds: [LedState; 128],
    rings: [u8; STRIPS],
    lcd: [[u8; LCD_LINE_LEN]; 2],
    /// Color of the 8 LCDs (`LcdColor` codes).
    lcd_colors: [u8; STRIPS],
    meters: [u8; STRIPS],
    segments: [u8; SEGMENTS],
    /// Relaying a Mackie host (Live): the host owns the motors and echoes, and this
    /// surface only follows (no echo filter, nothing re-sent on release).
    host_mode: bool,
    changed: bool,
    pub log: LogBuffer,
}

/// Surface state for the frontend's preview.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceSnapshot {
    pub connected: bool,
    pub faders: [u16; FADERS],
    pub touched: [bool; FADERS],
    /// 128 notes: 0 off, 1 on, 2 blinking.
    pub leds: Vec<u8>,
    /// Raw ring values (see `encode::vpot_ring`).
    pub rings: [u8; STRIPS],
    pub lcd: [String; 2],
    /// Color of the 8 LCDs: 0 black ... 7 white (see `LcdColor`).
    pub lcd_colors: [u8; STRIPS],
    pub meters: [u8; STRIPS],
    /// Seven-segment display, one character per digit, followed by `.` when the dot is lit.
    pub assignment: String,
    pub timecode: String,
    pub profile_id: String,
    pub layer: usize,
}

impl Surface {
    pub fn new(out: MidiOut) -> Self {
        Surface {
            out,
            connected: false,
            faders: [0; FADERS],
            sent: [None; FADERS],
            pending: [None; FADERS],
            touched: [false; FADERS],
            last_hand: [None; FADERS],
            last_motor: [None; FADERS],
            leds: [LedState::Off; 128],
            rings: [0; STRIPS],
            lcd: [[b' '; LCD_LINE_LEN]; 2],
            lcd_colors: [LcdColor::default().code(); STRIPS],
            meters: [0; STRIPS],
            segments: [encode::seven_segment(' ', false); SEGMENTS],
            host_mode: false,
            changed: true,
            log: LogBuffer::new(),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Relay profile (Ableton): the faders belong to the host.
    pub fn set_host_mode(&mut self, on: bool) {
        if self.host_mode != on {
            self.host_mode = on;
            self.pending = [None; FADERS];
            self.last_hand = [None; FADERS];
        }
    }

    /// On connect the whole mirror is pushed again; on disconnect nothing is sent.
    pub fn set_connected(&mut self, connected: bool) {
        self.connected = connected;
        self.touched = [false; FADERS];
        self.pending = [None; FADERS];
        self.last_hand = [None; FADERS];
        self.sent = [None; FADERS];
        self.changed = true;
        if connected {
            self.flush_all();
        }
    }

    /// Waits for the queued messages to leave (used when the app closes).
    pub fn flush_output(&self, timeout: Duration) -> bool {
        self.out.flush(timeout)
    }

    /// `true` when a snapshot should be sent to the frontend (and clears the flag).
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn mark_changed(&mut self) {
        self.changed = true;
    }

    fn send(&mut self, bytes: &[u8], log: bool) {
        if !self.connected {
            return;
        }
        if log {
            self.log.push(LogDir::Out, describe::hex(bytes), describe::describe_out(bytes));
        }
        self.out.send(bytes.to_vec());
    }

    // --- Inputs -------------------------------------------------------------------

    /// Updates fader touch and position. `false` means a motor echo to ignore.
    pub fn on_input(&mut self, event: &crate::mackie::MackieEvent) -> bool {
        use crate::mackie::MackieEvent;
        let now = Instant::now();
        match *event {
            MackieEvent::FaderTouch { index, touched } => {
                let i = index as usize;
                if i < FADERS {
                    self.touched[i] = touched;
                    self.changed = true;
                    if touched {
                        self.last_hand[i] = Some(now);
                    } else if self.host_mode {
                        // The host already sent the position it wants: the surface goes there on its own.
                        self.last_hand[i] = None;
                        if let Some(value) = self.sent[i] {
                            self.faders[i] = value;
                        }
                    } else {
                        // Released: send the final position right away, otherwise the
                        // surface pulls the fader back to the previous one.
                        self.last_hand[i] = None;
                        self.release(i);
                    }
                }
                true
            }
            MackieEvent::Fader { index, value } => {
                let i = index as usize;
                if i >= FADERS {
                    return true;
                }
                let echo = !self.host_mode
                    && !self.touched[i]
                    && self.last_motor[i].is_some_and(|t| now.duration_since(t) < ECHO_WINDOW)
                    && self.faders[i].abs_diff(value) < ECHO_TOLERANCE;
                if echo {
                    return false;
                }
                self.faders[i] = value;
                self.last_hand[i] = Some(now);
                self.changed = true;
                true
            }
            _ => true,
        }
    }

    fn hand_active(&self, i: usize, now: Instant) -> bool {
        self.touched[i] || self.last_hand[i].is_some_and(|t| now.duration_since(t) < HAND_HOLD)
    }

    /// On a surface without a touch sensor, a fader left alone for `HAND_HOLD` is
    /// treated as released.
    pub fn tick(&mut self) {
        if self.host_mode {
            return;
        }
        let now = Instant::now();
        for i in 0..FADERS {
            let idle = self.last_hand[i].is_some_and(|t| now.duration_since(t) >= HAND_HOLD);
            if !self.touched[i] && idle {
                self.last_hand[i] = None;
                self.release(i);
            }
        }
    }

    /// End of a move by hand: the surface gets the final position - the
    /// application's target if it gave one, otherwise where the hand left it.
    fn release(&mut self, i: usize) {
        let target = self.pending[i].take().unwrap_or(self.faders[i]);
        if self.faders[i] != target {
            self.faders[i] = target;
            self.changed = true;
        }
        self.motor(i, target);
    }

    // --- Outputs ------------------------------------------------------------------

    pub fn set_fader(&mut self, index: u8, value: u16) {
        let i = index as usize;
        if i >= FADERS {
            return;
        }
        let value = value.min(encode::FADER_MAX);
        if self.hand_active(i, Instant::now()) {
            // In relay mode the host sends the position itself: nothing to store.
            if !self.host_mode {
                self.pending[i] = Some(value);
            }
            return;
        }
        self.pending[i] = None;
        if self.faders[i] != value {
            self.faders[i] = value;
            self.changed = true;
        }
        self.motor(i, value);
    }

    /// Motor command, unless the surface already sits at that position (within rounding).
    fn motor(&mut self, i: usize, value: u16) {
        if !self.connected || self.sent[i].is_some_and(|s| s.abs_diff(value) <= MOTOR_DEADBAND) {
            return;
        }
        self.sent[i] = Some(value);
        self.last_motor[i] = Some(Instant::now());
        self.send(&encode::fader(i as u8, value), true);
    }

    pub fn set_led(&mut self, note: u8, state: LedState) {
        let Some(slot) = self.leds.get_mut(note as usize) else {
            return;
        };
        if *slot == state {
            return;
        }
        *slot = state;
        self.changed = true;
        self.send(&encode::led(note, state), true);
    }

    pub fn set_ring(&mut self, index: u8, mode: RingMode, position: u8, center: bool) {
        let msg = encode::vpot_ring(index, mode, position, center);
        let i = (msg[1] - ids::CC_VPOT_RING_BASE) as usize;
        if self.rings[i] == msg[2] {
            return;
        }
        self.rings[i] = msg[2];
        self.changed = true;
        self.send(&msg, true);
    }

    /// Text of one channel (7 characters) on one line.
    pub fn set_lcd(&mut self, channel: u8, line: LcdLine, text: &str) {
        let ch = (channel as usize).min(STRIPS - 1);
        let bytes = encode::fit(text, LCD_STRIP_WIDTH);
        let row = &mut self.lcd[line_index(line)][ch * LCD_STRIP_WIDTH..(ch + 1) * LCD_STRIP_WIDTH];
        if row == bytes.as_slice() {
            return;
        }
        row.copy_from_slice(&bytes);
        self.changed = true;
        self.send(&encode::lcd_strip(ch as u8, line, text), true);
    }

    pub fn set_lcd_line(&mut self, line: LcdLine, text: &str) {
        let bytes = encode::fit(text, LCD_LINE_LEN);
        let row = &mut self.lcd[line_index(line)];
        if row.as_slice() == bytes.as_slice() {
            return;
        }
        row.copy_from_slice(&bytes);
        self.changed = true;
        self.send(&encode::lcd_line(line, text), true);
    }

    /// Colors of the 8 LCDs (a single SysEx for all 8).
    pub fn set_lcd_colors(&mut self, colors: [u8; STRIPS]) {
        let colors = colors.map(|c| c & 0x07);
        if self.lcd_colors == colors {
            return;
        }
        self.lcd_colors = colors;
        self.changed = true;
        self.send(&encode::lcd_colors(colors), true);
    }

    /// A meter: re-sent as long as it is > 0 (the surface decays it by itself), plus
    /// once more at 0. Never logged, it would flood the log.
    pub fn set_meter(&mut self, channel: u8, level: u8) {
        let ch = (channel as usize).min(STRIPS - 1);
        let level = level.min(encode::METER_MAX);
        let previous = std::mem::replace(&mut self.meters[ch], level);
        if previous != level {
            self.changed = true;
        }
        if level > 0 || previous > 0 {
            self.send(&encode::meter(ch as u8, level), false);
        }
    }

    pub fn set_timecode(&mut self, text: &str, log: bool) {
        let msgs = encode::timecode_display(text);
        self.write_segments(&msgs, log.then(|| format!("Timecode \"{text}\"")));
    }

    pub fn set_assignment(&mut self, text: &str, log: bool) {
        let msgs = encode::assignment_display(text);
        self.write_segments(&msgs, log.then(|| format!("Assignment \"{text}\"")));
    }

    /// Only sends the digits that changed; a single log entry for the batch.
    fn write_segments(&mut self, msgs: &[[u8; 3]], desc: Option<String>) {
        let segments = &mut self.segments;
        let changed: Vec<[u8; 3]> = msgs
            .iter()
            .copied()
            .filter(|msg| {
                let slot = &mut segments[usize::from(msg[1] - ids::CC_TIMECODE_BASE)];
                let differs = *slot != msg[2];
                *slot = msg[2];
                differs
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        self.changed = true;
        if !self.connected {
            return;
        }
        if let Some(desc) = desc {
            let raw = changed.iter().map(|m| describe::hex(m)).collect::<Vec<_>>().join(" · ");
            self.log.push(LogDir::Out, raw, format!("{desc} ({} digit(s) changed)", changed.len()));
        }
        for msg in changed {
            self.out.send(msg.to_vec());
        }
    }

    /// A raw message (tests), not tracked by the mirror.
    pub fn send_raw(&mut self, bytes: &[u8]) {
        self.send(bytes, true);
    }

    /// A message relayed as is, without logging or mirroring (Mackie handshake).
    pub fn forward(&mut self, bytes: &[u8]) {
        self.send(bytes, false);
    }

    /// A message from a Mackie host (Ableton): applied to the mirror, then relayed as
    /// is to the surface (unlogged: Live's meters stream continuously).
    pub fn apply_host(&mut self, bytes: &[u8]) {
        match bytes {
            // LEDs: Note On (velocity 0 off, 1 blinking) or Note Off.
            [status @ (0x80 | 0x90), note, velocity] => {
                let state = match (status, velocity) {
                    (0x80, _) | (_, 0x00) => LedState::Off,
                    (_, 0x01) => LedState::Blink,
                    _ => LedState::On,
                };
                if let Some(slot) = self.leds.get_mut(usize::from(*note)) {
                    self.changed |= *slot != state;
                    *slot = state;
                }
            }
            [status @ 0xE0..=0xE8, lsb, msb] => {
                let i = usize::from(status & 0x0F);
                let value = u16::from(*lsb) | (u16::from(*msb) << 7);
                // During a move by hand, the preview keeps the real position.
                if !self.touched[i] {
                    self.faders[i] = value;
                }
                self.sent[i] = Some(value);
                self.last_motor[i] = Some(Instant::now());
                self.changed = true;
            }
            [0xB0, cc @ 0x30..=0x37, value] => {
                self.rings[usize::from(cc - ids::CC_VPOT_RING_BASE)] = *value;
                self.changed = true;
            }
            [0xB0, cc @ 0x40..=0x4B, value] => {
                self.segments[usize::from(cc - ids::CC_TIMECODE_BASE)] = *value;
                self.changed = true;
            }
            [0xD0, value] => {
                let (ch, level) = (usize::from(value >> 4), value & 0x0F);
                if ch < STRIPS && level <= encode::METER_MAX {
                    self.meters[ch] = level;
                    self.changed = true;
                }
            }
            [0xF0, 0x00, 0x00, 0x66, 0x14, encode::SYSEX_CMD_LCD, offset, text @ .., 0xF7] => {
                for (k, &c) in text.iter().enumerate() {
                    let pos = usize::from(*offset) + k;
                    if pos >= 2 * LCD_LINE_LEN {
                        break;
                    }
                    self.lcd[pos / LCD_LINE_LEN][pos % LCD_LINE_LEN] = c;
                }
                self.changed = true;
            }
            [0xF0, 0x00, 0x00, 0x66, 0x14, encode::SYSEX_CMD_LCD_COLORS, colors @ .., 0xF7] => {
                for (slot, c) in self.lcd_colors.iter_mut().zip(colors) {
                    *slot = c & 0x07;
                }
                self.changed = true;
            }
            _ => {}
        }
        if self.connected {
            self.out.send(bytes.to_vec());
        }
    }

    /// Re-syncs the surface onto another mirror (the Ableton profile: what Live
    /// shows), sending only the differences. `skip_led` marks LEDs driven elsewhere
    /// (global shortcuts); pass `with_lcd` as false to keep a message on screen.
    pub fn copy_from(&mut self, other: &Surface, skip_led: impl Fn(u8) -> bool, with_lcd: bool) {
        for note in ids::led_notes().filter(|n| !skip_led(*n)) {
            self.set_led(note, other.leds[usize::from(note)]);
        }
        for i in 0..STRIPS {
            if self.rings[i] != other.rings[i] {
                self.rings[i] = other.rings[i];
                self.changed = true;
                self.send(&[0xB0, ids::CC_VPOT_RING_BASE + i as u8, other.rings[i]], false);
            }
        }
        if with_lcd {
            for (line, row) in [LcdLine::Top, LcdLine::Bottom].into_iter().zip(&other.lcd) {
                for ch in 0..STRIPS {
                    let text = String::from_utf8_lossy(&row[ch * LCD_STRIP_WIDTH..(ch + 1) * LCD_STRIP_WIDTH]).into_owned();
                    self.set_lcd(ch as u8, line, &text);
                }
            }
        }
        self.set_lcd_colors(other.lcd_colors);
        let segments: Vec<[u8; 3]> = other
            .segments
            .iter()
            .enumerate()
            .map(|(i, code)| [0xB0, ids::CC_TIMECODE_BASE + i as u8, *code])
            .collect();
        self.write_segments(&segments, None);
        for i in 0..FADERS {
            self.set_fader(i as u8, other.faders[i]);
        }
    }

    /// Every LED at once (tests).
    pub fn set_all_leds(&mut self, state: LedState) {
        let mut count = 0;
        for note in ids::led_notes() {
            self.leds[note as usize] = state;
            if self.connected {
                self.out.send(encode::led(note, state).to_vec());
            }
            count += 1;
        }
        self.changed = true;
        let verb = match state {
            LedState::Off => "off",
            LedState::On => "on",
            LedState::Blink => "blinking",
        };
        if self.connected {
            self.log.push(LogDir::Out, String::new(), format!("All {count} LEDs {verb}"));
        }
    }

    /// Everything off and cleared; untouched faders go down when asked.
    pub fn reset(&mut self, move_faders: bool) {
        self.leds = [LedState::Off; 128];
        self.rings = [0; STRIPS];
        self.meters = [0; STRIPS];
        self.lcd = [[b' '; LCD_LINE_LEN]; 2];
        self.lcd_colors = [LcdColor::default().code(); STRIPS];
        self.segments = [encode::seven_segment(' ', false); SEGMENTS];
        if move_faders {
            for i in 0..FADERS {
                if !self.touched[i] {
                    self.faders[i] = 0;
                }
            }
        }
        self.changed = true;
        self.flush_all();
    }

    /// Pushes the whole mirror to the surface (on connect, on reset).
    fn flush_all(&mut self) {
        if !self.connected {
            return;
        }
        let out = &self.out;
        for note in ids::led_notes() {
            out.send(encode::led(note, self.leds[note as usize]).to_vec());
        }
        for i in 0..STRIPS as u8 {
            out.send(vec![0xB0, ids::CC_VPOT_RING_BASE + i, self.rings[i as usize]]);
            out.send(encode::meter_clear_overload(i).to_vec());
            out.send(encode::meter(i, self.meters[i as usize]).to_vec());
        }
        for (line, row) in [LcdLine::Top, LcdLine::Bottom].into_iter().zip(&self.lcd) {
            out.send(encode::lcd_line(line, &String::from_utf8_lossy(row)));
        }
        out.send(encode::lcd_colors(self.lcd_colors));
        for (i, code) in self.segments.iter().enumerate() {
            out.send(vec![0xB0, ids::CC_TIMECODE_BASE + i as u8, *code]);
        }
        let now = Instant::now();
        for i in 0..FADERS {
            if !self.touched[i] {
                self.sent[i] = Some(self.faders[i]);
                self.last_motor[i] = Some(now);
                out.send(encode::fader(i as u8, self.faders[i]).to_vec());
            }
        }
        self.log.push(LogDir::Info, String::new(), "Surface fully resynchronized".into());
    }

    pub fn snapshot(&self, profile_id: &str, layer: usize) -> SurfaceSnapshot {
        let digits = |codes: &[u8]| -> String {
            codes
                .iter()
                .map(|&c| {
                    let ch = encode::seven_segment_to_char(c);
                    if c & encode::SEVEN_SEGMENT_DOT != 0 {
                        format!("{ch}.")
                    } else {
                        ch.to_string()
                    }
                })
                .collect()
        };
        // segments[0..10] are CC 0x40 (right) ... 0x49 (left); [10] is 0x4A (right), [11] is 0x4B (left).
        let timecode: Vec<u8> = self.segments[..10].iter().rev().copied().collect();
        let assignment = [self.segments[11], self.segments[10]];
        SurfaceSnapshot {
            connected: self.connected,
            faders: self.faders,
            touched: self.touched,
            leds: self
                .leds
                .iter()
                .map(|s| match s {
                    LedState::Off => 0,
                    LedState::On => 1,
                    LedState::Blink => 2,
                })
                .collect(),
            rings: self.rings,
            lcd: [
                String::from_utf8_lossy(&self.lcd[0]).into_owned(),
                String::from_utf8_lossy(&self.lcd[1]).into_owned(),
            ],
            lcd_colors: self.lcd_colors,
            meters: self.meters,
            assignment: digits(&assignment),
            timecode: digits(&timecode),
            profile_id: profile_id.to_string(),
            layer,
        }
    }
}

fn line_index(line: LcdLine) -> usize {
    match line {
        LcdLine::Top => 0,
        LcdLine::Bottom => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mackie::MackieEvent;
    use crate::midi::device::MidiOut;

    fn surface() -> Surface {
        Surface::new(MidiOut::detached())
    }

    #[test]
    fn mirror_updates_while_disconnected() {
        let mut s = surface();
        s.set_led(0x10, LedState::On);
        s.set_lcd(2, LcdLine::Top, "Mic");
        s.set_timecode("12.5", false);
        let snap = s.snapshot("p", 0);
        assert_eq!(snap.leds[0x10], 1);
        assert_eq!(&snap.lcd[0][14..21], "Mic    ");
        assert!(snap.timecode.starts_with("12.5"));
        assert_eq!(snap.assignment, "  ");
    }

    fn connected() -> Surface {
        let mut s = surface();
        s.set_connected(true);
        s
    }

    #[test]
    fn touched_fader_defers_motor_until_release() {
        let mut s = connected();
        s.on_input(&MackieEvent::FaderTouch { index: 0, touched: true });
        s.set_fader(0, 9000);
        assert_eq!(s.sent[0], Some(0), "no motor under the finger");
        assert_eq!(s.pending[0], Some(9000));

        s.on_input(&MackieEvent::FaderTouch { index: 0, touched: false });
        assert_eq!(s.faders[0], 9000);
        assert_eq!(s.sent[0], Some(9000), "target sent as soon as it is released");
        assert_eq!(s.pending[0], None);
    }

    /// The "fader snaps back" case: the hand moves the fader to 12000 and the
    /// application confirms that same value during the move. On release the surface
    /// has never been told 12000, so it has to be sent.
    #[test]
    fn release_echoes_final_position_even_if_mirror_already_has_it() {
        let mut s = connected();
        s.set_fader(2, 4000);
        s.on_input(&MackieEvent::FaderTouch { index: 2, touched: true });
        s.on_input(&MackieEvent::Fader { index: 2, value: 12000 });
        s.set_fader(2, 12000);
        assert_eq!(s.sent[2], Some(4000));
        s.on_input(&MackieEvent::FaderTouch { index: 2, touched: false });
        assert_eq!(s.sent[2], Some(12000));
    }

    #[test]
    fn unbound_fader_keeps_hand_position_on_release() {
        let mut s = connected();
        s.on_input(&MackieEvent::FaderTouch { index: 4, touched: true });
        s.on_input(&MackieEvent::Fader { index: 4, value: 7000 });
        s.on_input(&MackieEvent::FaderTouch { index: 4, touched: false });
        assert_eq!(s.sent[4], Some(7000));
    }

    #[test]
    fn without_touch_sensor_release_happens_after_idle() {
        let mut s = connected();
        s.on_input(&MackieEvent::Fader { index: 3, value: 6000 });
        s.tick();
        assert_eq!(s.sent[3], Some(0), "still moving");
        s.last_hand[3] = Some(Instant::now() - HAND_HOLD * 2);
        s.tick();
        assert_eq!(s.sent[3], Some(6000));
        assert_eq!(s.last_hand[3], None);
    }

    #[test]
    fn host_messages_fill_the_mirror() {
        let mut shadow = surface();
        shadow.apply_host(&[0x90, 0x10, 0x7F]);
        shadow.apply_host(&encode::fader(2, 9000));
        shadow.apply_host(&encode::lcd(58, "Kick"));
        shadow.apply_host(&[0xB0, 0x49, encode::seven_segment('1', false)]);
        shadow.apply_host(&[0xD0, 0x3A]);
        let snap = shadow.snapshot("live", 0);
        assert_eq!(snap.leds[0x10], 1);
        assert_eq!(snap.faders[2], 9000);
        assert_eq!(&snap.lcd[1][2..6], "Kick");
        assert!(snap.timecode.starts_with('1'));
        assert_eq!(snap.meters[3], 10);

        // Copy onto the real surface, except the LED reserved for a global shortcut.
        let mut table = connected();
        table.set_led(0x36, LedState::On);
        shadow.apply_host(&[0x90, 0x36, 0x00]);
        table.copy_from(&shadow, |note| note == 0x36, true);
        let snap = table.snapshot("live", 0);
        assert_eq!(snap.leds[0x10], 1);
        assert_eq!(snap.leds[0x36], 1, "global LED kept");
        assert_eq!(snap.faders[2], 9000);
        assert_eq!(&snap.lcd[1][2..6], "Kick");
    }

    #[test]
    fn host_mode_leaves_faders_to_the_host() {
        let mut s = connected();
        s.set_host_mode(true);
        s.apply_host(&encode::fader(1, 8000)); // position sent by Live
        assert!(s.on_input(&MackieEvent::Fader { index: 1, value: 8040 }), "no echo filter: everything goes to Live");

        s.on_input(&MackieEvent::FaderTouch { index: 1, touched: true });
        s.on_input(&MackieEvent::Fader { index: 1, value: 12000 });
        s.apply_host(&encode::fader(1, 11950)); // echo from Live during the move
        s.on_input(&MackieEvent::FaderTouch { index: 1, touched: false });
        assert_eq!(s.sent[1], Some(11950), "the app sends nothing on release");
        assert_eq!(s.faders[1], 11950, "the preview shows Live's position");
    }

    #[test]
    fn motor_echo_is_ignored_but_real_moves_are_not() {
        let mut s = connected();
        s.set_fader(1, 8000);
        assert!(!s.on_input(&MackieEvent::Fader { index: 1, value: 8040 }), "echo");
        assert!(s.on_input(&MackieEvent::Fader { index: 1, value: 12000 }), "a real move");
        s.on_input(&MackieEvent::FaderTouch { index: 1, touched: true });
        assert!(s.on_input(&MackieEvent::Fader { index: 1, value: 12010 }), "touched is never an echo");
    }
}
