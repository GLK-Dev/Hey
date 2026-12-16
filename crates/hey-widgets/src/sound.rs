// Copyright (c) Vitaly Golik (mjojo)

//! Procedural UI sound cues and the zero-asset micro-synthesizer.
//!
//! Widgets and [`crate::Ui`] post [`SoundCue`]s (glass ticks, soft mechanical detents, liquid snap
//! tones) whose gain and pitch follow the real interaction speed (slider step rate, spring
//! velocity). Cues are opt-in ([`crate::Ui::set_sound`]) and silenced automatically under OS mute
//! ([`crate::Ui::set_os_muted`]) or `prefers-reduced-motion`. The app drains them with
//! [`crate::Ui::drain_sound_cues`] and, with the `sound` feature, renders them to mono PCM via
//! [`SoundSynth`] for any audio backend (the `0.6.0` `SoundSink` will consume the same cues).

use std::cell::{Cell, RefCell};

/// Timbre of a [`SoundCue`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SoundKind {
    /// Bright glass tick (button activation): inharmonic free-bar modes.
    Tick,
    /// Soft mechanical detent (slider steps, scroll notches): filtered noise burst plus a low body mode.
    Detent,
    /// Liquid snap (icon morphs, glass clusters merging): upward pitch glide with a fast decay.
    Snap,
    /// Two-mode switch click; `on` sounds higher than off.
    Toggle {
        /// New state of the switch.
        on: bool,
    },
    /// Plucked waveguide string (Karplus-Strong), for confirmations.
    Pluck,
}

/// One UI sound event. `velocity` scales loudness and brightness, `pitch` transposes in semitones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundCue {
    /// Timbre.
    pub kind: SoundKind,
    /// Interaction intensity `0.0..=1.0` (gesture speed, spring velocity).
    pub velocity: f32,
    /// Transposition in semitones (step rate raises pitch); clamped to `-24..=24` when rendered.
    pub pitch: f32,
}

impl SoundCue {
    /// Cue of `kind` at medium velocity and native pitch.
    pub fn new(kind: SoundKind) -> Self {
        Self { kind, velocity: 0.6, pitch: 0.0 }
    }
    /// Glass tick.
    pub fn tick() -> Self {
        Self::new(SoundKind::Tick)
    }
    /// Mechanical detent.
    pub fn detent() -> Self {
        Self::new(SoundKind::Detent)
    }
    /// Liquid snap.
    pub fn snap() -> Self {
        Self::new(SoundKind::Snap)
    }
    /// Switch click.
    pub fn toggle(on: bool) -> Self {
        Self::new(SoundKind::Toggle { on })
    }
    /// Plucked string.
    pub fn pluck() -> Self {
        Self::new(SoundKind::Pluck)
    }
    /// Sets the intensity (clamped to `0.0..=1.0`; non-finite becomes `0.6`).
    pub fn with_velocity(mut self, v: f32) -> Self {
        self.velocity = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.6 };
        self
    }
    /// Sets the transposition in semitones (non-finite becomes `0`).
    pub fn with_pitch(mut self, semitones: f32) -> Self {
        self.pitch = if semitones.is_finite() { semitones.clamp(-24.0, 24.0) } else { 0.0 };
        self
    }
    /// Maps a spring/gesture speed (units per second) onto velocity, saturating at `full_speed`.
    pub fn with_speed(self, speed: f32, full_speed: f32) -> Self {
        let v = if full_speed > 0.0 { (speed.abs() / full_speed).min(1.0) } else { 1.0 };
        self.with_velocity(0.2 + 0.8 * v)
    }
}

/// Shared cue queue and mute policy, kept across `Env` rebuilds (theme changes).
#[derive(Default)]
pub(crate) struct SoundBus {
    pub(crate) enabled: Cell<bool>,
    pub(crate) os_muted: Cell<bool>,
    pub(crate) cues: RefCell<Vec<SoundCue>>,
    /// Animation clock (ms) of the last automatic detent, for the step rate.
    pub(crate) last_detent_ms: Cell<Option<f64>>,
}

/// Upper bound on queued cues so an app that never drains them cannot grow memory without limit.
pub(crate) const MAX_QUEUED_CUES: usize = 64;

#[cfg(feature = "sound")]
pub use synth::SoundSynth;

#[cfg(feature = "sound")]
mod synth {
    use super::{SoundCue, SoundKind};
    use std::f32::consts::TAU;

    /// Deterministic zero-asset UI synthesizer: modal (damped sinusoid banks) and waveguide
    /// (Karplus-Strong) voices rendered to mono `f32` PCM in `-1.0..=1.0`. The same cue and sample
    /// rate always give bit-identical samples on a given platform; noise comes from a fixed-seed LCG.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct SoundSynth {
        sample_rate: u32,
        gain: f32,
    }

    impl Default for SoundSynth {
        fn default() -> Self {
            Self::new(48_000)
        }
    }

    struct Lcg(u32);
    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0
        }
    }

    impl SoundSynth {
        /// Synth at `sample_rate` Hz (clamped to `8_000..=192_000`) with master gain `0.5`.
        pub fn new(sample_rate: u32) -> Self {
            Self { sample_rate: sample_rate.clamp(8_000, 192_000), gain: 0.5 }
        }

        /// Sets the master gain (clamped to `0.0..=1.0`).
        pub fn with_gain(mut self, gain: f32) -> Self {
            self.gain = if gain.is_finite() { gain.clamp(0.0, 1.0) } else { 0.5 };
            self
        }

        /// Output sample rate in Hz.
        pub fn sample_rate(&self) -> u32 {
            self.sample_rate
        }

        /// Duration of a cue's voice in seconds.
        pub fn duration_s(kind: SoundKind) -> f32 {
            match kind {
                SoundKind::Tick => 0.06,
                SoundKind::Detent => 0.035,
                SoundKind::Snap => 0.09,
                SoundKind::Toggle { .. } => 0.05,
                SoundKind::Pluck => 0.25,
            }
        }

        /// Renders one cue to mono PCM. Gain follows `velocity` (`0.25..=1.0` of master), pitch
        /// follows `pitch` semitones and, for modal voices, velocity slightly brightens the upper
        /// modes. A 1.5 ms attack and a 4 ms release ramp avoid clicks; output is clamped.
        pub fn render(&self, cue: &SoundCue) -> Vec<f32> {
            let sr = self.sample_rate as f32;
            let n = (Self::duration_s(cue.kind) * sr).round() as usize;
            let v = if cue.velocity.is_finite() { cue.velocity.clamp(0.0, 1.0) } else { 0.6 };
            let p = if cue.pitch.is_finite() { cue.pitch.clamp(-24.0, 24.0) } else { 0.0 };
            let ratio = 2f32.powf(p / 12.0);
            let amp = self.gain * (0.25 + 0.75 * v);
            let mut out = match cue.kind {
                SoundKind::Tick => {
                    modal(n, sr, 2400.0 * ratio, &[(1.0, 1.0, 0.018), (2.756, 0.45 + 0.3 * v, 0.010), (5.404, 0.2 + 0.25 * v, 0.006)])
                }
                SoundKind::Toggle { on } => {
                    let f = if on { 1500.0 } else { 1100.0 } * ratio;
                    modal(n, sr, f, &[(1.0, 1.0, 0.012), (2.4, 0.35 + 0.2 * v, 0.007)])
                }
                SoundKind::Detent => detent(n, sr, ratio, v),
                SoundKind::Snap => snap(n, sr, ratio),
                SoundKind::Pluck => pluck(n, sr, 330.0 * ratio, v),
            };
            let attack = (0.0015 * sr).max(1.0);
            let release = (0.004 * sr).max(1.0);
            for (i, s) in out.iter_mut().enumerate() {
                let a = (i as f32 / attack).min(1.0);
                let r = ((n - 1 - i) as f32 / release).min(1.0);
                *s = (*s * amp * a * r).clamp(-1.0, 1.0);
            }
            out
        }

        /// Renders and mixes several cues starting together (sum, then clamped).
        pub fn render_mix(&self, cues: &[SoundCue]) -> Vec<f32> {
            let mut mix: Vec<f32> = Vec::new();
            for c in cues {
                let s = self.render(c);
                if s.len() > mix.len() {
                    mix.resize(s.len(), 0.0);
                }
                for (m, x) in mix.iter_mut().zip(s) {
                    *m += x;
                }
            }
            for m in &mut mix {
                *m = m.clamp(-1.0, 1.0);
            }
            mix
        }
    }

    /// Sum of exponentially damped sinusoids `(frequency ratio, amplitude, decay seconds)`, normalized.
    fn modal(n: usize, sr: f32, f0: f32, modes: &[(f32, f32, f32)]) -> Vec<f32> {
        let nyq = sr * 0.45;
        let norm: f32 = modes.iter().map(|m| m.1).sum::<f32>().max(1e-6);
        (0..n)
            .map(|i| {
                let t = i as f32 / sr;
                modes
                    .iter()
                    .filter(|(r, _, _)| f0 * r < nyq)
                    .map(|&(r, a, tau)| a * (-t / tau).exp() * (TAU * f0 * r * t).sin())
                    .sum::<f32>()
                    / norm
            })
            .collect()
    }

    fn detent(n: usize, sr: f32, ratio: f32, v: f32) -> Vec<f32> {
        let mut rng = Lcg(0x5EED_D37E);
        // One-pole low-pass; brighter (higher cutoff) with velocity.
        let fc = (900.0 + 2600.0 * v) * ratio;
        let k = 1.0 - (-TAU * fc / sr).exp();
        let mut lp = 0.0;
        (0..n)
            .map(|i| {
                let t = i as f32 / sr;
                lp += k * (rng.next() - lp);
                let noise = lp * (-t / 0.004).exp();
                let body = 0.6 * (-t / 0.012).exp() * (TAU * 180.0 * ratio * t).sin();
                (noise * 1.6 + body) / 1.6
            })
            .collect()
    }

    fn snap(n: usize, sr: f32, ratio: f32) -> Vec<f32> {
        // Exponential glide 600 -> 1400 Hz over 25 ms; phase is accumulated so the sweep stays continuous.
        let mut phase = 0.0f32;
        (0..n)
            .map(|i| {
                let t = i as f32 / sr;
                let f = (600.0 + 800.0 * (1.0 - (-t / 0.025).exp())) * ratio;
                phase = (phase + TAU * f / sr) % TAU;
                (-t / 0.03).exp() * phase.sin()
            })
            .collect()
    }

    fn pluck(n: usize, sr: f32, f0: f32, v: f32) -> Vec<f32> {
        let len = ((sr / f0.max(20.0)).round() as usize).max(2);
        let mut rng = Lcg(0x0B1A_57E5);
        let mut line: Vec<f32> = (0..len).map(|_| rng.next()).collect();
        // Softer plucks start with a smoothed excitation (fewer high partials).
        if v < 0.5 {
            for i in 1..len {
                line[i] = 0.5 * (line[i] + line[i - 1]);
            }
        }
        let damp = 0.996;
        let mut out = Vec::with_capacity(n);
        let mut idx = 0;
        for _ in 0..n {
            let next = (idx + 1) % len;
            let y = line[idx];
            line[idx] = damp * 0.5 * (line[idx] + line[next]);
            out.push(y);
            idx = next;
        }
        out
    }
}

#[cfg(all(test, feature = "sound"))]
mod tests {
    use super::*;

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0f32, |m, x| m.max(x.abs()))
    }

    fn zero_crossings(s: &[f32]) -> usize {
        s.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count()
    }

    #[test]
    fn rendering_is_deterministic_and_bounded() {
        let synth = SoundSynth::new(48_000);
        for kind in [SoundKind::Tick, SoundKind::Detent, SoundKind::Snap, SoundKind::Toggle { on: true }, SoundKind::Pluck] {
            let cue = SoundCue::new(kind).with_velocity(1.0);
            let a = synth.render(&cue);
            assert_eq!(a, synth.render(&cue), "{kind:?}");
            assert_eq!(a.len(), (SoundSynth::duration_s(kind) * 48_000.0).round() as usize);
            assert!(peak(&a) <= 1.0 && peak(&a) > 0.01, "{kind:?} peak {}", peak(&a));
            assert_eq!(a[0], 0.0, "attack ramp starts silent");
            assert!(a.last().unwrap().abs() < 1e-3, "release ramp ends silent");
        }
    }

    #[test]
    fn velocity_and_pitch_modulate() {
        let synth = SoundSynth::default();
        let soft = synth.render(&SoundCue::tick().with_velocity(0.0));
        let hard = synth.render(&SoundCue::tick().with_velocity(1.0));
        assert!(peak(&hard) > peak(&soft) * 2.0);
        let low = synth.render(&SoundCue::toggle(true));
        let high = synth.render(&SoundCue::toggle(true).with_pitch(12.0));
        assert!(zero_crossings(&high) > zero_crossings(&low) * 3 / 2);
        assert!(zero_crossings(&synth.render(&SoundCue::toggle(true))) > zero_crossings(&synth.render(&SoundCue::toggle(false))));
        let mix = synth.render_mix(&[SoundCue::tick(), SoundCue::pluck()]);
        assert_eq!(mix.len(), synth.render(&SoundCue::pluck()).len());
        assert!(peak(&mix) <= 1.0);
    }

    #[test]
    fn cue_builders_sanitize() {
        let c = SoundCue::snap().with_velocity(f32::NAN).with_pitch(f32::INFINITY);
        assert_eq!((c.velocity, c.pitch), (0.6, 0.0));
        assert_eq!(SoundCue::detent().with_speed(1000.0, 500.0).velocity, 1.0);
        assert!((SoundCue::detent().with_speed(0.0, 500.0).velocity - 0.2).abs() < 1e-6);
    }
}
