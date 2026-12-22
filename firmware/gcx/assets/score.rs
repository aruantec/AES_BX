//! Four seconds of original stereo music. Times are in seconds, pitches
//! are semitone numbers. The final chord coincides with the cube closing.
use std::f64::consts::TAU;
const RATE: usize = 48000;
const N: usize = RATE * 4;

pub fn render() -> Vec<u8> {
    let mut mix = vec![[0.0f64; 2]; N];
    for (on, key, level, pan, decay) in [
        (0.03, 50, 0.46, -0.05, 0.91),
        (0.06, 69, 0.32, -0.52, 0.65),
        (0.37, 76, 0.27, 0.45, 0.52),
        (0.68, 78, 0.25, -0.27, 0.48),
        (0.99, 85, 0.13, 0.65, 0.45),
        (1.30, 81, 0.19, -0.62, 0.50),
        (1.60, 38, 0.64, 0.0, 0.90),
        (1.60, 57, 0.32, 0.03, 0.90),
        (1.62, 66, 0.25, -0.35, 0.98),
        (1.65, 76, 0.16, 0.39, 0.86),
        (1.69, 86, 0.16, -0.03, 0.64),
        (2.08, 81, 0.078, 0.64, 0.60),
        (2.24, 90, 0.051, -0.52, 0.49),
    ] {
        let start = (on * RATE as f64) as usize;
        let f = 440. * 2f64.powf((key as f64 - 69.) / 12.);
        for (i, pair) in mix[start..].iter_mut().enumerate() {
            let t = i as f64 / RATE as f64;
            let phase = TAU * f * t;
            let attack = 1. - (-t * if key < 60 { 64. } else { 205. }).exp();
            let gain = level * attack * (-t / decay).exp();
            let bell = phase.sin()
                + 0.20 * (phase * 2.002).sin() * (-t * 3.).exp()
                + 0.103 * (phase * 3.012).sin() * (-t * 8.).exp()
                + 0.066 * (phase * 5.09).sin() * (-t * 18.).exp();
            for (ch, dir) in [-1., 1.].into_iter().enumerate() {
                let shimmer = (phase * (1. + dir * 0.0016)).sin();
                pair[ch] += gain * (0.78 * bell + 0.22 * shimmer) * (1. + pan * dir);
            }
        }
    }
    // A soft upward breath as the pieces approach, then stereo reflections.
    let mut seed = 0x9a87132au32;
    let mut air = [0.; 2];
    let mut bytes = Vec::with_capacity(N * 4);
    for i in 0..N {
        let time = i as f64 / RATE as f64;
        let swell = (-((time - 1.49) / 0.28).powi(2)).exp();
        let release = ((3.96 - time) / 0.58).clamp(0., 1.);
        // AI consumes the right sample first in each big-endian word.
        for ch in [1, 0] {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            air[ch] += 0.09 * (seed as f64 / u32::MAX as f64 - 0.5 - air[ch]);
            mix[i][ch] += air[ch] * swell * 0.24;
            for (delay, weight) in [
                (2779 + ch * 238, 0.16),
                (5021 - ch * 712, 0.117),
                (8215 + ch * 319, 0.083),
            ] {
                if i >= delay {
                    mix[i][ch] += mix[i - delay][1 - ch] * weight;
                }
            }
            let sample = (mix[i][ch] * 1.18).tanh() * release.powi(2);
            bytes.extend_from_slice(&((sample * 29500.).round() as i16).to_be_bytes());
        }
    }
    bytes
}
