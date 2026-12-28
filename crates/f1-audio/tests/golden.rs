//! Compares the port with `f1/js/audio.js` rendered by a browser, at the
//! precision a player can hear: pitch within 0.5 %, levels (20 ms envelope and
//! third-octave bands) within 1 dB.
//!
//! The reference levels in `fixtures/reference.json` come from the
//! `golden-audio` tools kept outside this repository. To record them again:
//! `node render.mjs <dir>`, then run the ignored `record` test with
//! `F1_AUDIO_REFERENCE=<dir>`.

use f1_audio::{Car, Filter, Frame, Listener, OtherCar, Synth, Waveform, Wheel};
use serde_json::{json, Value};

const RATE: usize = 48_000;
const ENVELOPE: usize = RATE / 50;
const WINDOW: usize = 16_384;
const HOP: usize = RATE / 4;

fn scripts() -> Value {
    serde_json::from_str(include_str!("fixtures/scripts.json")).unwrap()
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap_or(0.0))
        .collect()
}

fn car(v: &Value) -> Option<Car> {
    let a = v.as_array()?;
    let n = |i: usize| a[i].as_f64().unwrap();
    let mut wheels = [Wheel::default(); 4];
    for (wheel, w) in wheels.iter_mut().zip(a[11].as_array().unwrap()) {
        let w = numbers(w);
        *wheel = Wheel {
            fz: w[0],
            slip: w[1],
            surface: w[2] as u8,
        };
    }
    Some(Car {
        f1: n(0) != 0.0,
        cheat: n(1) != 0.0,
        rpm: n(2),
        redline: n(3),
        throttle: n(4),
        gear: n(5) as i32,
        shift_time: n(6),
        speed: n(7),
        mgu_power: n(8),
        scrape: n(9),
        airborne: n(10) != 0.0,
        wheels,
    })
}

fn apply(synth: &mut Synth, op: &[Value]) {
    let n = |i: usize| op[i].as_f64().unwrap();
    let filter = || match op[4].as_str().unwrap() {
        "lowpass" => Filter::Lowpass,
        _ => Filter::Bandpass,
    };
    match op[0].as_str().unwrap() {
        "burst" => synth.burst(n(1), n(2), n(3), filter()),
        "beep" => {
            let wave = match op[4].as_str().unwrap() {
                "square" => Waveform::Square,
                "sawtooth" => Waveform::Sawtooth,
                "triangle" => Waveform::Triangle,
                _ => Waveform::Sine,
            };
            synth.beep(n(1), n(2), n(3), wave);
        }
        "hit" => synth.hit(n(1)),
        "step" => synth.step(n(1) as u8, n(2) as u8),
        "vol" => synth.set_volume(n(1)),
        "mute" => synth.set_muted(n(1) != 0.0),
        other => panic!("unknown op {other}"),
    }
}

fn render(script: &Value) -> Vec<f32> {
    let mut synth = Synth::new(
        script["vol"].as_f64().unwrap(),
        script["seed"].as_u64().unwrap() as u32,
    );
    let total = script["seconds"].as_u64().unwrap() as usize * RATE;
    let frames = script["frames"].as_u64().unwrap() as usize;
    let mut pcm = vec![0.0; total * 2];
    let (mut at, mut driven, mut others, mut ear) = (0, None, Vec::new(), Listener::default());
    for i in 0..frames {
        let change = &script["changes"][i.to_string()];
        if let Some(v) = change.get("car") {
            driven = car(v);
        }
        if let Some(v) = change.get("others") {
            others = v
                .as_array()
                .unwrap()
                .iter()
                .map(|o| {
                    let o = numbers(o);
                    OtherCar {
                        position: [o[0], o[1], o[2]],
                        velocity: [o[3], o[4], o[5]],
                        speed: o[6],
                        has_driver: o[7] != 0.0,
                        rpm: o[8],
                        throttle: o[9],
                    }
                })
                .collect();
        }
        if let Some(v) = change.get("ear") {
            let e = numbers(v);
            ear = Listener {
                position: [e[0], e[1], e[2]],
                velocity: [e[3], e[4], e[5]],
                right: [e[6], e[7], e[8]],
                crowd: e[9],
                inside: e[10] != 0.0,
            };
        }
        if let Some(ops) = change.get("do") {
            for op in ops.as_array().unwrap() {
                apply(&mut synth, op.as_array().unwrap());
            }
        }
        synth.update(&Frame {
            car: driven,
            others: &others,
            listener: ear,
        });
        let next = if i + 1 == frames {
            total
        } else {
            ((i + 1) * 800).div_ceil(128) * 128
        };
        synth.render(&mut pcm[at * 2..next.min(total) * 2]);
        at = next.min(total);
    }
    pcm
}

fn db(power: f64) -> f64 {
    10.0 * (power + 1e-20).log10()
}

/// Power spectrum of one Hann-windowed block.
fn spectrum(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    let mut re: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, v)| v * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()))
        .collect();
    let mut im = vec![0.0; n];
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        for k in 0..len / 2 {
            let (s, c) = (-std::f64::consts::TAU * k as f64 / len as f64).sin_cos();
            for start in (0..n).step_by(len) {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * c - im[b] * s;
                let ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len *= 2;
    }
    (0..n / 2).map(|i| re[i] * re[i] + im[i] * im[i]).collect()
}

struct Metrics {
    /// `[left, right]` RMS in dB per 20 ms.
    envelope: Vec<[f64; 2]>,
    /// Third-octave levels in dB, 31.5 Hz to 16 kHz, per quarter second.
    bands: Vec<Vec<f64>>,
    /// Strongest component in Hz per quarter second, 0 if silent.
    pitch: Vec<f64>,
    /// The power spectra behind `bands`.
    spectra: Vec<Vec<f64>>,
}

fn measure(pcm: &[f32]) -> Metrics {
    let envelope = pcm
        .as_chunks::<{ ENVELOPE * 2 }>()
        .0
        .iter()
        .map(|w| {
            std::array::from_fn(|c| {
                let sum: f64 = w
                    .iter()
                    .skip(c)
                    .step_by(2)
                    .map(|&v| f64::from(v).powi(2))
                    .sum();
                db(sum / ENVELOPE as f64)
            })
        })
        .collect();
    let mono: Vec<f64> = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|f| 0.5 * f64::from(f[0] + f[1]))
        .collect();
    let (mut bands, mut pitch, mut spectra) = (Vec::new(), Vec::new(), Vec::new());
    let mut start = 0;
    while start + WINDOW <= mono.len() {
        let p = spectrum(&mono[start..start + WINDOW]);
        let bin = RATE as f64 / WINDOW as f64;
        let level = |low: f64, high: f64| {
            let sum: f64 = p[(low / bin) as usize..(high / bin) as usize].iter().sum();
            db(sum / (WINDOW as f64).powi(2))
        };
        bands.push(
            (-15..=12)
                .map(|i| {
                    let centre = 1000.0 * 2f64.powf(f64::from(i) / 3.0);
                    level(
                        centre * 2f64.powf(-1.0 / 6.0),
                        centre * 2f64.powf(1.0 / 6.0),
                    )
                })
                .collect(),
        );
        let (at, peak) = peak(&p, 3, (2000.0 / bin) as usize);
        // Only a tone has a pitch: its peak holds much of the low-band power,
        // which a noise maximum never does.
        let low: f64 = p[3..(2000.0 / bin) as usize].iter().sum();
        let tonal = at > 0 && p[at - 2..at + 3].iter().sum::<f64>() > 0.25 * low;
        pitch.push(if tonal && db(peak / (WINDOW as f64).powi(2)) > -70.0 {
            refine(&p, at) * bin
        } else {
            0.0
        });
        spectra.push(p);
        start += HOP;
    }
    Metrics {
        envelope,
        bands,
        pitch,
        spectra,
    }
}

/// Bin and power of the largest value in `from..to`.
fn peak(p: &[f64], from: usize, to: usize) -> (usize, f64) {
    (from..to).fold(
        (0, 0.0),
        |best, i| {
            if p[i] > best.1 {
                (i, p[i])
            } else {
                best
            }
        },
    )
}

/// Parabolic interpolation of a spectral peak, in bins.
fn refine(p: &[f64], at: usize) -> f64 {
    let [a, b, c] = [p[at - 1], p[at], p[at + 1]].map(|v| (v + 1e-30).ln());
    at as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)
}
fn tenth(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn encode(m: &Metrics) -> Value {
    json!({
        "envelope": m.envelope.iter().map(|e| [tenth(e[0]), tenth(e[1])]).collect::<Vec<_>>(),
        "bands": m.bands.iter().map(|b| b.iter().map(|&v| tenth(v)).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "pitch": m.pitch.iter().map(|&v| tenth(v)).collect::<Vec<_>>(),
    })
}

/// Largest deviations: envelope dB, band dB, pitch ratio. Levels far below
/// the signal (inaudible under it) are not compared.
fn compare(got: &Metrics, want: &Value) -> [f64; 3] {
    let envelope: Vec<Vec<f64>> = want["envelope"]
        .as_array()
        .unwrap()
        .iter()
        .map(numbers)
        .collect();
    let bands: Vec<Vec<f64>> = want["bands"]
        .as_array()
        .unwrap()
        .iter()
        .map(numbers)
        .collect();
    let pitch = numbers(&want["pitch"]);
    assert_eq!(envelope.len(), got.envelope.len());
    assert_eq!(bands.len(), got.bands.len());
    let loudest = envelope.iter().flatten().fold(-200.0f64, |m, &v| m.max(v));
    let mut worst = [0.0f64; 3];
    for (g, w) in got.envelope.iter().zip(&envelope) {
        for c in 0..2 {
            if w[c].max(g[c]) > (loudest - 40.0).max(-60.0) {
                worst[0] = worst[0].max((g[c] - w[c]).abs());
            }
        }
    }
    for (g, w) in got.bands.iter().zip(&bands) {
        let top = w.iter().fold(-200.0f64, |m, &v| m.max(v));
        for (g, w) in g.iter().zip(w) {
            if w.max(*g) > (top - 30.0).max(-70.0) {
                worst[1] = worst[1].max((g - w).abs());
            }
        }
    }
    let bin = RATE as f64 / WINDOW as f64;
    for (p, &w) in got.spectra.iter().zip(&pitch) {
        if w > 0.0 {
            // Harmonics of similar strength can trade places as the maximum,
            // so look for the same partial.
            let near = (w / bin).round() as usize;
            let (at, _) = peak(p, near - 2, near + 3);
            worst[2] = worst[2].max((refine(p, at) * bin / w - 1.0).abs());
        }
    }
    worst
}
#[test]
fn matches_the_browser() {
    let reference: Value = serde_json::from_str(include_str!("fixtures/reference.json")).unwrap();
    let mut failed = Vec::new();
    for (name, script) in scripts().as_object().unwrap() {
        let [envelope, bands, pitch] = compare(&measure(&render(script)), &reference[name]);
        println!(
            "{name:9} envelope {envelope:.3} dB, bands {bands:.3} dB, pitch {:.3} %",
            pitch * 100.0
        );
        if envelope > 1.0 || bands > 1.0 || pitch > 0.005 {
            failed.push(name.clone());
        }
    }
    assert!(failed.is_empty(), "audibly different: {failed:?}");
}

/// Writes `fixtures/reference.json` from the browser renders and prints how far
/// the raw samples are apart.
#[test]
#[ignore = "needs browser renders in F1_AUDIO_REFERENCE"]
fn record() {
    let dir = std::path::PathBuf::from(std::env::var("F1_AUDIO_REFERENCE").unwrap());
    let mut reference = serde_json::Map::new();
    for (name, script) in scripts().as_object().unwrap() {
        let bytes = std::fs::read(dir.join(format!("{name}.f32"))).unwrap();
        let want: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect();
        let got = render(script);
        assert_eq!(want.len(), got.len(), "{name}");
        let (mut signal, mut error, mut max) = (0.0f64, 0.0f64, 0.0f64);
        for (&g, &w) in got.iter().zip(&want) {
            let d = f64::from(g) - f64::from(w);
            signal += f64::from(w).powi(2);
            error += d * d;
            max = max.max(d.abs());
        }
        let peak = want.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        println!(
            "{name:9} peak {peak:.3}, sample SNR {:.1} dB, max sample error {max:.5}",
            db(signal) - db(error)
        );
        reference.insert(name.clone(), encode(&measure(&want)));
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/reference.json");
    std::fs::write(path, Value::Object(reference).to_string()).unwrap();
}
