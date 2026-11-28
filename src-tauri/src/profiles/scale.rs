//! Value conversions: fader position to dB and back, audio level to Mackie meter.

/// Voicemeeter's gain range (strips and buses).
pub const GAIN_MIN: f32 = -60.0;
pub const GAIN_MAX: f32 = 12.0;

/// Where 0 dB sits (0-1) along the fader's travel.
const UNITY: f32 = 0.75;

/// Fader position (0-1) to dB.
///
/// A console-style curve: above 75 % it is linear up to +12 dB; below, quadratic
/// down to -60 dB, which gives plenty of resolution around 0 dB (50 % is about
/// -6.7 dB, 25 % about -26.7 dB).
pub fn fader_to_db(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x >= UNITY {
        (x - UNITY) / (1.0 - UNITY) * GAIN_MAX
    } else {
        let below = 1.0 - x / UNITY;
        GAIN_MIN * below * below
    }
}

/// dB to fader position (0-1), the exact inverse of [`fader_to_db`].
pub fn db_to_fader(db: f32) -> f32 {
    let db = db.clamp(GAIN_MIN, GAIN_MAX);
    if db >= 0.0 {
        UNITY + db / GAIN_MAX * (1.0 - UNITY)
    } else {
        UNITY * (1.0 - (db / GAIN_MIN).sqrt())
    }
}

/// Thresholds (dBFS) of a Mackie meter's 12 levels.
const METER_THRESHOLDS: [f32; 12] = [-60.0, -50.0, -40.0, -30.0, -20.0, -14.0, -10.0, -8.0, -6.0, -4.0, -2.0, 0.0];

/// Linear peak level (1.0 is 0 dBFS) to a meter level of 0-12.
pub fn meter_level(peak: f32) -> u8 {
    if peak <= 0.0 {
        return 0;
    }
    let db = 20.0 * peak.log10();
    METER_THRESHOLDS.iter().take_while(|t| db >= **t).count() as u8
}

/// A gain as text, 7 characters at most (`-12.5dB`).
pub fn format_db(db: f32) -> String {
    let db = if db.abs() < 0.05 { 0.0 } else { db };
    format!("{db:.1}dB")
}

/// A Voicemeeter pan (-0.5 to +0.5) as text: `C`, `L50`, `R100`.
pub fn format_pan(pan: f32) -> String {
    let value = (pan * 200.0).round() as i32;
    match value {
        0 => "C".into(),
        v if v < 0 => format!("L{}", -v),
        v => format!("R{v}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unity_at_three_quarters() {
        assert_eq!(fader_to_db(0.75), 0.0);
        assert_eq!(db_to_fader(0.0), 0.75);
        assert_eq!(fader_to_db(0.0), GAIN_MIN);
        assert_eq!(fader_to_db(1.0), GAIN_MAX);
        assert_eq!(db_to_fader(GAIN_MIN), 0.0);
        assert_eq!(db_to_fader(GAIN_MAX), 1.0);
    }

    #[test]
    fn curve_round_trips() {
        for i in 0..=100 {
            let x = i as f32 / 100.0;
            assert!((db_to_fader(fader_to_db(x)) - x).abs() < 1e-4, "x = {x}");
        }
    }

    #[test]
    fn curve_is_monotonic() {
        let mut last = f32::MIN;
        for i in 0..=1000 {
            let db = fader_to_db(i as f32 / 1000.0);
            assert!(db >= last);
            last = db;
        }
    }

    #[test]
    fn meter_levels() {
        assert_eq!(meter_level(0.0), 0);
        assert_eq!(meter_level(0.0005), 0); // -66 dB
        assert_eq!(meter_level(0.001), 1); // -60 dB
        assert_eq!(meter_level(0.1), 5); // -20 dB
        assert_eq!(meter_level(1.0), 12);
        assert_eq!(meter_level(2.0), 12);
    }

    #[test]
    fn text_formats() {
        assert_eq!(format_db(-12.46), "-12.5dB");
        assert_eq!(format_db(-0.01), "0.0dB");
        assert_eq!(format_db(-60.0), "-60.0dB");
        assert_eq!(format_pan(0.0), "C");
        assert_eq!(format_pan(-0.5), "L100");
        assert_eq!(format_pan(0.125), "R25");
    }
}
