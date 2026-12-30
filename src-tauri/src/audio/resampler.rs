use rubato::{FastFixedIn, PolynomialDegree, Resampler};

use crate::audio::dsp::TARGET_CHANNELS;
use crate::error::{AppError, AppResult};

/// Fixed chunk size (in stereo frames) processed by the real-time `rubato` resampler.
const DEFAULT_CHUNK_FRAMES: usize = 256;

/// Zero-allocation-in-loop stereo `rubato` streaming resampler.
///
/// Converts arbitrary hardware sample rates (e.g. 44.1 kHz, 96 kHz, 192 kHz) to/from the
/// canonical internal format (48,000 Hz, 32-bit float, interleaved stereo).
/// All scratch planar buffers are pre-allocated once at construction so the audio I/O loop
/// never touches the heap allocator.
pub struct StreamingStereoResampler {
    inner: Option<FastFixedIn<f32>>,
    chunk_frames: usize,
    in_planar: [Vec<f32>; TARGET_CHANNELS],
    out_planar: [Vec<f32>; TARGET_CHANNELS],
    pending_in: Vec<f32>,
    pending_in_len: usize,
    out_interleaved: Vec<f32>,
}

impl StreamingStereoResampler {
    pub fn new(src_rate: u32, dst_rate: u32) -> AppResult<Self> {
        let src = src_rate.max(8_000);
        let dst = dst_rate.max(8_000);

        if src == dst {
            return Ok(Self {
                inner: None,
                chunk_frames: DEFAULT_CHUNK_FRAMES,
                in_planar: [Vec::new(), Vec::new()],
                out_planar: [Vec::new(), Vec::new()],
                pending_in: Vec::new(),
                pending_in_len: 0,
                out_interleaved: Vec::new(),
            });
        }

        let ratio = f64::from(dst) / f64::from(src);
        let chunk_frames = DEFAULT_CHUNK_FRAMES;
        let resampler = FastFixedIn::<f32>::new(
            ratio,
            1.1,
            PolynomialDegree::Cubic,
            chunk_frames,
            TARGET_CHANNELS,
        )
        .map_err(|e| {
            AppError::Audio(format!(
                "Falha ao inicializar resampler rubato ({src} Hz -> {dst} Hz): {e}"
            ))
        })?;

        let max_out_frames = resampler.output_frames_max().max(chunk_frames * 4);
        let pending_cap = chunk_frames * 8 * TARGET_CHANNELS;
        let out_cap = max_out_frames * 8 * TARGET_CHANNELS;

        Ok(Self {
            inner: Some(resampler),
            chunk_frames,
            in_planar: [vec![0.0_f32; chunk_frames], vec![0.0_f32; chunk_frames]],
            out_planar: [
                vec![0.0_f32; max_out_frames],
                vec![0.0_f32; max_out_frames],
            ],
            pending_in: vec![0.0_f32; pending_cap],
            pending_in_len: 0,
            out_interleaved: vec![0.0_f32; out_cap],
        })
    }

    #[inline]
    pub fn is_passthrough(&self) -> bool {
        self.inner.is_none()
    }

    /// Processes interleaved stereo `f32` samples and invokes `on_output` with resampled
    /// interleaved stereo `f32` slices without heap allocation.
    pub fn process_interleaved<F>(&mut self, input: &[f32], mut on_output: F)
    where
        F: FnMut(&[f32]),
    {
        if input.is_empty() {
            return;
        }
        let Some(resampler) = self.inner.as_mut() else {
            on_output(input);
            return;
        };

        let chunk_samples = self.chunk_frames * TARGET_CHANNELS;
        let mut cursor = 0usize;

        while cursor < input.len() {
            let space = self.pending_in.len().saturating_sub(self.pending_in_len);
            if space == 0 {
                // Defensive flush if caller passed an unexpectedly huge burst
                self.pending_in_len = 0;
            }
            let take = (input.len() - cursor).min(self.pending_in.len() - self.pending_in_len);
            self.pending_in[self.pending_in_len..self.pending_in_len + take]
                .copy_from_slice(&input[cursor..cursor + take]);
            self.pending_in_len += take;
            cursor += take;

            while self.pending_in_len >= chunk_samples {
                // De-interleave into pre-allocated planar buffers
                for frame in 0..self.chunk_frames {
                    let base = frame * TARGET_CHANNELS;
                    self.in_planar[0][frame] = self.pending_in[base];
                    self.in_planar[1][frame] = self.pending_in[base + 1];
                }

                // Shift remaining pending input samples to front
                let remaining = self.pending_in_len - chunk_samples;
                if remaining > 0 {
                    self.pending_in
                        .copy_within(chunk_samples..self.pending_in_len, 0);
                }
                self.pending_in_len = remaining;

                let in_slices: [&[f32]; TARGET_CHANNELS] =
                    [&self.in_planar[0][..], &self.in_planar[1][..]];
                let (out0, out1) = self.out_planar.split_at_mut(1);
                let mut out_slices: [&mut [f32]; TARGET_CHANNELS] =
                    [&mut out0[0][..], &mut out1[0][..]];

                if let Ok((_, out_frames)) =
                    resampler.process_into_buffer(&in_slices, &mut out_slices, None)
                {
                    let out_samples = (out_frames * TARGET_CHANNELS).min(self.out_interleaved.len());
                    let capped_frames = out_samples / TARGET_CHANNELS;
                    for frame in 0..capped_frames {
                        let base = frame * TARGET_CHANNELS;
                        self.out_interleaved[base] = self.out_planar[0][frame];
                        self.out_interleaved[base + 1] = self.out_planar[1][frame];
                    }
                    if out_samples > 0 {
                        on_output(&self.out_interleaved[..capped_frames * TARGET_CHANNELS]);
                    }
                }
            }
        }
    }
}

/// Offline high-quality `rubato` resampler for decoded files (`decoder.rs`) targeting 48 kHz stereo.
pub fn resample_offline_stereo(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if src_rate == dst_rate || input.len() < TARGET_CHANNELS * 4 || src_rate == 0 || dst_rate == 0 {
        return input.to_vec();
    }

    let Ok(mut resampler) = StreamingStereoResampler::new(src_rate, dst_rate) else {
        return input.to_vec();
    };

    let estimated_frames =
        ((input.len() / TARGET_CHANNELS) as f64 * f64::from(dst_rate) / f64::from(src_rate))
            .ceil() as usize;
    let mut output = Vec::with_capacity((estimated_frames + DEFAULT_CHUNK_FRAMES) * TARGET_CHANNELS);

    resampler.process_interleaved(input, |chunk| {
        output.extend_from_slice(chunk);
    });

    // Pad with one chunk of silence to flush resampler tail cleanly
    let tail_pad = [0.0_f32; DEFAULT_CHUNK_FRAMES * TARGET_CHANNELS];
    resampler.process_interleaved(&tail_pad, |chunk| {
        output.extend_from_slice(chunk);
    });

    let target_len = estimated_frames * TARGET_CHANNELS;
    if output.len() > target_len {
        output.truncate(target_len);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_resampler_passthrough_at_48k() {
        let mut r = StreamingStereoResampler::new(48_000, 48_000).expect("48k passthrough");
        assert!(r.is_passthrough());
        let src = [0.25_f32, -0.25, 0.5, -0.5];
        let mut collected = Vec::new();
        r.process_interleaved(&src, |out| collected.extend_from_slice(out));
        assert_eq!(collected, src);
    }

    #[test]
    fn streaming_resampler_converts_44100_to_48000_accurately() {
        let mut r = StreamingStereoResampler::new(44_100, 48_000).expect("44.1k->48k");
        assert!(!r.is_passthrough());

        // 1 second of 44.1 kHz stereo input -> expect ~48,000 stereo frames out
        let src_frames = 44_100usize;
        let mut input = vec![0.0_f32; src_frames * 2];
        for i in 0..src_frames {
            let s = (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 44_100.0).sin() * 0.5;
            input[i * 2] = s;
            input[i * 2 + 1] = -s;
        }

        let mut out_samples = 0usize;
        for chunk in input.chunks(512) {
            r.process_interleaved(chunk, |out| {
                out_samples += out.len();
            });
        }
        let out_frames = out_samples / 2;
        assert!(
            (47_000..=48_500).contains(&out_frames),
            "expected ~48000 frames, got {out_frames}"
        );
    }
}
