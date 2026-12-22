//! Original stereo cue rendered at build time for two SPU2 voices.
use std::f64::consts::TAU;
const BLOCKS: usize = 8600;
fn rise(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn synth(side: f64) -> Vec<f64> {
    let mut samples = vec![0.; BLOCKS * 28];
    for i in 0..samples.len() {
        let t = i as f64 / 48000.;
        // Wide, slowly beating D and A drone beneath the moving spark.
        let mut y = 0.;
        let swell = rise(t / 0.85) * (1. - rise((t - 1.6) / 1.52));
        for (freq, amp) in [
            (73.416, 0.32),
            (110., 0.17),
            (146.832, 0.14),
            (220., 0.09),
            (329.628, 0.042),
        ] {
            let p = TAU * t * freq;
            y += amp
                * swell
                * ((p + 0.65 * (TAU * t * 0.52).sin()).sin()
                    + 0.45 * (p * (1. + side * 0.0025)).sin());
        }
        // Inharmonic glass strikes, with independent stereo placement.
        for (on, freq, pan, gain) in [
            (0.12, 880., 0., 0.15),
            (0.54, 587.33, -0.58, 0.2),
            (0.87, 739.99, 0.63, 0.14),
            (1.54, 1108.73, 0.45, 0.12),
            (2.28, 659.26, -0.45, 0.15),
            (2.59, 880., 0.65, 0.12),
            (2.81, 1174.66, -0.66, 0.1),
            (3.22, 1479.98, 0.22, 0.09),
        ] {
            let d = t - on;
            if d < 0. {
                continue;
            }
            let p = TAU * freq * d;
            y += gain
                * (1. + pan * side)
                * rise(d / 0.016)
                * (-2.2 * d).exp()
                * (p.sin() + 0.44 * (p * 2.013).sin() + 0.24 * (p * 4.31).sin() * (-6. * d).exp());
        }
        // Filter-like sweep of partials across the camera move.
        let wind = rise((t - 0.58) / 1.02) * (1. - rise((t - 1.66) / 0.67));
        for j in 0..14 {
            let x = j as f64;
            y += 0.016
                * wind
                * (TAU * (t * (108. + x * x * 1.1 + side * x) + t * t * (19. + x * 3.1)) + x * x)
                    .sin();
        }
        let d = t - 3.04;
        if d > 0. {
            let env = rise(d / 0.19) * (-0.88 * d).exp();
            for (f, gain) in [
                (73.416, 0.54),
                (146.832, 0.29),
                (220., 0.22),
                (277.183, 0.15),
                (329.628, 0.13),
                (440., 0.08),
                (587.33, 0.06),
            ] {
                let p = TAU * f * d;
                y += env * gain * (p.sin() + 0.48 * (p * (1. + 0.002 * side)).sin());
            }
        }
        for (delay, gain) in [(3643, 0.24), (5879, 0.16), (8017, 0.13)] {
            let n = if side > 0. { delay + 421 } else { delay };
            if i >= n {
                y += samples[i - n] * gain;
            }
        }
        samples[i] = y * rise((4.94 - t) / 0.76);
    }
    samples
}
// Select the predictor and quantizer against decoded samples so rounding
// errors do not accumulate between ADPCM blocks.
fn encode(out: &mut Vec<u8>, samples: &[f64], scale: f64) {
    let mut history = [0i32; 2];
    for (block, pcm) in samples.chunks_exact(28).enumerate() {
        let mut best = (i64::MAX, [0u8; 16], history);
        for (filter, (a, b)) in [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)]
            .into_iter()
            .enumerate()
        {
            for shift in 0..=12 {
                let mut h = history;
                let mut bytes = [0u8; 16];
                bytes[0] = ((filter as u8) << 4) | shift;
                bytes[1] = u8::from(block + 1 == BLOCKS);
                let mut cost = 0;
                let unit = 4096 >> shift;
                for (i, &sample) in pcm.iter().enumerate() {
                    let v = (sample * scale).round() as i32;
                    let pred = (a * h[0] + b * h[1] + 32) >> 6;
                    let n = ((v - pred) as f64 / unit as f64).round().clamp(-8., 7.) as i32;
                    bytes[2 + i / 2] |= ((n as u8) & 15) << (4 * (i % 2));
                    h = [(pred + n * unit).clamp(-32768, 32767), h[0]];
                    cost += i64::from(v - h[0]).pow(2);
                    if cost >= best.0 {
                        break;
                    }
                }
                if cost < best.0 {
                    best = (cost, bytes, h);
                }
            }
        }
        out.extend(best.1);
        history = best.2;
    }
}
pub fn render() -> Vec<u8> {
    let channels = [synth(-1.), synth(1.)];
    let peak = channels
        .iter()
        .flatten()
        .map(|x| x.abs())
        .fold(0., f64::max);
    let mut out = Vec::new();
    for channel in channels {
        encode(&mut out, &channel, 29200. / peak);
    }
    out
}
