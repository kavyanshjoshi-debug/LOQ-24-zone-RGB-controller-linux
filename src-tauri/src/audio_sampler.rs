use once_cell::sync::Lazy;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Instant;

const SAMPLE_RATE: f32 = 48_000.0;
const HOP_SIZE: usize = 512;
const FFT_SIZE: usize = 1024;
const HOP_DT: f32 = HOP_SIZE as f32 / SAMPLE_RATE; // ~0.01067s
const ROLLING_ALPHA: f32 = HOP_DT / 0.7; // 0.7s rolling average
const BASS_COOLDOWN_MS: u128 = 350;
const HIGH_COOLDOWN_MS: u128 = 90;
const BASS_NOISE_FLOOR: f32 = 0.004;
const HIGH_NOISE_FLOOR: f32 = 0.002;

static INTENSITY: AtomicU32 = AtomicU32::new(0);
static HIGH_TRANSIENT: AtomicU32 = AtomicU32::new(0);
static BASS_BEATS: Lazy<Mutex<Vec<f32>>> = Lazy::new(|| Mutex::new(Vec::new()));
static STATE: Lazy<Mutex<FftDetector>> = Lazy::new(|| Mutex::new(FftDetector::new()));

#[derive(Clone, Copy)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    #[inline]
    fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }
    #[inline]
    fn mag(self) -> f32 {
        (self.re * self.re + self.im * self.im).sqrt()
    }
}

fn fft_radix2(buf: &mut [Complex]) {
    let n = buf.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = -2.0 * PI / len as f32;
        let wlen = Complex::new(angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let mut w = Complex::new(1.0, 0.0);
            for k in 0..half {
                let u = buf[start + k];
                let t = buf[start + k + half];
                let v = Complex::new(t.re * w.re - t.im * w.im, t.re * w.im + t.im * w.re);
                buf[start + k] = Complex::new(u.re + v.re, u.im + v.im);
                buf[start + k + half] = Complex::new(u.re - v.re, u.im - v.im);
                w = Complex::new(w.re * wlen.re - w.im * wlen.im, w.re * wlen.im + w.im * wlen.re);
            }
        }
        len <<= 1;
    }
}

struct FftDetector {
    ring: [f32; FFT_SIZE],
    window: [f32; FFT_SIZE],
    prev_mags: [f32; FFT_SIZE / 2],
    bass_avg: f32,
    high_avg: f32,
    last_bass_beat: Option<Instant>,
    last_high_hit: Option<Instant>,
}

impl FftDetector {
    fn new() -> Self {
        let mut window = [0.0f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos());
        }
        Self {
            ring: [0.0; FFT_SIZE],
            window,
            prev_mags: [0.0; FFT_SIZE / 2],
            bass_avg: 0.0,
            high_avg: 0.0,
            last_bass_beat: None,
            last_high_hit: None,
        }
    }

    fn push_samples(&mut self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        // Shift ring buffer and append new hop samples
        let shift = samples.len().min(FFT_SIZE);
        self.ring.copy_within(shift..FFT_SIZE, 0);
        self.ring[FFT_SIZE - shift..].copy_from_slice(&samples[samples.len() - shift..]);

        // Compute RMS for overall level
        let sum_sq: f32 = samples.iter().map(|&s| s * s).sum();
        let rms = (sum_sq / samples.len() as f32).sqrt();
        let level = if rms < 0.0015 { 0.0 } else { rms };
        let prev_int = f32::from_bits(INTENSITY.load(Ordering::Relaxed));
        let next_int = if level > prev_int {
            prev_int * 0.25 + level * 0.75
        } else {
            prev_int * 0.85 + level * 0.15
        };
        INTENSITY.store(next_int.to_bits(), Ordering::Relaxed);

        // Run 1024-point Hann-windowed FFT (46.875 Hz/bin at 48kHz)
        let mut fft_buf = [Complex::new(0.0, 0.0); FFT_SIZE];
        for i in 0..FFT_SIZE {
            fft_buf[i].re = self.ring[i] * self.window[i];
        }
        fft_radix2(&mut fft_buf);

        let inv_n = 1.0 / FFT_SIZE as f32;

        // Bass band: 40–150 Hz -> bins 1..=3 (46.9 Hz .. 140.6 Hz)
        let mut bass_energy = 0.0f32;
        let mut bass_flux = 0.0f32;
        for bin in 1..=3 {
            let mag = fft_buf[bin].mag() * inv_n;
            bass_energy += mag;
            bass_flux += (mag - self.prev_mags[bin]).max(0.0);
            self.prev_mags[bin] = mag;
        }
        let bass_metric = bass_energy * 0.55 + bass_flux * 0.45;

        // High-frequency transient band: 2–6 kHz -> bins 43..=128
        let mut high_flux = 0.0f32;
        for bin in 43..=128 {
            let mag = fft_buf[bin].mag() * inv_n;
            high_flux += (mag - self.prev_mags[bin]).max(0.0);
            self.prev_mags[bin] = mag;
        }

        // 0.7s rolling averages
        self.bass_avg = self.bass_avg * (1.0 - ROLLING_ALPHA) + bass_metric * ROLLING_ALPHA;
        self.high_avg = self.high_avg * (1.0 - ROLLING_ALPHA) + high_flux * ROLLING_ALPHA;

        let now = Instant::now();

        // Spawn bass ripple only when energy exceeds 1.35x rolling average + 150ms cooldown
        let bass_ready = self
            .last_bass_beat
            .map(|t| now.duration_since(t).as_millis() >= BASS_COOLDOWN_MS)
            .unwrap_or(true);
        if bass_ready && bass_metric > BASS_NOISE_FLOOR && bass_metric > self.bass_avg * 1.35 {
            let ratio = bass_metric / self.bass_avg.max(BASS_NOISE_FLOOR);
            let strength = ((ratio - 1.35) / 1.25 + 0.35).clamp(0.3, 1.0);
            self.last_bass_beat = Some(now);
            if let Ok(mut queue) = BASS_BEATS.lock() {
                queue.push(strength);
                if queue.len() > 8 {
                    queue.remove(0);
                }
            }
        }

        // High-frequency snare/hi-hat transient accent (2–6 kHz)
        let high_ready = self
            .last_high_hit
            .map(|t| now.duration_since(t).as_millis() >= HIGH_COOLDOWN_MS)
            .unwrap_or(true);
        let prev_high = f32::from_bits(HIGH_TRANSIENT.load(Ordering::Relaxed));
        if high_ready && high_flux > HIGH_NOISE_FLOOR && high_flux > self.high_avg * 1.45 {
            let ratio = high_flux / self.high_avg.max(HIGH_NOISE_FLOOR);
            let hit = ((ratio - 1.45) / 1.5 + 0.4).clamp(0.35, 1.0);
            self.last_high_hit = Some(now);
            HIGH_TRANSIENT.store(hit.to_bits(), Ordering::Relaxed);
        } else {
            let decayed = prev_high * 0.78;
            HIGH_TRANSIENT.store(
                (if decayed < 0.01 { 0.0 } else { decayed }).to_bits(),
                Ordering::Relaxed,
            );
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    struct SendStream(cpal::Stream);
    unsafe impl Send for SendStream {}

    static STREAM: Lazy<Mutex<Option<SendStream>>> = Lazy::new(|| Mutex::new(None));

    pub fn ensure_started() -> anyhow::Result<()> {
        let mut stream_lock = STREAM.lock().unwrap();
        if stream_lock.is_none() {
            let host = cpal::default_host();
            let device = host
                .default_output_device()
                .ok_or_else(|| anyhow::anyhow!("No default output device found"))?;
            let config = device.default_output_config()?;
            let err_fn = |err| eprintln!("an error occurred on audio stream: {}", err);

            let stream = match config.sample_format() {
                cpal::SampleFormat::F32 => device.build_input_stream(
                    &config.into(),
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        AudioSampler::process_audio(data);
                    },
                    err_fn,
                    None,
                )?,
                cpal::SampleFormat::I16 => device.build_input_stream(
                    &config.into(),
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        let f32_data: Vec<f32> =
                            data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
                        AudioSampler::process_audio(&f32_data);
                    },
                    err_fn,
                    None,
                )?,
                cpal::SampleFormat::U16 => device.build_input_stream(
                    &config.into(),
                    move |data: &[u16], _: &cpal::InputCallbackInfo| {
                        let f32_data: Vec<f32> = data
                            .iter()
                            .map(|&s| (s as f32 - u16::MAX as f32 / 2.0) / (u16::MAX as f32 / 2.0))
                            .collect();
                        AudioSampler::process_audio(&f32_data);
                    },
                    err_fn,
                    None,
                )?,
                _ => return Err(anyhow::anyhow!("Unsupported sample format")),
            };

            stream.play()?;
            *stream_lock = Some(SendStream(stream));
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::io::Read;
    use std::process::{Child, Command, Stdio};

    static CHILD: Lazy<Mutex<Option<Child>>> = Lazy::new(|| Mutex::new(None));

    pub fn ensure_started() -> anyhow::Result<()> {
        let mut guard = CHILD.lock().unwrap();
        let needs_spawn = match guard.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(Some(_)) | Err(_)),
            None => true,
        };

        if needs_spawn {
            let mut child = Command::new("pw-record")
                .args([
                    "-P",
                    "{ stream.capture.sink = true }",
                    "--raw",
                    "--format=f32",
                    "--rate=48000",
                    "--channels=1",
                    "--latency=10ms",
                    "-",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| anyhow::anyhow!("Failed to spawn pw-record: {e}"))?;

            let mut stdout = child
                .stdout
                .take()
                .ok_or_else(|| anyhow::anyhow!("Failed to capture pw-record stdout"))?;

            std::thread::spawn(move || {
                let mut bytes = [0u8; HOP_SIZE * 4];
                let mut floats = [0.0f32; HOP_SIZE];

                while stdout.read_exact(&mut bytes).is_ok() {
                    for (i, chunk) in bytes.chunks_exact(4).enumerate() {
                        floats[i] = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                    }
                    AudioSampler::process_audio(&floats);
                }
                INTENSITY.store(0.0f32.to_bits(), Ordering::Relaxed);
                HIGH_TRANSIENT.store(0.0f32.to_bits(), Ordering::Relaxed);
            });

            *guard = Some(child);
        }

        Ok(())
    }
}

pub struct AudioSampler;

impl AudioSampler {
    pub fn new() -> anyhow::Result<Self> {
        platform::ensure_started()?;
        Ok(Self)
    }

    pub(crate) fn process_audio(data: &[f32]) {
        if let Ok(mut det) = STATE.lock() {
            for chunk in data.chunks(HOP_SIZE) {
                det.push_samples(chunk);
            }
        }
    }

    pub fn get_intensity(&self) -> f32 {
        f32::from_bits(INTENSITY.load(Ordering::Relaxed))
    }

    pub fn get_high_transient(&self) -> f32 {
        f32::from_bits(HIGH_TRANSIENT.load(Ordering::Relaxed))
    }

    pub fn drain_bass_beats(&self) -> Vec<f32> {
        if let Ok(mut q) = BASS_BEATS.lock() {
            q.drain(..).collect()
        } else {
            Vec::new()
        }
    }
}
