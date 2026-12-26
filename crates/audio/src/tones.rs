// SPDX-License-Identifier: MIT
//! The phone's own ringtone and alarm, made here: struck notes that fade.

use std::f32::consts::TAU;

const RATE: u32 = 48_000;

/// What rings, and for how long before it starts again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone { Call, Alarm }

impl Tone {
    pub const ALL: [Tone; 2] = [Tone::Call, Tone::Alarm];
    pub fn file(self) -> &'static str { match self { Tone::Call => "ring.wav", Tone::Alarm => "alarm.wav" } }
    /// When each note starts and its pitch, in Hz.
    fn notes(self) -> (&'static [(f32, f32)], f32) {
        match self {
            Tone::Call => (&[(0.0, 659.26), (0.18, 783.99), (0.36, 987.77), (0.54, 1318.5), (0.9, 987.77), (1.08, 1318.5)], 3.0),
            Tone::Alarm => (&[(0.0, 880.0), (0.15, 880.0), (0.3, 1174.7), (0.6, 880.0), (0.75, 880.0), (0.9, 1174.7)], 1.5),
        }
    }
    /// A whole WAV file: one channel, 16 bits.
    pub fn wav(self) -> Vec<u8> {
        let (notes, long) = self.notes();
        let mut sound = vec![0f32; (long * RATE as f32) as usize];
        for (start, pitch) in notes {
            let first = (start * RATE as f32) as usize;
            for (n, to) in sound[first..].iter_mut().enumerate() {
                let t = n as f32 / RATE as f32;
                // Struck in 4 ms, gone after a second; the overtones sooner.
                let body = (TAU * pitch * t).sin() + 0.35 * (-6.0 * t).exp() * (TAU * pitch * 2.0 * t).sin() + 0.2 * (-14.0 * t).exp() * (TAU * pitch * 4.0 * t).sin();
                *to += body * (t / 0.004).min(1.0) * (-5.0 * t).exp();
            }
        }
        // The end is silent, so that the next round starts without a click.
        let (all, end) = (sound.len(), RATE as usize / 50);
        for (n, to) in sound[all - end..].iter_mut().enumerate() { *to *= 1.0 - n as f32 / end as f32 }
        let loudest = sound.iter().fold(0f32, |most, s| most.max(s.abs()));
        let size = all as u32 * 2;
        let mut out = Vec::with_capacity(44 + size as usize);
        out.extend(b"RIFF");
        out.extend((36 + size).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        for n in [1u16, 1] { out.extend(n.to_le_bytes()) }
        for n in [RATE, RATE * 2] { out.extend(n.to_le_bytes()) }
        for n in [2u16, 16] { out.extend(n.to_le_bytes()) }
        out.extend(b"data");
        out.extend(size.to_le_bytes());
        for s in sound { out.extend(((s / loudest * 0.8 * f32::from(i16::MAX)) as i16).to_le_bytes()) }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_files_that_start_and_end_in_silence() {
        for tone in Tone::ALL {
            let wav = tone.wav();
            let size = |at: usize| u32::from_le_bytes(wav[at..at + 4].try_into().unwrap()) as usize;
            assert_eq!((&wav[..4], &wav[8..16], size(4), size(40)), (&b"RIFF"[..], &b"WAVEfmt "[..], wav.len() - 8, wav.len() - 44));
            let samples: Vec<i16> = wav[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let loudest = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
            assert!((25_000..27_000).contains(&loudest), "{loudest}");
            assert!(samples[0].abs() < 50 && samples[samples.len() - 1].abs() < 50);
        }
    }
}
