//! Each lamp's buzz and tone. The tones are struck bells: a sine with a quieter, faster-fading overtone at 2.76 times
//! its pitch, on the notes D5, F#5, A5 and D6 (a D major chord), at 8 kHz so one tone fits the loader's queue whole.

use cmf_wp2_ui::haptic::Pattern;

pub const RATE_KHZ: u8 = 8;
const RATE: u32 = RATE_KHZ as u32 * 1000;
pub const TONE_MS: u32 = 260;
pub const SAMPLES: usize = (RATE * TONE_MS / 1000) as usize;
/// The tone as little-endian 16-bit PCM.
pub const BYTES: usize = SAMPLES * 2;

/// Hz of each lamp's note.
pub const PITCH: [u32; 4] = [587, 740, 880, 1175];

/// Red: one firm pulse. Amber: two short. Green: one light. White: three quick taps.
pub const BUZZ: [Pattern; 4] = [
    Pattern::new(&[(900, 110), (0, 0)]),
    Pattern::new(&[(700, 40), (0, 55), (700, 40), (0, 0)]),
    Pattern::new(&[(450, 60), (0, 0)]),
    Pattern::new(&[(380, 22), (0, 38), (380, 22), (0, 38), (380, 22), (0, 0)]),
];

/// A wrong lamp or a long wait: one long, low pulse.
pub const MISS: Pattern = Pattern::new(&[(1000, 380), (0, 0)]);

/// Half a sine period in 128 steps, Q15, by Bhaskara's formula (pi cancels out of it in these units).
const fn half_sine() -> [i16; 128] {
    let mut t = [0i16; 128];
    let mut p = 0;
    while p < 128 {
        let q = (p * (128 - p)) as i64;
        t[p] = (32767 * 16 * q / (81920 - 4 * q)) as i16;
        p += 1;
    }
    t
}

const HALF: [i16; 128] = half_sine();

/// sin of a phase where 2^32 is a full turn, Q15.
fn sine(phase: u32) -> i32 {
    let i = (phase >> 24) as usize;
    if i < 128 { i32::from(HALF[i]) } else { -i32::from(HALF[i - 128]) }
}

/// Peak level: half of full scale is where the speaker's amplifier starts to cut in, so stay under it.
const PEAK: i32 = 11_500;
const ATTACK: usize = 24;
const RELEASE: usize = 64;
/// Per-sample decay, Q16: the note falls to about a quarter over the tone, the overtone much faster.
const DECAY: i32 = 65_494;
const DECAY_OVER: i32 = 65_340;

/// Writes `lamp`'s tone into `out`.
pub fn bell(lamp: u8, out: &mut [u8; BYTES]) {
    let hz = PITCH[lamp as usize % 4];
    let step = ((u64::from(hz) << 32) / u64::from(RATE)) as u32;
    let step_over = ((u64::from(hz) * 276 / 100) << 32) / u64::from(RATE);
    let step_over = step_over as u32;
    let (mut ph, mut ph_over) = (0u32, 0u32);
    let (mut env, mut env_over) = (65_536i32, 65_536i32);
    for n in 0..SAMPLES {
        let tone = sine(ph) + sine(ph_over) * env_over / 65_536 / 3;
        let mut level = PEAK * env / 65_536;
        if n < ATTACK {
            level = level * n as i32 / ATTACK as i32;
        }
        if n >= SAMPLES - RELEASE {
            level = level * (SAMPLES - n) as i32 / RELEASE as i32;
        }
        let v = (tone * level / 32_768).clamp(-32_767, 32_767) as i16;
        out[2 * n..2 * n + 2].copy_from_slice(&v.to_le_bytes());
        ph = ph.wrapping_add(step);
        ph_over = ph_over.wrapping_add(step_over);
        env = (i64::from(env) * i64::from(DECAY) >> 16) as i32;
        env_over = (i64::from(env_over) * i64::from(DECAY_OVER) >> 16) as i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(lamp: u8) -> std::vec::Vec<i16> {
        let mut b = [0u8; BYTES];
        bell(lamp, &mut b);
        b.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
    }

    #[test]
    fn the_sine_is_close() {
        for p in 0..256u32 {
            let want = (f64::from(p) / 256.0 * std::f64::consts::TAU).sin() * 32767.0;
            assert!((f64::from(sine(p << 24)) - want).abs() < 80.0, "{p}");
        }
    }

    #[test]
    fn one_tone_fits_the_loaders_queue() {
        assert!(BYTES <= 6 * 1024);
        assert_eq!(BYTES % 2, 0);
    }

    #[test]
    fn tones_start_and_end_silent_and_stay_under_the_ceiling() {
        for lamp in 0..4 {
            let s = samples(lamp);
            assert_eq!(s[0], 0);
            assert!(s[SAMPLES - 1].abs() < 400);
            let peak = s.iter().map(|v| i32::from(*v).abs()).max().unwrap();
            assert!((9_000..16_384).contains(&peak), "lamp {lamp} peak {peak}");
            // it fades: the last fifth is much quieter than the first
            let early = s[ATTACK..SAMPLES / 5].iter().map(|v| i32::from(*v).abs()).max().unwrap();
            let late = s[SAMPLES * 4 / 5..].iter().map(|v| i32::from(*v).abs()).max().unwrap();
            assert!(late * 2 < early, "lamp {lamp}: {early} then {late}");
        }
    }

    #[test]
    fn each_lamp_has_its_own_pitch() {
        // zero crossings over the tone give the note
        for lamp in 0..4u8 {
            let s = samples(lamp);
            let body = &s[ATTACK..SAMPLES - RELEASE];
            let mut crossings = 0;
            for w in body.windows(2) {
                if (w[0] < 0) != (w[1] < 0) {
                    crossings += 1;
                }
            }
            let hz = crossings as u32 * RATE / 2 / body.len() as u32;
            let want = PITCH[lamp as usize];
            assert!(hz.abs_diff(want) * 100 < want * 12, "lamp {lamp}: {hz} Hz, want {want}");
        }
        // overtones stay under half the sample rate
        assert!(PITCH[3] * 276 / 100 < RATE / 2);
    }

    #[test]
    fn buzzes_differ_and_stay_short() {
        for (i, a) in BUZZ.iter().enumerate() {
            assert!(a.ms() <= 240, "a buzz fits inside the shortest lit lamp");
            for b in &BUZZ[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert!(MISS.ms() < 500);
    }
}
