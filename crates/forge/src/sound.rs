//! Sound, made here from sines and noise: iron, liquid, wax and a pulse. All of it is short and
//! quiet, and every sound has several takes so that repeating it does not grate.
//!
//! [`play`] never blocks and never fails: without an audio device it does nothing. The first
//! sound opens one stream on a background thread; a few seconds of silence close it again.

use rune::{AudioOutput, AudioOutputSpec, SampleFormat};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use crate::smithy::math::{Dice, mix};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    /// The window appears: a latch lifts, iron rings once.
    Open,
    /// It leaves: the latch falls.
    Close,
    /// The selection moved one row: a tick of liquid.
    Move,
    /// A result was chosen: one drop.
    Accept,
    /// It could not be done: two dull knocks.
    Refuse,
    /// Something with consequences was held to the end: a small low bell.
    Confirm,
    /// A setting was fixed: wax under a stamp.
    Seal,
    /// The heart, lub and dub.
    Beat,
}

impl Sound {
    pub const ALL: [Sound; 8] = [
        Sound::Open,
        Sound::Close,
        Sound::Move,
        Sound::Accept,
        Sound::Refuse,
        Sound::Confirm,
        Sound::Seal,
        Sound::Beat,
    ];

    /// How many takes of it there are.
    pub const fn takes(self) -> u32 {
        match self {
            Sound::Move => 7,
            Sound::Accept | Sound::Beat => 4,
            _ => 3,
        }
    }

    /// Loudest sample, of 1.0.
    const fn peak(self) -> f32 {
        match self {
            Sound::Move => 0.045,
            Sound::Beat => 0.10,
            Sound::Open | Sound::Close => 0.13,
            Sound::Accept => 0.12,
            Sound::Seal | Sound::Refuse => 0.15,
            Sound::Confirm => 0.16,
        }
    }

    const fn seconds(self) -> f32 {
        match self {
            Sound::Open => 0.55,
            Sound::Close => 0.24,
            Sound::Move => 0.05,
            Sound::Accept => 0.20,
            Sound::Refuse => 0.30,
            Sound::Confirm => 1.30,
            Sound::Seal => 0.32,
            Sound::Beat => 0.42,
        }
    }
}

pub const RATE: u32 = 48_000;
/// Silence after which the device is given back.
const IDLE: Duration = Duration::from_secs(3);

static ON: AtomicBool = AtomicBool::new(true);
static LEVEL: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// The switch in settings. Off also silences what is sounding.
pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
}
pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}
/// Overall level, 0..=1.
pub fn set_level(level: f32) {
    if level.is_finite() {
        LEVEL.store(level.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

/// Plays `sound` now, over whatever else is sounding. Returns at once.
pub fn play(sound: Sound) {
    static DESK: OnceLock<Mutex<Sender<Sound>>> = OnceLock::new();
    if !enabled() || rune::is_headless() {
        return;
    }
    let desk = DESK.get_or_init(|| {
        let (tx, rx) = channel();
        // If the thread cannot start, `rx` is dropped and sends fail quietly.
        let _ = std::thread::Builder::new().name("sound".into()).spawn(move || attend(&rx, open));
        Mutex::new(tx)
    });
    if let Ok(desk) = desk.try_lock() {
        let _ = desk.send(sound);
    }
}

struct Voice {
    take: Arc<[f32]>,
    at: usize,
}
type Mixer = Arc<Mutex<Vec<Voice>>>;

fn open(mixer: &Mixer) -> Option<AudioOutput> {
    AudioOutput::open(spec(mixer)).ok()
}

fn spec(mixer: &Mixer) -> AudioOutputSpec {
    let mixer = mixer.clone();
    AudioOutputSpec::new(SampleFormat::F32, RATE, 2)
        .app_name("Bloodshed")
        .stream_name("Interface")
        .target_latency(Duration::from_millis(12))
        .on_render(move |out, _| {
            if let Ok(mut voices) = mixer.lock() {
                blend(&mut voices, out);
            }
            // Always the whole buffer: silence is part of the stream until it closes.
            out.len() / 2
        })
}

/// Adds every voice into an interleaved stereo buffer and drops the ones that are over.
fn blend(voices: &mut Vec<Voice>, out: &mut [f32]) {
    let level = if enabled() { f32::from_bits(LEVEL.load(Ordering::Relaxed)) } else { 0.0 };
    for v in voices.iter_mut() {
        for (frame, s) in out.as_chunks_mut::<2>().0.iter_mut().zip(&v.take[v.at..]) {
            frame[0] += s * level;
            frame[1] += s * level;
        }
        v.at = (v.at + out.len() / 2).min(v.take.len());
    }
    voices.retain(|v| v.at < v.take.len());
    for s in out {
        *s = s.clamp(-0.5, 0.5);
    }
}

/// The sound thread: sleeps until asked, keeps a stream only while there is something to hear.
fn attend<O>(asked: &Receiver<Sound>, open: impl Fn(&Mixer) -> Option<O>) {
    let mixer: Mixer = Arc::default();
    let mut takes: std::collections::HashMap<(Sound, u32), Arc<[f32]>> = std::collections::HashMap::new();
    let mut dice = Dice::new(1922);
    let mut last = [u32::MAX; Sound::ALL.len()];
    let mut stream: Option<O> = None;
    loop {
        let sound = if stream.is_some() {
            match asked.recv_timeout(IDLE) {
                Ok(s) => s,
                Err(RecvTimeoutError::Timeout) => {
                    if mixer.lock().is_ok_and(|m| m.is_empty()) {
                        stream = None;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match asked.recv() {
                Ok(s) => s,
                Err(_) => return,
            }
        };
        // Never the same take twice running.
        let slot = &mut last[sound as usize];
        let mut take = (dice.roll() * sound.takes() as f32) as u32 % sound.takes();
        if take == *slot {
            take = (take + 1) % sound.takes();
        }
        *slot = take;
        let samples = takes.entry((sound, take)).or_insert_with(|| synth(sound, take).into()).clone();
        if let Ok(mut m) = mixer.lock() {
            // Held keys must not pile up into a roar.
            if sound == Sound::Move && m.len() > 3 {
                continue;
            }
            m.push(Voice { take: samples, at: 0 });
        }
        if stream.is_none() {
            stream = open(&mixer);
            if stream.is_none()
                && let Ok(mut m) = mixer.lock()
            {
                m.clear();
            }
        }
    }
}

/// A struck solid: partials at `(ratio, level, seconds)` over `base`.
fn ring(t: f32, base: f32, partials: &[(f32, f32, f32)]) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    partials.iter().map(|&(r, a, d)| a * (TAU * base * r * t).sin() * (-t / d).exp()).sum()
}

/// A soft blow: a sine whose pitch falls as it dies.
fn thud(t: f32, from: f32, to: f32, fall: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let phase = to * t + (from - to) * fall * (1.0 - (-t / fall).exp());
    (TAU * phase).sin() * (-t / decay).exp() * (t / 0.002).min(1.0)
}

/// A bubble closing under a surface: pitch rises as it shrinks.
fn drop(t: f32, from: f32, rise: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let phase = from * (t + rise * t * t * 0.5);
    (TAU * phase).sin() * (-t / decay).exp() * (t / 0.0015).min(1.0)
}

/// Iron bar, free at both ends: the ratios of a real bar, not of a string.
const BAR: [(f32, f32, f32); 5] =
    [(1.0, 1.0, 0.16), (2.756, 0.55, 0.10), (5.404, 0.32, 0.055), (8.933, 0.16, 0.030), (13.34, 0.07, 0.016)];
/// A small bell: hum, prime, flat third, fifth, octave.
const BELL: [(f32, f32, f32); 6] = [
    (0.5, 0.55, 0.62),
    (1.0, 1.0, 0.44),
    (1.183, 0.50, 0.34),
    (1.506, 0.28, 0.24),
    (2.0, 0.34, 0.20),
    (2.73, 0.12, 0.10),
];

/// One take, mono at [`RATE`].
pub fn synth(sound: Sound, take: u32) -> Vec<f32> {
    let mut dice = Dice::new(0x5eed + sound as u32 * 131 + take * 17);
    let n = (sound.seconds() * RATE as f32) as usize;
    let tune = dice.between(0.955, 1.045);
    let (a, b, c) = (dice.roll(), dice.roll(), dice.roll());
    // Two one-pole filters make dark noise for breath, wax and scrape.
    let (mut low, mut lower, mut soft) = (0.0f32, 0.0f32, 0.0f32);
    let mut crackle = 0.0f32;
    let mut out: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let white = dice.roll() * 2.0 - 1.0;
            low += (white - low) * 0.22;
            lower += (low - lower) * 0.05;
            soft += (low - soft) * 0.25;
            let breath = low - lower;
            match sound {
                Sound::Open => {
                    let lift = ring(t, 610.0 * tune, &BAR) * 0.20 * (1.0 - (-t / 0.001).exp());
                    let body = thud(t - 0.028 - a * 0.008, 150.0 * tune, 64.0, 0.030, 0.090);
                    let latch = ring(t - 0.030, 418.0 * tune, &BAR) * 0.34;
                    let air = breath * 0.35 * (-(t - 0.11).powi(2) / 0.006).exp();
                    lift + body + latch + air
                }
                Sound::Close => {
                    let latch = ring(t, 372.0 * tune, &BAR) * 0.30 * (-t / 0.05).exp();
                    let set =
                        ring(t - 0.052 - a * 0.010, 296.0 * tune, &BAR) * 0.36 * (-(t - 0.052) / 0.05).exp().min(1.0);
                    latch + set + thud(t - 0.052, 128.0 * tune, 52.0, 0.022, 0.055)
                }
                Sound::Move => {
                    drop(t, mix(430.0, 640.0, a) * tune, mix(9.0, 24.0, b), 0.0085) + 0.25 * breath * (-t / 0.004).exp()
                }
                Sound::Accept => {
                    drop(t, 300.0 * tune, 16.0, 0.030)
                        + 0.55 * drop(t - 0.034 - a * 0.010, 520.0 * tune, 21.0, 0.022)
                        + 0.8 * thud(t, 120.0, 60.0, 0.02, 0.05)
                }
                Sound::Refuse => {
                    let knock = |s: f32, f: f32| {
                        thud(s, 132.0 * f, 70.0 * f, 0.016, 0.042)
                            + ring(s, 188.0 * f, &BAR) * 0.28 * (-s.max(0.0) / 0.03).exp()
                    };
                    knock(t, tune) + 0.8 * knock(t - 0.105 - a * 0.012, tune * 0.944)
                }
                Sound::Confirm => {
                    let strike = 1.0 - (-t / 0.003).exp();
                    ring(t, 233.0 * tune, &BELL) * strike
                        + 0.35 * ring(t, 233.0 * tune * 1.0045, &BELL) * strike
                        + 0.6 * thud(t, 110.0, 58.0, 0.03, 0.10)
                }
                Sound::Seal => {
                    // Wax gives in small breaks while the stamp goes down.
                    if t < 0.13 && dice.roll() < 0.0016 {
                        crackle = dice.between(0.3, 0.9);
                    }
                    crackle *= 0.985;
                    let press = (soft - lower) * 1.7 * (t / 0.05).min(1.0) * (-(t - 0.05).max(0.0) / 0.045).exp();
                    press + 1.4 * crackle * soft + 0.9 * thud(t - 0.095 - b * 0.012, 98.0 * tune, 50.0, 0.025, 0.070)
                }
                Sound::Beat => {
                    // The octave above is what a small speaker can say of it.
                    let lub =
                        thud(t, 74.0 * tune, 46.0, 0.040, 0.060) + 0.50 * thud(t, 148.0 * tune, 94.0, 0.036, 0.042);
                    let dub = thud(t - 0.17, 92.0 * tune, 58.0, 0.030, 0.040)
                        + 0.55 * thud(t - 0.17, 184.0 * tune, 118.0, 0.026, 0.030);
                    lub + 0.62 * dub + lower * 0.25 * (-t / 0.05).exp() * c
                }
            }
        })
        .collect();
    // No offset, no clicks at either end, a known peak.
    let mean = out.iter().sum::<f32>() / n as f32;
    let tail = (0.012 * RATE as f32).min(n as f32 * 0.3);
    for (i, s) in out.iter_mut().enumerate() {
        *s = (*s - mean) * ((n - 1 - i) as f32 / tail).min(1.0) * (i as f32 / 24.0).min(1.0);
    }
    let top = out.iter().fold(1e-6f32, |m, s| m.max(s.abs()));
    let gain = sound.peak() / top;
    out.iter_mut().for_each(|s| *s *= gain);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_take_is_quiet_clean_and_its_own() {
        for sound in Sound::ALL {
            let all: Vec<_> = (0..sound.takes()).map(|t| synth(sound, t)).collect();
            assert!(all.len() >= 3);
            for (i, s) in all.iter().enumerate() {
                assert!(s.iter().all(|v| v.is_finite()));
                let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(peak > 0.02 && peak < 0.2, "{sound:?} peaks at {peak}");
                assert_eq!((s[0], *s.last().unwrap()), (0.0, 0.0), "{sound:?} clicks");
                let mean = s.iter().sum::<f32>() / s.len() as f32;
                assert!(mean.abs() < 2e-4, "{sound:?} has an offset of {mean}");
                let jump = s.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
                assert!(jump < 0.05, "{sound:?} cracks: {jump} between two samples");
                // It has died away before it is cut off.
                let end = s[s.len() * 92 / 100..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
                assert!(end < peak * 0.12, "{sound:?} is cut short: {end} of {peak}");
                assert!(all[..i].iter().all(|o| o != s), "{sound:?} repeats a take");
            }
        }
    }

    #[test]
    fn voices_add_up_and_leave() {
        let one: Arc<[f32]> = vec![0.1; 6].into();
        let mut v = vec![Voice { take: one.clone(), at: 0 }, Voice { take: one, at: 3 }];
        let mut out = [0.0; 8];
        blend(&mut v, &mut out);
        assert_eq!(out, [0.2, 0.2, 0.2, 0.2, 0.2, 0.2, 0.1, 0.1]);
        assert_eq!(v.len(), 1);
        blend(&mut v, &mut [0.0; 8]);
        assert!(v.is_empty());
    }

    #[test]
    fn one_stream_opens_late_and_no_device_is_no_error() {
        use std::sync::atomic::AtomicUsize;
        let opened = Arc::new(AtomicUsize::new(0));
        for device in [true, false] {
            opened.store(0, Ordering::SeqCst);
            let (tx, rx) = channel();
            let seen = opened.clone();
            let desk = std::thread::spawn(move || {
                attend(&rx, |_| {
                    seen.fetch_add(1, Ordering::SeqCst);
                    device.then_some(())
                });
            });
            std::thread::sleep(Duration::from_millis(20));
            assert_eq!(opened.load(Ordering::SeqCst), 0, "opened before anything was asked");
            for s in [Sound::Open, Sound::Move, Sound::Close] {
                tx.send(s).unwrap();
            }
            std::mem::drop(tx);
            desk.join().expect("the sound thread must not panic");
            assert_eq!(opened.load(Ordering::SeqCst), if device { 1 } else { 3 });
        }
    }
}
