use once_cell::sync::Lazy;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

static INTENSITY: AtomicU32 = AtomicU32::new(0);

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    // Wrapper to allow cpal::Stream to be stored in a global static Mutex
    // On Windows, cpal::Stream is not Send because it may contain COM pointers.
    // We unsafe impl Send because we only use it to keep the stream alive.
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

            let device_name = device.name().unwrap_or_else(|_| "Unknown".to_string());
            println!("Selected audio device for sparkle effect: {}", device_name);

            if device_name.to_lowercase().contains("microphone")
                || device_name.to_lowercase().contains("input")
            {
                eprintln!(
                    "Warning: Default output device '{}' looks like an input device. Loopback might fail.",
                    device_name
                );
            }

            let config = device.default_output_config()?;
            println!("Audio config: {:?}", config);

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
                    "--rate=44100",
                    "--channels=1",
                    "--latency=20ms",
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
                const SAMPLES: usize = 512;
                let mut bytes = [0u8; SAMPLES * 4];
                let mut floats = [0.0f32; SAMPLES];

                while stdout.read_exact(&mut bytes).is_ok() {
                    for (i, chunk) in bytes.chunks_exact(4).enumerate() {
                        floats[i] = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                    }
                    AudioSampler::process_audio(&floats);
                }
                INTENSITY.store(0.0f32.to_bits(), Ordering::Relaxed);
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
        if data.is_empty() {
            return;
        }

        let sum_sq: f32 = data.iter().map(|&sample| sample * sample).sum();
        let rms = (sum_sq / data.len() as f32).sqrt();

        // Smooth the intensity a bit
        let current_bits = INTENSITY.load(Ordering::Relaxed);
        let current = f32::from_bits(current_bits);
        let smoothed = current * 0.8 + rms * 0.2;

        INTENSITY.store(smoothed.to_bits(), Ordering::Relaxed);
    }

    pub fn get_intensity(&self) -> f32 {
        f32::from_bits(INTENSITY.load(Ordering::Relaxed))
    }
}
