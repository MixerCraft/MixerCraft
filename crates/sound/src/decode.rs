//! Reading sound files into memory and summarising them for the waveform picture.

use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// More than this many samples (about 11 minutes of stereo at 48 kHz) is too much to hold for a soundboard.
const MAX_SAMPLES: usize = 64_000_000;

/// A decoded sound: interleaved 32-bit samples.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub rate: u32,
    pub channels: usize,
    pub data: Vec<f32>,
}

impl Sound {
    /// Number of samples per channel.
    pub fn frames(&self) -> usize {
        self.data.len() / self.channels.max(1)
    }

    /// Length of the sound.
    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate.max(1) as f32
    }

    /// The loudest point in each of `buckets` equal slices of the sound, 0.0 to 1.0, for drawing.
    pub fn waveform(&self, buckets: usize) -> Vec<f32> {
        let frames = self.frames();
        let ch = self.channels.max(1);
        if frames == 0 || buckets == 0 {
            return vec![0.0; buckets];
        }
        (0..buckets)
            .map(|b| {
                let (a, z) = (
                    b * frames / buckets,
                    ((b + 1) * frames / buckets).max(b * frames / buckets + 1),
                );
                let mut peak = 0.0_f32;
                for f in a..z.min(frames) {
                    for c in 0..ch {
                        peak = peak.max(self.data[f * ch + c].abs());
                    }
                }
                peak.min(1.0)
            })
            .collect()
    }
}

/// Read and decode a sound file.
pub fn load(path: &Path) -> Result<Sound, String> {
    let file =
        std::fs::File::open(path).map_err(|e| format!("Can't open the file (details: {e})"))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| {
            "this isn't a sound file MixerCraft can read (try WAV, MP3, FLAC, OGG or M4A)"
                .to_string()
        })?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or("The file has no audio in it")?
        .clone();
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Can't decode this audio (details: {e})"))?;
    let mut sound = Sound {
        rate: track.codec_params.sample_rate.unwrap_or(44_100),
        channels: track.codec_params.channels.map_or(2, |c| c.count()),
        data: Vec::new(),
    };
    let mut buffer: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(_)) | Err(SymError::ResetRequired) => break,
            Err(e) => return Err(format!("Can't read the file (details: {e})")),
        };
        if packet.track_id() != track.id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                sound.rate = spec.rate;
                sound.channels = spec.channels.count();
                let buf = buffer.get_or_insert_with(|| {
                    SampleBuffer::<f32>::new(decoded.capacity() as u64, spec)
                });
                buf.copy_interleaved_ref(decoded);
                sound.data.extend_from_slice(buf.samples());
                if sound.data.len() > MAX_SAMPLES {
                    return Err("This sound is too long for a soundboard".into());
                }
            }
            // A damaged packet is skipped.
            Err(SymError::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if sound.data.is_empty() {
        return Err("The file has no audio in it".into());
    }
    Ok(sound)
}

/// Make a short tone file for tests.
#[cfg(test)]
pub(crate) fn write_test_wav(path: &Path, rate: u32, channels: u16, seconds: f32) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    let frames = (rate as f32 * seconds) as usize;
    for f in 0..frames {
        // A tone that gets louder, so the waveform has a shape to check.
        let level = f as f32 / frames as f32;
        let v = ((f as f32 * 0.05).sin() * level * 30_000.0) as i16;
        for _ in 0..channels {
            w.write_sample(v).unwrap();
        }
    }
    w.finalize().unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_file_loads_and_summarises() {
        let dir = std::env::temp_dir().join("MixerCraft-sound-test-decode");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("tone.wav");
        write_test_wav(&file, 22_050, 2, 1.0);
        let s = load(&file).unwrap();
        assert_eq!((s.rate, s.channels), (22_050, 2));
        assert!((s.seconds() - 1.0).abs() < 0.01);
        let wave = s.waveform(10);
        assert_eq!(wave.len(), 10);
        assert!(wave[9] > wave[1], "it gets louder: {wave:?}");
    }

    #[test]
    fn things_that_are_not_sounds_are_refused_politely() {
        let dir = std::env::temp_dir().join("MixerCraft-sound-test-decode");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("notes.txt");
        std::fs::write(&file, "hello").unwrap();
        assert!(load(&file).is_err());
        assert!(load(&dir.join("missing.wav")).is_err());
    }
}
