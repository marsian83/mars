use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::cuts::Cuts;
use super::mixer::Mixer;
use super::mixer::Tone;
use super::presses::Input;
use super::presses::Motion;
use super::presses::Press;
use super::sample::CHANNELS;
use super::sample::DecodeError;
use super::sample::RATE_HZ;
use super::sample::decoded_cuts;
use super::voicing::BUTTON_LEFT;
use super::voicing::BUTTON_RIGHT;
use super::voicing::KEY_ENTER;
use super::voicing::KEY_SPACE;
use super::voicing::Pcm;
use super::voicing::Voicing;

const KEY_E: u32 = 18;
const KEY_T: u32 = 20;
const KEY_O: u32 = 24;
const KEY_S: u32 = 31;
const KEY_G: u32 = 34;
const KEY_L: u32 = 38;
const TYPED_KEYS: [u32; 8] = [
    KEY_L, KEY_E, KEY_T, KEY_S, KEY_SPACE, KEY_G, KEY_O, KEY_ENTER,
];
const CLICKED_BUTTONS: [u32; 4] = [BUTTON_LEFT, BUTTON_LEFT, BUTTON_RIGHT, BUTTON_LEFT];
const TAIL_FRAMES: usize = 480;
const MICROS_PER_SECOND: u128 = 1_000_000;
const BYTES_PER_SAMPLE: u16 = 2;
const BITS_PER_SAMPLE: u16 = 16;
const RIFF_HEADER_BYTES: u32 = 36;
const WAV_HEADER_BYTES: usize = 44;
const FMT_CHUNK_BYTES: u32 = 16;
const PCM_FORMAT: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    Keys,
    Clicks,
}

#[derive(Debug, Clone, Copy)]
struct Rhythm {
    shortest_gap: Duration,
    longest_gap: Duration,
    shortest_hold: Duration,
    longest_hold: Duration,
}

const TYPING_RHYTHM: Rhythm = Rhythm {
    shortest_gap: Duration::from_millis(110),
    longest_gap: Duration::from_millis(170),
    shortest_hold: Duration::from_millis(60),
    longest_hold: Duration::from_millis(100),
};

const CLICKING_RHYTHM: Rhythm = Rhythm {
    shortest_gap: Duration::from_millis(220),
    longest_gap: Duration::from_millis(320),
    shortest_hold: Duration::from_millis(70),
    longest_hold: Duration::from_millis(110),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Timed {
    at: Duration,
    press: Press,
}

fn jittered(shortest: Duration, longest: Duration) -> Duration {
    shortest + longest.saturating_sub(shortest).mul_f64(fastrand::f64())
}

fn script(typing: Typing) -> Vec<Timed> {
    let (inputs, rhythm): (Vec<Input>, Rhythm) = match typing {
        Typing::Keys => (TYPED_KEYS.map(Input::Key).to_vec(), TYPING_RHYTHM),
        Typing::Clicks => (CLICKED_BUTTONS.map(Input::Button).to_vec(), CLICKING_RHYTHM),
    };
    let mut timed = Vec::new();
    let mut at = Duration::ZERO;
    for input in inputs {
        let hold = jittered(rhythm.shortest_hold, rhythm.longest_hold);
        for (offset, motion) in [(Duration::ZERO, Motion::Down), (hold, Motion::Up)] {
            timed.push(Timed {
                at: at + offset,
                press: Press { input, motion },
            });
        }
        at += jittered(rhythm.shortest_gap, rhythm.longest_gap);
    }
    timed.sort_by_key(|timed| timed.at);
    timed
}

fn samples_until(at: Duration) -> usize {
    let frames = at.as_micros() * u128::from(RATE_HZ) / MICROS_PER_SECOND;
    usize::try_from(frames).expect("a burst lasts a few seconds") * CHANNELS
}

fn mixed_until(mixer: &mut Mixer, out: &mut Vec<i16>, samples: usize) {
    let start = out.len();
    if samples > start {
        out.resize(samples, 0);
        mixer.fill(&mut out[start..]);
    }
}

fn rendered(cuts: &Cuts<Pcm>, script: &[Timed]) -> Vec<i16> {
    let mut mixer = Mixer::new();
    let mut voicing = Voicing::default();
    let mut out = Vec::new();
    for timed in script {
        mixed_until(&mut mixer, &mut out, samples_until(timed.at));
        if let Some(strike) = voicing.strike(cuts, timed.press) {
            mixer.press(strike.pcm, Tone::varied(strike.gain));
        }
    }
    while !mixer.is_silent() {
        let tail_end = out.len() + TAIL_FRAMES * CHANNELS;
        mixed_until(&mut mixer, &mut out, tail_end);
    }
    out
}

fn wav(pcm: &[i16]) -> Vec<u8> {
    let channels = u16::try_from(CHANNELS).expect("two channels fit in u16");
    let data_bytes = u32::try_from(pcm.len() * usize::from(BYTES_PER_SAMPLE))
        .expect("a burst of a few seconds fits a WAV file");
    let block_bytes = channels * BYTES_PER_SAMPLE;
    let mut file = Vec::with_capacity(pcm.len() * usize::from(BYTES_PER_SAMPLE) + WAV_HEADER_BYTES);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(RIFF_HEADER_BYTES + data_bytes).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&FMT_CHUNK_BYTES.to_le_bytes());
    file.extend_from_slice(&PCM_FORMAT.to_le_bytes());
    file.extend_from_slice(&channels.to_le_bytes());
    file.extend_from_slice(&RATE_HZ.to_le_bytes());
    file.extend_from_slice(&(RATE_HZ * u32::from(block_bytes)).to_le_bytes());
    file.extend_from_slice(&block_bytes.to_le_bytes());
    file.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in pcm {
        file.extend_from_slice(&sample.to_le_bytes());
    }
    file
}

pub async fn burst_wav(cuts: &Cuts<PathBuf>, typing: Typing) -> Result<Vec<u8>, DecodeError> {
    let samples = decoded_cuts(cuts, &[]).await?;
    let pcm = samples.map(|sample| Arc::clone(&sample.pcm));
    Ok(wav(&rendered(&pcm, &script(typing))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn downs(script: &[Timed]) -> Vec<Timed> {
        script
            .iter()
            .filter(|timed| timed.press.motion == Motion::Down)
            .copied()
            .collect()
    }

    #[test]
    fn a_typed_burst_is_eight_keys_with_a_space_and_a_final_enter_at_a_typing_pace() {
        let script = script(Typing::Keys);
        let presses = downs(&script);
        assert_eq!(presses.len(), 8);
        assert_eq!(script.len(), 16, "each key is released");
        let spaces = presses
            .iter()
            .filter(|timed| timed.press.input == Input::Key(KEY_SPACE))
            .count();
        assert_eq!(spaces, 1);
        assert_eq!(presses[7].press.input, Input::Key(KEY_ENTER));
        for pair in presses.windows(2) {
            let gap = pair[1].at.saturating_sub(pair[0].at);
            assert!(
                (TYPING_RHYTHM.shortest_gap..=TYPING_RHYTHM.longest_gap).contains(&gap),
                "{gap:?}"
            );
        }
    }

    #[test]
    fn a_clicked_burst_is_four_clicks_with_releases() {
        let script = script(Typing::Clicks);
        assert_eq!(downs(&script).len(), 4);
        assert_eq!(script.len(), 8);
    }

    #[test]
    fn the_burst_holds_every_strike_and_rings_out() {
        let cut: Pcm = vec![1000; 100 * CHANNELS].into();
        let cuts = Cuts {
            release: vec![Arc::clone(&cut)],
            ..Cuts::single(Arc::clone(&cut))
        };
        let script = script(Typing::Keys);
        let pcm = rendered(&cuts, &script);
        let last = script.last().unwrap().at;
        assert!(pcm.len() >= samples_until(last) + 98 * CHANNELS);
        let mut sounding: Vec<bool> = pcm
            .chunks_exact(CHANNELS)
            .map(|frame| frame[0] != 0)
            .collect();
        sounding.dedup();
        let strikes = sounding.iter().filter(|sounds| **sounds).count();
        assert_eq!(strikes, 16);
    }

    #[test]
    fn the_wav_header_describes_the_samples() {
        let file = wav(&[1, -1, 2, -2]);
        assert_eq!(file.len(), 44 + 8);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()), 44);
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u32::from_le_bytes(file[40..44].try_into().unwrap()), 8);
        assert_eq!(i16::from_le_bytes([file[46], file[47]]), -1);
    }
}
