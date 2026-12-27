mod stereo;

use std::mem;

use super::graph::{Graph, Link, Plugin, Port, Source};
use super::rack::{Band, BandDynamics, BandShape, Dynamics, Effect};

const BUTTERWORTH_Q: f64 = 0.707;
const HARMONICS: [(&str, f64); 4] = [
    ("Fundamental magnitude", 0.0),
    ("2nd harmonic magnitude", 1.0),
    ("3rd harmonic magnitude", 0.6),
    ("4th harmonic magnitude", 0.3),
];
const MILLISECONDS_PER_SECOND: f64 = 1000.0;
const MIXER_INPUTS: [&str; 3] = ["In 1", "In 2", "In 3"];
const GATE_KEY_LOW_HZ: f64 = 80.0;
const GATE_KEY_HIGH_HZ: f64 = 12_000.0;
const LEVELER_RATIO: f64 = 8.0;
const LEVELER_ATTACK_MS: f64 = 20.0;
const DE_ESSER_ATTACK_MS: f64 = 1.0;
const DE_ESSER_RELEASE_MS: f64 = 60.0;
const VOICE_GRACE_MS: f64 = 200.0;

const STEREO_COMPRESSOR: Source = Source::Ladspa {
    file: "sc4_1882",
    label: "sc4",
};
const MONO_COMPRESSOR: Source = Source::Ladspa {
    file: "sc4m_1916",
    label: "sc4m",
};
const LIMITER: Source = Source::Ladspa {
    file: "fast_lookahead_limiter_1913",
    label: "fastLookaheadLimiter",
};
const HARMONIC_GENERATOR: Source = Source::Ladspa {
    file: "harmonic_gen_1220",
    label: "harmonicGen",
};
const GATE: Source = Source::Ladspa {
    file: "gate_1410",
    label: "gate",
};
const NOISE_SUPPRESSOR: Source = Source::Ladspa {
    file: "librnnoise_ladspa",
    label: "noise_suppressor_mono",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Channels {
    Stereo,
    Mono,
}

impl Channels {
    fn suffixes(self) -> &'static [&'static str] {
        match self {
            Channels::Stereo => &["l", "r"],
            Channels::Mono => &["m"],
        }
    }
}

fn from_db(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

struct Biquad {
    label: &'static str,
    controls: Vec<(&'static str, f64)>,
    count: usize,
}

impl Biquad {
    fn split(label: &'static str, freq: f64, count: usize) -> Biquad {
        Biquad {
            label,
            controls: vec![("Freq", freq), ("Q", BUTTERWORTH_Q)],
            count,
        }
    }

    fn of_band(band: &Band) -> Biquad {
        let (label, count) = match band.shape {
            BandShape::Bell => ("bq_peaking", 1),
            BandShape::LowShelf => ("bq_lowshelf", 1),
            BandShape::HighShelf => ("bq_highshelf", 1),
            BandShape::HighPass => ("bq_highpass", 2),
            BandShape::LowPass => ("bq_lowpass", 2),
            BandShape::Notch => ("bq_notch", 1),
        };
        Biquad {
            label,
            controls: vec![("Freq", band.freq), ("Q", band.q), ("Gain", band.gain)],
            count,
        }
    }
}

#[derive(Clone, Copy)]
enum Layer {
    Below,
    Above,
}

fn compressor_controls(dynamics: &Dynamics) -> Vec<(&'static str, f64)> {
    vec![
        ("Attack time (ms)", dynamics.attack),
        ("Release time (ms)", dynamics.release),
        ("Threshold level (dB)", dynamics.threshold),
        ("Ratio (1:n)", dynamics.ratio),
        ("Knee radius (dB)", dynamics.knee),
        ("Makeup gain (dB)", dynamics.makeup),
    ]
}

fn band_controls(band: &BandDynamics) -> Vec<(&'static str, f64)> {
    vec![
        ("Attack time (ms)", band.attack),
        ("Release time (ms)", band.release),
        ("Threshold level (dB)", band.threshold),
        ("Ratio (1:n)", band.ratio),
        ("Makeup gain (dB)", band.makeup),
    ]
}

pub(super) struct Builder {
    channels: Channels,
    plugins: Vec<Plugin>,
    links: Vec<Link>,
    inputs: Vec<Port>,
    taps: Vec<Port>,
}

impl Builder {
    pub(super) fn new(channels: Channels) -> Builder {
        let mut builder = Builder {
            channels,
            plugins: Vec::new(),
            links: Vec::new(),
            inputs: Vec::new(),
            taps: Vec::new(),
        };
        for suffix in channels.suffixes() {
            let node = builder.add(format!("in_{suffix}"), Source::Builtin("copy"), Vec::new());
            builder.inputs.push(Port::of(&node, "In"));
            builder.taps.push(Port::of(&node, "Out"));
        }
        builder
    }

    pub(super) fn finish(self) -> Graph {
        Graph {
            plugins: self.plugins,
            links: self.links,
            inputs: self.inputs,
            outputs: self.taps,
        }
    }

    fn add(&mut self, name: String, source: Source, controls: Vec<(&'static str, f64)>) -> String {
        self.plugins.push(Plugin {
            name: name.clone(),
            source,
            controls,
        });
        name
    }

    fn link(&mut self, from: Port, to: Port) {
        self.links.push(Link { from, to });
    }

    fn biquads(&mut self, name: &str, filter: &Biquad, from: Port) -> Port {
        let mut tap = from;
        for index in 0..filter.count {
            let node = self.add(
                format!("{name}{index}"),
                Source::Builtin(filter.label),
                filter.controls.clone(),
            );
            self.link(tap, Port::of(&node, "In"));
            tap = Port::of(&node, "Out");
        }
        tap
    }

    fn each_channel(
        &mut self,
        prefix: &str,
        mut through: impl FnMut(&mut Builder, &str, Port) -> Port,
    ) {
        for (index, suffix) in self.channels.suffixes().iter().enumerate() {
            let tap = self.taps[index].clone();
            self.taps[index] = through(self, &format!("{prefix}_{suffix}"), tap);
        }
    }

    fn mono_plugin(&mut self, prefix: &str, source: Source, controls: &[(&'static str, f64)]) {
        self.each_channel(prefix, |builder, name, tap| {
            let node = builder.add(name.to_string(), source, controls.to_vec());
            builder.link(tap, Port::of(&node, "Input"));
            Port::of(&node, "Output")
        });
    }

    fn gain(&mut self, prefix: &str, gains: &[f64]) {
        let gains = gains.to_vec();
        let mut index = 0;
        self.each_channel(prefix, |builder, name, tap| {
            let node = builder.add(
                name.to_string(),
                Source::Builtin("linear"),
                vec![("Mult", gains[index])],
            );
            index += 1;
            builder.link(tap, Port::of(&node, "In"));
            Port::of(&node, "Out")
        });
    }

    fn linked_dynamics(&mut self, name: String, controls: Vec<(&'static str, f64)>) {
        let (source, ports): (Source, &[(&str, &str)]) = match self.channels {
            Channels::Stereo => (
                STEREO_COMPRESSOR,
                &[
                    ("Left input", "Left output"),
                    ("Right input", "Right output"),
                ],
            ),
            Channels::Mono => (MONO_COMPRESSOR, &[("Input", "Output")]),
        };
        self.through_one(name, source, controls, ports);
    }

    fn through_one(
        &mut self,
        name: String,
        source: Source,
        controls: Vec<(&'static str, f64)>,
        ports: &[(&'static str, &'static str)],
    ) {
        let node = self.add(name, source, controls);
        let taps = mem::take(&mut self.taps);
        let kept = taps.len();
        for (tap, (port, _)) in taps.into_iter().zip(ports) {
            self.link(tap, Port::of(&node, port));
        }
        self.taps = ports
            .iter()
            .take(kept)
            .map(|(_, port)| Port::of(&node, port))
            .collect();
    }

    pub(super) fn input_level(&mut self, boost_db: f64) {
        let level = from_db(boost_db);
        self.gain("boost", &vec![level; self.taps.len()]);
    }

    pub(super) fn balance(&mut self, balance: f64) {
        if self.channels == Channels::Stereo {
            self.gain("balance", &[1.0 - balance.max(0.0), 1.0 + balance.min(0.0)]);
        }
    }

    pub(super) fn effect(&mut self, prefix: &str, effect: &Effect) {
        match effect {
            Effect::Width { side } => self.width(prefix, *side),
            Effect::Bass { amount, up_to } => {
                self.harmonic_layer(prefix, *amount, *up_to, Layer::Below);
            }
            Effect::Exciter { amount, from } => {
                self.harmonic_layer(prefix, *amount, *from, Layer::Above);
            }
            Effect::Equalizer { input, bands } => self.equalizer(prefix, *input, bands),
            Effect::Compressor(dynamics) => {
                self.linked_dynamics(prefix.to_string(), compressor_controls(dynamics));
            }
            Effect::Multiband {
                low_until,
                high_from,
                bands,
            } => self.multiband(prefix, *low_until, *high_from, bands),
            Effect::Limiter {
                input,
                ceiling,
                release,
            } => self.through_one(
                prefix.to_string(),
                LIMITER,
                vec![
                    ("Input gain (dB)", *input),
                    ("Limit (dB)", *ceiling),
                    ("Release time (s)", release / MILLISECONDS_PER_SECOND),
                ],
                &[("Input 1", "Output 1"), ("Input 2", "Output 2")],
            ),
            Effect::Gate {
                threshold,
                attack,
                hold,
                release,
                range,
            } => self.gate(prefix, [*threshold, *attack, *hold, *release, *range]),
            Effect::Noise { threshold } => self.mono_plugin(
                prefix,
                NOISE_SUPPRESSOR,
                &[
                    ("VAD Threshold (%)", *threshold),
                    ("VAD Grace Period (ms)", VOICE_GRACE_MS),
                ],
            ),
            Effect::Leveler {
                target,
                boost,
                speed,
            } => self.leveler(prefix, *target, *boost, *speed),
            Effect::DeEsser {
                from,
                threshold,
                ratio,
            } => self.de_esser(prefix, *from, *threshold, *ratio),
        }
    }

    fn gate(&mut self, prefix: &str, [threshold, attack, hold, release, range]: [f64; 5]) {
        self.mono_plugin(
            prefix,
            GATE,
            &[
                ("LF key filter (Hz)", GATE_KEY_LOW_HZ),
                ("HF key filter (Hz)", GATE_KEY_HIGH_HZ),
                ("Threshold (dB)", threshold),
                ("Attack (ms)", attack),
                ("Hold (ms)", hold),
                ("Decay (ms)", release),
                ("Range (dB)", range),
            ],
        );
    }

    fn leveler(&mut self, prefix: &str, target: f64, boost: f64, speed: f64) {
        self.linked_dynamics(
            prefix.to_string(),
            vec![
                ("Attack time (ms)", LEVELER_ATTACK_MS),
                ("Release time (ms)", speed),
                ("Threshold level (dB)", target),
                ("Ratio (1:n)", LEVELER_RATIO),
                ("Makeup gain (dB)", boost),
            ],
        );
    }

    fn harmonic_layer(&mut self, prefix: &str, amount_db: f64, split: f64, layer: Layer) {
        let pick = Biquad::split(
            match layer {
                Layer::Below => "bq_lowpass",
                Layer::Above => "bq_highpass",
            },
            split,
            2,
        );
        let above = Biquad::split("bq_highpass", split, 2);
        self.each_channel(prefix, |builder, side, dry| {
            let picked = builder.biquads(&format!("{side}_pick"), &pick, dry.clone());
            let generator = builder.add(
                format!("{side}_harmonics"),
                HARMONIC_GENERATOR,
                HARMONICS.to_vec(),
            );
            builder.link(picked, Port::of(&generator, "Input"));
            let overtones = builder.biquads(
                &format!("{side}_above"),
                &above,
                Port::of(&generator, "Output"),
            );
            let mix = builder.add(
                format!("{side}_mix"),
                Source::Builtin("mixer"),
                vec![("Gain 1", 1.0), ("Gain 2", from_db(amount_db))],
            );
            builder.link(dry, Port::of(&mix, "In 1"));
            builder.link(overtones, Port::of(&mix, "In 2"));
            Port::of(&mix, "Out")
        });
    }

    fn equalizer(&mut self, prefix: &str, input_db: f64, bands: &[Band]) {
        let filters: Vec<Biquad> = bands.iter().map(Biquad::of_band).collect();
        self.each_channel(prefix, |builder, side, tap| {
            let level = builder.add(
                format!("{side}_in"),
                Source::Builtin("linear"),
                vec![("Mult", from_db(input_db))],
            );
            builder.link(tap, Port::of(&level, "In"));
            let mut tap = Port::of(&level, "Out");
            for (number, filter) in filters.iter().enumerate() {
                tap = builder.biquads(&format!("{side}_band{number}_"), filter, tap);
            }
            tap
        });
    }

    fn split_taps(&mut self, prefix: &str, splits: &[(&str, Biquad)]) -> Vec<Vec<Port>> {
        let mut out = vec![Vec::new(); splits.len()];
        for (index, suffix) in self.channels.suffixes().iter().enumerate() {
            let input = self.taps[index].clone();
            for (band, (name, filter)) in splits.iter().enumerate() {
                let tap = self.biquads(&format!("{prefix}_{suffix}_{name}"), filter, input.clone());
                out[band].push(tap);
            }
        }
        out
    }

    fn sum_into_taps(&mut self, prefix: &str, bands: Vec<Vec<Port>>) {
        let mut sums = Vec::new();
        for suffix in self.channels.suffixes() {
            sums.push(self.add(
                format!("{prefix}_sum_{suffix}"),
                Source::Builtin("mixer"),
                Vec::new(),
            ));
        }
        for (number, outs) in bands.into_iter().enumerate() {
            for (out, sum) in outs.into_iter().zip(&sums) {
                self.link(out, Port::of(sum, MIXER_INPUTS[number]));
            }
        }
        self.taps = sums.iter().map(|sum| Port::of(sum, "Out")).collect();
    }

    fn compressed(
        &mut self,
        name: String,
        taps: Vec<Port>,
        controls: Vec<(&'static str, f64)>,
    ) -> Vec<Port> {
        self.taps = taps;
        self.linked_dynamics(name, controls);
        mem::take(&mut self.taps)
    }

    fn multiband(
        &mut self,
        prefix: &str,
        low_until: f64,
        high_from: f64,
        bands: &[BandDynamics; 3],
    ) {
        let below_low = Biquad::split("bq_lowpass", low_until, 2);
        let above_low = Biquad::split("bq_highpass", low_until, 2);
        let below_high = Biquad::split("bq_lowpass", high_from, 2);
        let above_high = Biquad::split("bq_highpass", high_from, 2);
        let phase_of_high = Biquad::split("bq_allpass", high_from, 1);
        let mut band_taps: [Vec<Port>; 3] = Default::default();
        for (index, suffix) in self.channels.suffixes().iter().enumerate() {
            let side = format!("{prefix}_{suffix}");
            let input = self.taps[index].clone();
            let low = self.biquads(&format!("{side}_low"), &below_low, input.clone());
            let low = self.biquads(&format!("{side}_low_phase"), &phase_of_high, low);
            let rest = self.biquads(&format!("{side}_rest"), &above_low, input);
            let middle = self.biquads(&format!("{side}_middle"), &below_high, rest.clone());
            let high = self.biquads(&format!("{side}_high"), &above_high, rest);
            for (taps, tap) in band_taps.iter_mut().zip([low, middle, high]) {
                taps.push(tap);
            }
        }
        let mut outs = Vec::new();
        for (number, (band, taps)) in bands.iter().zip(band_taps).enumerate() {
            outs.push(if band.on {
                self.compressed(format!("{prefix}_band{number}"), taps, band_controls(band))
            } else {
                taps
            });
        }
        self.sum_into_taps(prefix, outs);
    }

    fn de_esser(&mut self, prefix: &str, from: f64, threshold: f64, ratio: f64) {
        let bands = self.split_taps(
            prefix,
            &[
                ("body", Biquad::split("bq_lowpass", from, 2)),
                ("hiss", Biquad::split("bq_highpass", from, 2)),
            ],
        );
        let [body, hiss]: [Vec<Port>; 2] = bands.try_into().expect("two bands were split");
        let tamed = self.compressed(
            format!("{prefix}_tame"),
            hiss,
            vec![
                ("Attack time (ms)", DE_ESSER_ATTACK_MS),
                ("Release time (ms)", DE_ESSER_RELEASE_MS),
                ("Threshold level (dB)", threshold),
                ("Ratio (1:n)", ratio),
            ],
        );
        self.sum_into_taps(prefix, vec![body, tamed]);
    }
}
