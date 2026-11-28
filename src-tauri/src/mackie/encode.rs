//! Encoding of the feedback sent to the X-Touch (MC mode): motors, LEDs, rings,
//! meters and LCDs.

use serde::{Deserialize, Serialize};

use super::ids::{self, Button};

/// Mackie Control SysEx header: F0, Mackie manufacturer id (00 00 66) and model
/// id 0x14 (the main MCU; the X-Touch answers to that id in MC mode).
pub const SYSEX_HEADER: [u8; 5] = [0xF0, 0x00, 0x00, 0x66, 0x14];
/// The "write text to the LCDs" SysEx command.
pub const SYSEX_CMD_LCD: u8 = 0x12;
/// Behringer's "scribble strip colors" SysEx command (see [`lcd_colors`]).
pub const SYSEX_CMD_LCD_COLORS: u8 = 0x72;

/// Maximum fader value (14-bit).
pub const FADER_MAX: u16 = 16383;
/// Maximum level of a Mackie meter.
pub const METER_MAX: u8 = 12;
/// Number of LEDs in a V-Pot ring (position 1-11, 0 means off).
pub const RING_POSITIONS: u8 = 11;

/// Characters per channel, per LCD line.
pub const LCD_STRIP_WIDTH: usize = 7;
/// Characters per line (8 channels x 7).
pub const LCD_LINE_LEN: usize = 56;

// --- Faders ------------------------------------------------------------------

/// Drives a fader motor: the same message the surface itself sends (Pitch Bend on
/// channel `index`, LSB then MSB).
///
/// Must not be sent while the fader is touched (motor fighting the hand); that is
/// the engine's job, this module only encodes.
pub fn fader(index: u8, value: u16) -> [u8; 3] {
    let index = index.min(ids::MASTER_FADER);
    let value = value.min(FADER_MAX);
    [0xE0 | index, (value & 0x7F) as u8, (value >> 7) as u8]
}

// --- Button LEDs ---------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LedState {
    Off,
    On,
    Blink,
}

impl LedState {
    /// Note On velocity: 0x00 off, 0x7F on, 0x01 blinking.
    pub fn velocity(self) -> u8 {
        match self {
            LedState::Off => 0x00,
            LedState::On => 0x7F,
            LedState::Blink => 0x01,
        }
    }
}

impl From<bool> for LedState {
    fn from(on: bool) -> Self {
        if on {
            LedState::On
        } else {
            LedState::Off
        }
    }
}

/// A button's LED: a Note On on the button's own note.
pub fn led(note: u8, state: LedState) -> [u8; 3] {
    [0x90, note & 0x7F, state.velocity()]
}

pub fn button_led(button: Button, state: LedState) -> [u8; 3] {
    led(button.note(), state)
}

// --- V-Pot rings ---------------------------------------------------------------

/// Display mode of the LED ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RingMode {
    /// A single dot (pan).
    Dot = 0,
    /// Bar from the center (boost / cut).
    BoostCut = 1,
    /// Bar from the left (volume, send).
    Wrap = 2,
    /// Symmetric bar around the center (stereo width, Q).
    Spread = 3,
}

/// A V-Pot ring: CC 0x30+index, value `0b0CMM_PPPP` (C is the lower center LED,
/// MM the mode, PPPP the position 1-11, 0 turning the ring off).
pub fn vpot_ring(index: u8, mode: RingMode, position: u8, center_led: bool) -> [u8; 3] {
    let value = (u8::from(center_led) << 6) | ((mode as u8) << 4) | position.min(RING_POSITIONS);
    [0xB0, ids::CC_VPOT_RING_BASE + index.min(ids::NUM_STRIPS - 1), value]
}

// --- Meters --------------------------------------------------------------------

/// A meter: Channel Pressure, value `(channel << 4) | level` (level 0-12).
/// The surface decays the meter on its own, so it needs refreshing (~10 Hz).
pub fn meter(channel: u8, level: u8) -> [u8; 2] {
    [0xD0, (channel.min(ids::NUM_STRIPS - 1) << 4) | level.min(METER_MAX)]
}

/// Clears a channel's overload indicator (the special level 0x0F).
pub fn meter_clear_overload(channel: u8) -> [u8; 2] {
    [0xD0, (channel.min(ids::NUM_STRIPS - 1) << 4) | 0x0F]
}

// --- LCDs (scribble strips) ----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LcdLine {
    Top,
    Bottom,
}

impl LcdLine {
    /// Offset of the line's first character: top 0-55, bottom 56-111.
    pub fn base_offset(self) -> u8 {
        match self {
            LcdLine::Top => 0,
            LcdLine::Bottom => LCD_LINE_LEN as u8,
        }
    }
}

/// Writes raw text from an offset (0-111):
/// `F0 00 00 66 14 12 <offset> <ASCII...> F7`. The text is converted to printable
/// ASCII and truncated so it cannot run past the display.
pub fn lcd(offset: u8, text: &str) -> Vec<u8> {
    let offset = offset.min(2 * LCD_LINE_LEN as u8 - 1);
    let room = 2 * LCD_LINE_LEN - offset as usize;
    let bytes: Vec<u8> = to_lcd_ascii(text).take(room).collect();
    lcd_raw(offset, &bytes)
}

fn lcd_raw(offset: u8, ascii: &[u8]) -> Vec<u8> {
    let mut msg = Vec::with_capacity(SYSEX_HEADER.len() + 3 + ascii.len());
    msg.extend_from_slice(&SYSEX_HEADER);
    msg.push(SYSEX_CMD_LCD);
    msg.push(offset);
    msg.extend_from_slice(ascii);
    msg.push(0xF7);
    msg
}

/// Text for one channel (0-7) on one line: 7 characters, space-padded to erase
/// what was there. Offset is the line base + channel x 7.
pub fn lcd_strip(channel: u8, line: LcdLine, text: &str) -> Vec<u8> {
    let channel = channel.min(ids::NUM_STRIPS - 1);
    let offset = line.base_offset() + channel * LCD_STRIP_WIDTH as u8;
    lcd_raw(offset, &fit(text, LCD_STRIP_WIDTH))
}

/// A whole line (56 characters) in a single message.
pub fn lcd_line(line: LcdLine, text: &str) -> Vec<u8> {
    lcd_raw(line.base_offset(), &fit(text, LCD_LINE_LEN))
}

/// A whole line built from one text per channel (centered in its 7 characters).
/// Missing channels are cleared.
pub fn lcd_strips<S: AsRef<str>>(line: LcdLine, texts: &[S]) -> Vec<u8> {
    let mut ascii = Vec::with_capacity(LCD_LINE_LEN);
    for i in 0..ids::NUM_STRIPS as usize {
        let text = texts.get(i).map(AsRef::as_ref).unwrap_or("");
        ascii.extend(fit_center(text, LCD_STRIP_WIDTH));
    }
    lcd_raw(line.base_offset(), &ascii)
}

/// Backlight color of an LCD (codes of the Behringer 0x72 SysEx).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LcdColor {
    /// Backlight off.
    Black = 0,
    Red = 1,
    Green = 2,
    Yellow = 3,
    Blue = 4,
    Magenta = 5,
    Cyan = 6,
    /// The surface's default color.
    #[default]
    White = 7,
}

impl LcdColor {
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// Colors of the 8 scribble strips ([`LcdColor`] codes):
/// `F0 00 00 66 14 72 <c1...c8> F7`.
///
/// A Behringer extension (X-Touch firmware 1.22 and up), undocumented but verified
/// on the hardware. A surface that does not support it simply ignores the message.
pub fn lcd_colors(colors: [u8; 8]) -> Vec<u8> {
    let mut msg = Vec::with_capacity(SYSEX_HEADER.len() + 10);
    msg.extend_from_slice(&SYSEX_HEADER);
    msg.push(SYSEX_CMD_LCD_COLORS);
    msg.extend(colors.iter().map(|c| c & 0x07));
    msg.push(0xF7);
    msg
}

/// Converts to printable ASCII (0x20-0x7E): accents are stripped, anything else
/// becomes `?`.
pub fn to_lcd_ascii(text: &str) -> impl Iterator<Item = u8> + '_ {
    text.chars().map(lcd_ascii_char)
}

fn lcd_ascii_char(c: char) -> u8 {
    if (' '..='~').contains(&c) {
        return c as u8;
    }
    let plain = match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
        'À' | 'Â' | 'Ä' | 'Á' | 'Ã' | 'Å' => 'A',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'î' | 'ï' | 'í' | 'ì' => 'i',
        'Î' | 'Ï' | 'Í' | 'Ì' => 'I',
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'œ' => 'o',
        'Ô' | 'Ö' | 'Ó' | 'Ò' | 'Õ' | 'Œ' => 'O',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'Ù' | 'Û' | 'Ü' | 'Ú' => 'U',
        'ç' => 'c',
        'Ç' => 'C',
        'ñ' => 'n',
        'Ñ' => 'N',
        'ÿ' => 'y',
        '−' | '–' | '—' => '-',
        '◀' => '<',
        '▶' => '>',
        '°' => 'o',
        '\u{a0}' => ' ',
        _ => '?',
    };
    plain as u8
}

// --- Seven-segment main display (assignment + timecode) ------------------------

/// Timecode digits (grouped 3 + 2 + 2 + 3 on the X-Touch).
pub const TIMECODE_DIGITS: usize = 10;
/// Digits of the "assignment" display.
pub const ASSIGNMENT_DIGITS: usize = 2;
/// Bit 6 of a seven-segment code: the decimal point is lit.
pub const SEVEN_SEGMENT_DOT: u8 = 0x40;

/// Mackie code of a seven-segment character. The character set is 6 bits:
/// `@ A-Z [ \ ] ^ _` are 0x00-0x1F, space / punctuation / digits are 0x20-0x3F
/// (their ASCII code). Lowercase is upcased, unknown characters become a space.
pub fn seven_segment(c: char, dot: bool) -> u8 {
    let c = lcd_ascii_char(c).to_ascii_uppercase();
    let code = match c {
        0x40..=0x5F => c - 0x40,
        0x20..=0x3F => c,
        _ => 0x20,
    };
    if dot {
        code | SEVEN_SEGMENT_DOT
    } else {
        code
    }
}

/// The character a seven-segment code stands for (dot ignored), for the log.
pub fn seven_segment_to_char(code: u8) -> char {
    let c = code & 0x3F;
    if c < 0x20 {
        (c + 0x40) as char
    } else {
        c as char
    }
}

/// Text to seven-segment codes over `width` digits, left-aligned.
/// A `.` lights the previous digit's dot ("12.5" takes 3 digits).
fn seven_segment_codes(text: &str, width: usize) -> Vec<u8> {
    let mut digits: Vec<(char, bool)> = Vec::with_capacity(width);
    for c in text.chars() {
        match (c, digits.last_mut()) {
            ('.', Some((_, dot))) if !*dot => *dot = true,
            ('.', _) => digits.push((' ', true)),
            _ => digits.push((c, false)),
        }
    }
    digits.resize(width, (' ', false));
    digits.into_iter().map(|(c, dot)| seven_segment(c, dot)).collect()
}

/// Timecode, 10 digits: one CC per digit, `0x40 + position`, where position 0 is
/// the rightmost digit.
pub fn timecode_display(text: &str) -> Vec<[u8; 3]> {
    seven_segment_codes(text, TIMECODE_DIGITS)
        .into_iter()
        .enumerate()
        .map(|(i, code)| [0xB0, ids::CC_TIMECODE_BASE + (TIMECODE_DIGITS - 1 - i) as u8, code])
        .collect()
}

/// The "assignment" display, 2 digits: CC 0x4B is the left one, 0x4A the right one.
pub fn assignment_display(text: &str) -> [[u8; 3]; 2] {
    let codes = seven_segment_codes(text, ASSIGNMENT_DIGITS);
    [
        [0xB0, ids::CC_ASSIGNMENT_LEFT, codes[0]],
        [0xB0, ids::CC_ASSIGNMENT_RIGHT, codes[1]],
    ]
}

/// Converted text, truncated or space-padded to `width` characters.
pub fn fit(text: &str, width: usize) -> Vec<u8> {
    let mut out: Vec<u8> = to_lcd_ascii(text).take(width).collect();
    out.resize(width, b' ');
    out
}

/// Like [`fit`] but centered (an odd space goes to the right).
pub fn fit_center(text: &str, width: usize) -> Vec<u8> {
    let ascii: Vec<u8> = to_lcd_ascii(text).take(width).collect();
    let left = (width - ascii.len()) / 2;
    let mut out = vec![b' '; left];
    out.extend(ascii);
    out.resize(width, b' ');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mackie::decode::{decode, MackieEvent};

    #[test]
    fn fader_encoding_matches_input_decoding() {
        for (index, value) in [(0u8, 0u16), (3, 8192), (8, 16383), (5, 133), (7, 1)] {
            let msg = fader(index, value);
            assert_eq!(decode(&msg), Some(MackieEvent::Fader { index, value }));
        }
    }

    #[test]
    fn fader_clamps() {
        assert_eq!(fader(12, 20000), [0xE8, 0x7F, 0x7F]);
    }

    #[test]
    fn led_velocities() {
        assert_eq!(led(0x10, LedState::On), [0x90, 0x10, 0x7F]);
        assert_eq!(led(0x10, LedState::Off), [0x90, 0x10, 0x00]);
        assert_eq!(led(0x10, LedState::Blink), [0x90, 0x10, 0x01]);
        assert_eq!(button_led(Button::FKey(1), LedState::On), [0x90, 0x37, 0x7F]);
        assert_eq!(button_led(Button::Play, LedState::On), [0x90, 0x5E, 0x7F]);
    }

    #[test]
    fn vpot_ring_bit_packing() {
        assert_eq!(vpot_ring(0, RingMode::Dot, 6, false), [0xB0, 0x30, 0x06]);
        assert_eq!(vpot_ring(7, RingMode::Wrap, 11, false), [0xB0, 0x37, 0x2B]);
        assert_eq!(vpot_ring(2, RingMode::Spread, 3, true), [0xB0, 0x32, 0x73]);
        assert_eq!(vpot_ring(1, RingMode::BoostCut, 15, false), [0xB0, 0x31, 0x1B]);
    }

    #[test]
    fn meter_packing() {
        assert_eq!(meter(0, 0), [0xD0, 0x00]);
        assert_eq!(meter(3, 12), [0xD0, 0x3C]);
        assert_eq!(meter(7, 99), [0xD0, 0x7C]);
        assert_eq!(meter_clear_overload(2), [0xD0, 0x2F]);
    }

    #[test]
    fn lcd_strip_offsets_and_padding() {
        let msg = lcd_strip(0, LcdLine::Top, "Mic");
        assert_eq!(&msg[..7], &[0xF0, 0x00, 0x00, 0x66, 0x14, 0x12, 0]);
        assert_eq!(&msg[7..14], b"Mic    ");
        assert_eq!(msg[14], 0xF7);
        assert_eq!(msg.len(), 15);

        let msg = lcd_strip(2, LcdLine::Bottom, "-12.5dB too long");
        assert_eq!(msg[6], 56 + 14);
        assert_eq!(&msg[7..14], b"-12.5dB");
    }

    #[test]
    fn lcd_full_line() {
        let msg = lcd_line(LcdLine::Bottom, "hello");
        assert_eq!(msg[6], 56);
        assert_eq!(msg.len(), 5 + 2 + 56 + 1);
        assert_eq!(&msg[7..12], b"hello");
        assert!(msg[12..63].iter().all(|&b| b == b' '));
    }

    #[test]
    fn lcd_strips_centers_each_channel() {
        let msg = lcd_strips(LcdLine::Top, &["A1", "Voicemeeter"]);
        assert_eq!(msg.len(), 5 + 2 + 56 + 1);
        assert_eq!(&msg[7..14], b"  A1   ");
        assert_eq!(&msg[14..21], b"Voiceme");
        assert!(msg[21..63].iter().all(|&b| b == b' '));
    }

    #[test]
    fn lcd_raw_offset_never_overflows() {
        let msg = lcd(110, "abcdef");
        assert_eq!(msg[6], 110);
        assert_eq!(&msg[7..9], b"ab");
        assert_eq!(msg[9], 0xF7);
    }

    #[test]
    fn lcd_ascii_strips_accents() {
        let ascii: Vec<u8> = to_lcd_ascii("Entrée Ça −6°").collect();
        assert_eq!(ascii, b"Entree Ca -6o");
        let ascii: Vec<u8> = to_lcd_ascii("日本").collect();
        assert_eq!(ascii, b"??");
    }

    #[test]
    fn seven_segment_charset() {
        assert_eq!(seven_segment('A', false), 0x01);
        assert_eq!(seven_segment('z', false), 0x1A);
        assert_eq!(seven_segment('0', false), 0x30);
        assert_eq!(seven_segment('9', false), 0x39);
        assert_eq!(seven_segment(' ', false), 0x20);
        assert_eq!(seven_segment('-', false), 0x2D);
        assert_eq!(seven_segment('5', true), 0x75);
        assert_eq!(seven_segment('é', false), 0x05);
        assert_eq!(seven_segment('~', false), 0x20);
        for c in ['A', 'Z', '0', '7', ' ', '-'] {
            assert_eq!(seven_segment_to_char(seven_segment(c, true)), c);
        }
    }

    #[test]
    fn timecode_digits_right_to_left() {
        let msgs = timecode_display("12.3");
        assert_eq!(msgs.len(), TIMECODE_DIGITS);
        assert_eq!(msgs[0], [0xB0, 0x49, 0x31]); // leftmost digit
        assert_eq!(msgs[1], [0xB0, 0x48, 0x32 | SEVEN_SEGMENT_DOT]);
        assert_eq!(msgs[2], [0xB0, 0x47, 0x33]);
        assert_eq!(msgs[9], [0xB0, 0x40, 0x20]); // rightmost one, blank
        assert!(msgs[3..].iter().all(|m| m[2] == 0x20));
    }

    #[test]
    fn timecode_dots_and_truncation() {
        // A leading dot gives a blank digit with its dot; a second dot starts a new digit.
        let codes: Vec<u8> = timecode_display(".1..").iter().map(|m| m[2]).collect();
        assert_eq!(&codes[..3], &[0x20 | SEVEN_SEGMENT_DOT, 0x31 | SEVEN_SEGMENT_DOT, 0x20 | SEVEN_SEGMENT_DOT]);
        let codes: Vec<u8> = timecode_display("0123456789ABC").iter().map(|m| m[2]).collect();
        assert_eq!(codes[9], 0x39);
    }

    #[test]
    fn assignment_left_then_right() {
        assert_eq!(assignment_display("VM"), [[0xB0, 0x4B, 0x16], [0xB0, 0x4A, 0x0D]]);
        assert_eq!(assignment_display("1"), [[0xB0, 0x4B, 0x31], [0xB0, 0x4A, 0x20]]);
    }

    #[test]
    fn lcd_colors_message() {
        let msg = lcd_colors([0, 1, 2, 3, 4, 5, 6, 15]);
        assert_eq!(msg, vec![0xF0, 0x00, 0x00, 0x66, 0x14, 0x72, 0, 1, 2, 3, 4, 5, 6, 7, 0xF7]);
    }
}
