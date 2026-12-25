use crate::audio_sampler::AudioSampler;
use crate::effects::Effect;
use crate::led_driver::{Color, LedController, NUM_ZONES};
use std::time::{Duration, Instant};

const ZONE_COORDS: [(f32, f32); NUM_ZONES] = [
    (0.0, 0.0),  (1.0, 0.0),  (2.0, 0.0),  (3.0, 0.0),  (4.0, 0.0),  (5.0, 0.0),
    (6.0, 0.0),  (7.0, 0.0),  (8.0, 0.0),  (9.0, 0.0),  (10.0, 0.0), (11.0, 0.0),
    (12.0, 0.0), (13.0, 0.0), (14.0, 0.0), (15.0, 0.0), (16.0, 0.0), (17.0, 0.0),
    (18.0, 0.0), (19.0, 0.0), (20.0, 0.0), (21.0, 0.0), (22.0, 0.0), (23.0, 0.0),
];
const CENTER_X: f32 = 11.5;
const CENTER_Y: f32 = 0.0;
const TRAVEL_DURATION: f32 = 0.50; // 500 ms across half-keyboard
const MAX_RADIUS: f32 = 12.5;
const SIGMA: f32 = 1.6;
const TWO_SIGMA_SQ: f32 = 2.0 * SIGMA * SIGMA;
const LERP_FACTOR: f32 = 0.35;
const HID_INTERVAL: Duration = Duration::from_nanos(33_333_333); // Fixed 30 FPS

struct Ripple {
    start_time: f32,
    peak_intensity: f32,
    hue: f32,
}

pub struct AudioSparkleRainbowEffect {
    sampler: AudioSampler,
    sensitivity: f32,
    base_density: f32,
    rainbow_speed: f32,
    ripples: Vec<Ripple>,
    smoothed_rgb: [(f32, f32, f32); NUM_ZONES],
    last_hid_write: Option<Instant>,
}

impl AudioSparkleRainbowEffect {
    pub fn new(
        sampler: AudioSampler,
        sensitivity: f32,
        base_density: f32,
        rainbow_speed: f32,
    ) -> Self {
        AudioSparkleRainbowEffect {
            sampler,
            sensitivity,
            base_density,
            rainbow_speed,
            ripples: Vec::new(),
            smoothed_rgb: [(0.0, 0.0, 0.0); NUM_ZONES],
            last_hid_write: None,
        }
    }
}

impl Effect for AudioSparkleRainbowEffect {
    fn start(&mut self) {
        self.ripples.clear();
        self.smoothed_rgb = [(0.0, 0.0, 0.0); NUM_ZONES];
        self.last_hid_write = None;
        let _ = self.sampler.drain_bass_beats();
    }

    fn update(&mut self, controller: &mut LedController, time: f32, _delta: f32) {
        // 1. Audio only spawns new decoupled Ripple(start_time, peak_intensity) objects
        for strength in self.sampler.drain_bass_beats() {
            let peak_intensity = (strength * self.sensitivity.clamp(0.4, 2.5)).clamp(0.3, 1.0);
            self.ripples.push(Ripple {
                start_time: time,
                peak_intensity,
                hue: (time * self.rainbow_speed * 140.0) % 360.0,
            });
        }
        if self.ripples.len() > 6 {
            let excess = self.ripples.len() - 6;
            self.ripples.drain(0..excess);
        }

        self.ripples.retain(|r| time - r.start_time < TRAVEL_DURATION);

        // Lock USB HID writes to a fixed 30 FPS loop
        let now = Instant::now();
        if let Some(last) = self.last_hid_write {
            if now.duration_since(last) < HID_INTERVAL {
                return;
            }
        }
        self.last_hid_write = Some(now);

        let bg_level = (0.06 + self.base_density * 0.08).clamp(0.05, 0.10);

        for i in 0..NUM_ZONES {
            let (zx, zy) = ZONE_COORDS[i];
            let dx = zx - CENTER_X;
            let dy = zy - CENTER_Y;
            let dist = (dx * dx + dy * dy).sqrt();

            let base_hue =
                ((i as f32 / NUM_ZONES as f32) * 360.0 + time * self.rainbow_speed * 60.0) % 360.0;
            let bg = Color::from_hsv(base_hue, 1.0, 1.0);

            let mut r_max = bg.r as f32 * bg_level;
            let mut g_max = bg.g as f32 * bg_level;
            let mut b_max = bg.b as f32 * bg_level;

            for r in &self.ripples {
                let age = (time - r.start_time).max(0.0);
                let progress = (age / TRAVEL_DURATION).clamp(0.0, 1.0);
                let radius = progress * MAX_RADIUS;
                let diff = dist - radius;
                let ring = (-(diff * diff) / TWO_SIGMA_SQ).exp();
                let fade = (1.0 - progress).powf(1.4);
                let val = (r.peak_intensity * ring * fade).clamp(0.0, 1.0);

                if val > 0.005 {
                    let hue = (r.hue + dist * 14.0) % 360.0;
                    let c = Color::from_hsv(hue, 0.95, 1.0);
                    r_max = r_max.max(c.r as f32 * val);
                    g_max = g_max.max(c.g as f32 * val);
                    b_max = b_max.max(c.b as f32 * val);
                }
            }

            let (pr, pg, pb) = self.smoothed_rgb[i];
            let sr = pr + (r_max - pr) * LERP_FACTOR;
            let sg = pg + (g_max - pg) * LERP_FACTOR;
            let sb = pb + (b_max - pb) * LERP_FACTOR;
            self.smoothed_rgb[i] = (sr, sg, sb);

            controller.set_zone(
                i,
                Color::new(
                    sr.round().clamp(0.0, 255.0) as u8,
                    sg.round().clamp(0.0, 255.0) as u8,
                    sb.round().clamp(0.0, 255.0) as u8,
                ),
            );
        }

        let _ = controller.flush_buffered();
    }

    fn name(&self) -> &str {
        "Audio Sparkle Rainbow"
    }
}
