use std::fs::File;
use std::io::Cursor;
use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::audio::{TARGET_CHANNELS, TARGET_SAMPLE_RATE};
use crate::error::{AppError, AppResult};

/// Decoded audio standardized to 48,000 Hz, 32-bit float, stereo interleaved (L, R).
#[derive(Debug, Clone)]
pub struct DecodedAudio {
    /// Interleaved stereo samples `[L0, R0, L1, R1, ...]` at `TARGET_SAMPLE_RATE`.
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: usize,
    pub duration_ms: u64,
}

impl DecodedAudio {
    /// Total number of stereo frames.
    #[inline]
    pub fn frame_count(&self) -> usize {
        self.samples.len() / TARGET_CHANNELS
    }
}

/// Decodes a local audio file (`.mp3`, `.wav`, `.ogg`, `.flac`, etc.) into
/// standardized 48,000 Hz stereo f32 PCM samples.
pub fn decode_file(path: &Path) -> AppResult<DecodedAudio> {
    let file = File::open(path).map_err(|e| {
        AppError::io(
            format!("Falha ao abrir arquivo de áudio '{}'", path.display()),
            e,
        )
    })?;

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(&ext.to_ascii_lowercase());
    }

    decode_media_source(Box::new(file), hint)
}

/// Decodes audio bytes directly from RAM (used for remote MyInstants preview streaming).
pub fn decode_bytes(bytes: Vec<u8>, extension_hint: Option<&str>) -> AppResult<DecodedAudio> {
    let mut hint = Hint::new();
    if let Some(ext) = extension_hint {
        hint.with_extension(ext);
    }

    decode_media_source(Box::new(Cursor::new(bytes)), hint)
}

/// Fast header probe to obtain track duration in milliseconds without full PCM decoding.
pub fn probe_duration_ms(path: &Path) -> Option<u64> {
    let file = File::open(path).ok()?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(&ext.to_ascii_lowercase());
    }

    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?;

    let format = probed.format;
    let track = format.default_track().or_else(|| {
        format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
    })?;

    let params = &track.codec_params;
    if let (Some(n_frames), Some(sample_rate)) = (params.n_frames, params.sample_rate) {
        if sample_rate > 0 {
            return Some((n_frames * 1000) / u64::from(sample_rate));
        }
    }

    None
}

fn decode_media_source(source: Box<dyn MediaSource>, hint: Hint) -> AppResult<DecodedAudio> {
    let mss = MediaSourceStream::new(source, Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| {
            AppError::Audio(format!("Formato de áudio não suportado ou corrompido: {e}"))
        })?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .or_else(|| {
            format
                .tracks()
                .iter()
                .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        })
        .ok_or_else(|| {
            AppError::Audio("Nenhuma faixa de áudio válida encontrada no arquivo.".to_string())
        })?;

    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| AppError::Audio(format!("Falha ao inicializar decodificador: {e}")))?;

    let mut source_rate: Option<u32> = track.codec_params.sample_rate;
    let mut stereo_samples: Vec<f32> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => {
                if !stereo_samples.is_empty() {
                    break;
                }
                return Err(AppError::Audio(format!(
                    "Erro ao ler pacote de áudio: {err}"
                )));
            }
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                source_rate = Some(spec.rate);
                let src_channels = spec.channels.count().max(1);

                let needs_new_buf = match &sample_buf {
                    Some(buf) => buf.capacity() < decoded.capacity(),
                    None => true,
                };
                if needs_new_buf {
                    sample_buf = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
                }

                if let Some(buf) = sample_buf.as_mut() {
                    buf.copy_interleaved_ref(decoded);
                    let raw = buf.samples();

                    // Normalize channel layout to 2-channel stereo interleaved (L, R)
                    match src_channels {
                        1 => {
                            stereo_samples.reserve(raw.len() * 2);
                            for &s in raw {
                                stereo_samples.push(s);
                                stereo_samples.push(s);
                            }
                        }
                        2 => {
                            stereo_samples.extend_from_slice(raw);
                        }
                        n => {
                            let frames = raw.len() / n;
                            stereo_samples.reserve(frames * 2);
                            for frame in 0..frames {
                                let base = frame * n;
                                stereo_samples.push(raw[base]);
                                stereo_samples.push(raw[base + 1]);
                            }
                        }
                    }
                }
            }
            Err(SymphoniaError::DecodeError(_)) => {
                // Tolerate single corrupted frames inside MP3/OGG streams
                continue;
            }
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(err) => {
                if !stereo_samples.is_empty() {
                    break;
                }
                return Err(AppError::Audio(format!(
                    "Erro durante decodificação de áudio: {err}"
                )));
            }
        }
    }

    if stereo_samples.is_empty() {
        return Err(AppError::Audio(
            "O arquivo de áudio não contém amostras decodificáveis.".to_string(),
        ));
    }

    let src_rate = source_rate.unwrap_or(TARGET_SAMPLE_RATE);
    let final_samples = if src_rate == TARGET_SAMPLE_RATE {
        stereo_samples
    } else {
        resample_stereo_linear(&stereo_samples, src_rate, TARGET_SAMPLE_RATE)
    };

    let frames = final_samples.len() / TARGET_CHANNELS;
    let duration_ms = (frames as u64 * 1000) / u64::from(TARGET_SAMPLE_RATE);

    Ok(DecodedAudio {
        samples: final_samples,
        sample_rate: TARGET_SAMPLE_RATE,
        channels: TARGET_CHANNELS,
        duration_ms,
    })
}

/// High-speed linear resampler converting interleaved stereo f32 PCM to `dst_rate` (48,000 Hz).
fn resample_stereo_linear(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    let src_frames = input.len() / TARGET_CHANNELS;
    if src_frames < 2 || src_rate == 0 || dst_rate == 0 {
        return input.to_vec();
    }

    let ratio = f64::from(src_rate) / f64::from(dst_rate);
    let dst_frames = ((src_frames as f64) / ratio).ceil() as usize;
    let mut output = Vec::with_capacity(dst_frames * TARGET_CHANNELS);

    for out_idx in 0..dst_frames {
        let src_pos = out_idx as f64 * ratio;
        let idx0 = (src_pos.floor() as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (src_pos - idx0 as f64) as f32;

        let l0 = input[idx0 * 2];
        let r0 = input[idx0 * 2 + 1];
        let l1 = input[idx1 * 2];
        let r1 = input[idx1 * 2 + 1];

        output.push(l0 + (l1 - l0) * frac);
        output.push(r0 + (r1 - r0) * frac);
    }

    output
}
