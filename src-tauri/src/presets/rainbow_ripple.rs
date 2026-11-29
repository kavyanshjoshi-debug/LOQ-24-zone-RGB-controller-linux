use crate::effects::Effect;
use crate::input_handler::KEY_EVENTS;
use crate::led_driver::{Color, LedController, NUM_ZONES};

struct Ripple {
    center: f32,
    start_time: f32,
    hue_offset: f32,
}

pub struct RainbowRippleEffect {
    ripples: Vec<Ripple>,
    speed: f32,
    width: f32,
    lifetime: f32,
}

impl RainbowRippleEffect {
    pub fn new(speed: f32, width: f32, lifetime: f32) -> Self {
        RainbowRippleEffect {
            ripples: Vec::new(),
            speed,
            width,
            lifetime,
        }
    }
}

impl Effect for RainbowRippleEffect {
    fn start(&mut self) {
        self.ripples.clear();
        if let Ok(mut events) = KEY_EVENTS.lock() {
            events.clear();
        }
    }

    fn update(&mut self, controller: &mut LedController, time: f32, _delta: f32) {
        // 1. Consume new key events
        if let Ok(mut events) = KEY_EVENTS.lock() {
            for (idx, zone) in events.drain(..).enumerate() {
                self.ripples.push(Ripple {
                    center: zone as f32,
                    start_time: time,
                    hue_offset: ((time * 95.0) + (idx as f32 * 35.0)) % 360.0,
                });
            }
        }
        if self.ripples.len() > 16 {
            let excess = self.ripples.len() - 16;
            self.ripples.drain(0..excess);
        }

        // 2. Clean up expired ripples
        let effective_lifetime = self.lifetime.max(0.25);
        self.ripples
            .retain(|r| time - r.start_time < effective_lifetime);

        // 3. Render smooth dual-ring water-drop ripple
        controller.fill(Color::black());

        // Scale UI parameters (speed 10..100, width 1..10) to 24-zone keyboard scale
        let effective_speed = self.speed * 0.45;
        let sigma = (self.width * 0.45).max(0.55);
        let sigma_sq = sigma * sigma;
        let echo_sigma_sq = (sigma * 0.85) * (sigma * 0.85);

        for i in 0..NUM_ZONES {
            let mut r_acc = 0.0f32;
            let mut g_acc = 0.0f32;
            let mut b_acc = 0.0f32;

            for ripple in &self.ripples {
                let age = (time - ripple.start_time).max(0.0);
                let dist = (i as f32 - ripple.center).abs();
                let wave_pos = age * effective_speed;

                // Primary crisp wavefront
                let d1 = dist - wave_pos;
                let ring1 = (-(d1 * d1) / sigma_sq).exp();

                // Trailing secondary ring (water-drop echo)
                let echo_pos = wave_pos - 2.6;
                let ring2 = if echo_pos > 0.0 {
                    let d2 = dist - echo_pos;
                    0.45 * (-(d2 * d2) / echo_sigma_sq).exp()
                } else {
                    0.0
                };

                // Brief impact glow under the pressed key
                let impact = if age < 0.22 {
                    let t = 1.0 - age / 0.22;
                    0.85 * t * t * (-(dist * dist) / 1.4).exp()
                } else {
                    0.0
                };

                let decay = (1.0 - (age / effective_lifetime).clamp(0.0, 1.0)).powf(1.4);
                let intensity = (ring1 + ring2 + impact).min(1.0) * decay;

                if intensity > 0.015 {
                    let hue = (ripple.hue_offset + dist * 16.0 - age * 90.0).rem_euclid(360.0);
                    let c = Color::from_hsv(hue, 0.95, 1.0);
                    r_acc += c.r as f32 * intensity;
                    g_acc += c.g as f32 * intensity;
                    b_acc += c.b as f32 * intensity;
                }
            }

            if r_acc > 0.5 || g_acc > 0.5 || b_acc > 0.5 {
                controller.set_zone(
                    i,
                    Color::new(
                        r_acc.min(255.0) as u8,
                        g_acc.min(255.0) as u8,
                        b_acc.min(255.0) as u8,
                    ),
                );
            }
        }

        let _ = controller.flush_buffered();
    }

    fn stop(&mut self, controller: &mut LedController) {
        self.ripples.clear();
        let _ = controller.clear();
    }

    fn name(&self) -> &str {
        "Typing Rainbow Ripple"
    }
}
