use std::time::{Duration, Instant};

use egui_charts::model::Bar;

#[derive(Debug, Default)]
pub struct ReplayController {
    active: bool,
    playing: bool,
    speed_bars_per_sec: f32,
    full_bars: Vec<Bar>,
    cursor: usize,
    last_step: Option<Instant>,
}

impl ReplayController {
    pub fn new() -> Self {
        Self {
            active: false,
            playing: false,
            speed_bars_per_sec: 2.0,
            full_bars: Vec::new(),
            cursor: 0,
            last_step: None,
        }
    }

    pub fn start(&mut self, bars: Vec<Bar>, start_cursor: usize) -> Option<&[Bar]> {
        if bars.len() < 2 {
            return None;
        }
        let len = bars.len();
        self.full_bars = bars;
        self.cursor = start_cursor.clamp(1, len);
        self.active = true;
        self.playing = false;
        self.last_step = None;
        Some(&self.full_bars[..self.cursor])
    }

    pub fn step_forward(&mut self) -> Option<&[Bar]> {
        if !self.active || self.cursor >= self.full_bars.len() {
            self.playing = false;
            return None;
        }
        self.cursor += 1;
        if self.cursor >= self.full_bars.len() {
            self.playing = false;
        }
        Some(&self.full_bars[..self.cursor])
    }

    pub fn step_back(&mut self) -> Option<&[Bar]> {
        if !self.active || self.cursor <= 1 {
            return None;
        }
        self.cursor -= 1;
        Some(&self.full_bars[..self.cursor])
    }

    pub fn seek(&mut self, index: usize) -> Option<&[Bar]> {
        if !self.active || self.full_bars.is_empty() {
            return None;
        }
        self.cursor = index.clamp(1, self.full_bars.len());
        if self.cursor >= self.full_bars.len() {
            self.playing = false;
        }
        Some(&self.full_bars[..self.cursor])
    }

    pub fn tick(&mut self, now: Instant) -> Option<&[Bar]> {
        if !self.active || !self.playing {
            return None;
        }
        let interval = self.step_interval();
        let due = self
            .last_step
            .is_none_or(|prev| now.saturating_duration_since(prev) >= interval);
        if !due {
            return None;
        }
        self.last_step = Some(now);
        self.step_forward()
    }

    pub fn stop(&mut self) -> Vec<Bar> {
        self.active = false;
        self.playing = false;
        self.last_step = None;
        self.cursor = 0;
        std::mem::take(&mut self.full_bars)
    }

    pub fn progress(&self) -> (usize, usize) {
        (self.cursor, self.full_bars.len())
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        if playing {
            self.last_step = Some(Instant::now());
        }
    }

    pub fn speed(&self) -> f32 {
        self.speed_bars_per_sec
    }

    pub fn set_speed(&mut self, bars_per_sec: f32) {
        if bars_per_sec.is_finite() {
            self.speed_bars_per_sec = bars_per_sec.clamp(0.25, 20.0);
        }
    }

    fn step_interval(&self) -> Duration {
        let secs = (1.0 / self.speed_bars_per_sec.max(0.25)) as f64;
        Duration::from_secs_f64(secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample_bars(count: usize) -> Vec<Bar> {
        (0..count)
            .map(|i| {
                let ts = chrono::Utc
                    .timestamp_opt(1_700_000_000 + (i as i64) * 300, 0)
                    .unwrap();
                Bar::new(
                    ts,
                    100.0 + i as f64,
                    102.0 + i as f64,
                    99.0 + i as f64,
                    101.0 + i as f64,
                    10.0,
                )
            })
            .collect()
    }

    #[test]
    fn replay_controller_steps_seeks_ticks_and_stops_at_end() {
        let mut rc = ReplayController::new();
        assert!(rc.start(sample_bars(1), 0).is_none());

        let slice_len = rc.start(sample_bars(5), 2).expect("5 bars should start").len();
        assert!(rc.is_active());
        assert_eq!(slice_len, 2);
        assert_eq!(rc.progress(), (2, 5));

        let next = rc.step_forward().expect("step forward");
        assert_eq!(next.len(), 3);
        let back = rc.step_back().expect("step back");
        assert_eq!(back.len(), 2);
        let sought = rc.seek(4).expect("seek to 4");
        assert_eq!(sought.len(), 4);

        rc.set_speed(4.0);
        rc.set_playing(true);
        let t0 = Instant::now();
        rc.last_step = Some(t0);
        assert!(rc.tick(t0 + Duration::from_millis(100)).is_none());
        let advanced = rc
            .tick(t0 + Duration::from_millis(300))
            .expect("should step after 250ms");
        assert_eq!(advanced.len(), 5);
        assert!(!rc.is_playing(), "must auto-pause at final bar");

        let restored = rc.stop();
        assert_eq!(restored.len(), 5);
        assert!(!rc.is_active());
    }
}
