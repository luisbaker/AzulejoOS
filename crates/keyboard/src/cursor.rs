// SPDX-License-Identifier: MIT
//! Virtual cursor nub (pointing stick) for precise text cursor navigation.
//!
//! Dragging past a small deadzone emits directional steps (`Left`, `Right`,
//! `Up`, `Down`). Holding the nub displaced emits smooth repeated steps with
//! speed proportional to displacement.

/// Direction emitted by the virtual cursor nub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorDirection {
    Left,
    Right,
    Up,
    Down,
}

/// State machine for the virtual cursor nub.
#[derive(Debug, Clone)]
pub struct CursorNub {
    deadzone: f32,
    step_distance: f32,
    base_repeat_ms: u64,
    fast_repeat_ms: u64,
    max_visual_offset: f32,
    active: bool,
    origin: (f32, f32),
    current: (f32, f32),
    step_anchor: (f32, f32),
    last_emit_ms: u64,
    has_moved: bool,
}

impl Default for CursorNub {
    fn default() -> Self {
        Self::new(10.0, 14.0, 120, 55)
    }
}

impl CursorNub {
    pub fn new(deadzone: f32, step_distance: f32, base_repeat_ms: u64, fast_repeat_ms: u64) -> Self {
        Self {
            deadzone: deadzone.max(1.0),
            step_distance: step_distance.max(1.0),
            base_repeat_ms: base_repeat_ms.max(20),
            fast_repeat_ms: fast_repeat_ms.max(15),
            max_visual_offset: 8.0,
            active: false,
            origin: (0.0, 0.0),
            current: (0.0, 0.0),
            step_anchor: (0.0, 0.0),
            last_emit_ms: 0,
            has_moved: false,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Begin a pointing-stick gesture at `(x, y)`.
    pub fn press(&mut self, x: f32, y: f32, now_ms: u64) {
        self.active = true;
        self.origin = (x, y);
        self.current = (x, y);
        self.step_anchor = (x, y);
        self.last_emit_ms = now_ms;
        self.has_moved = false;
    }

    /// Update pointer position during a drag and return any immediate cursor steps.
    pub fn drag(&mut self, x: f32, y: f32, now_ms: u64) -> Vec<CursorDirection> {
        if !self.active {
            return Vec::new();
        }
        self.current = (x, y);

        let dx_origin = x - self.origin.0;
        let dy_origin = y - self.origin.1;
        let dist_origin = (dx_origin * dx_origin + dy_origin * dy_origin).sqrt();
        if dist_origin < self.deadzone {
            return Vec::new();
        }

        let mut steps = Vec::new();
        if !self.has_moved {
            // First step immediately upon leaving the deadzone.
            if let Some(dir) = dominant_direction(dx_origin, dy_origin) {
                steps.push(dir);
                self.has_moved = true;
                self.step_anchor = (x, y);
                self.last_emit_ms = now_ms;
            }
            return steps;
        }

        // Subsequent steps as the thumb drags further from the last step anchor.
        loop {
            let dx = x - self.step_anchor.0;
            let dy = y - self.step_anchor.1;
            let abs_x = dx.abs();
            let abs_y = dy.abs();
            if abs_x >= self.step_distance && abs_x >= abs_y {
                let sign = dx.signum();
                steps.push(if sign > 0.0 {
                    CursorDirection::Right
                } else {
                    CursorDirection::Left
                });
                self.step_anchor.0 += sign * self.step_distance;
                self.last_emit_ms = now_ms;
            } else if abs_y >= self.step_distance && abs_y > abs_x {
                let sign = dy.signum();
                steps.push(if sign > 0.0 {
                    CursorDirection::Down
                } else {
                    CursorDirection::Up
                });
                self.step_anchor.1 += sign * self.step_distance;
                self.last_emit_ms = now_ms;
            } else {
                break;
            }
        }
        steps
    }

    /// Periodic tick while held displaced past the deadzone to emit smooth repeats.
    pub fn tick(&mut self, now_ms: u64) -> Option<CursorDirection> {
        if !self.active {
            return None;
        }
        let dx = self.current.0 - self.origin.0;
        let dy = self.current.1 - self.origin.1;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < self.deadzone {
            return None;
        }
        let interval = if dist >= self.deadzone * 2.5 {
            self.fast_repeat_ms
        } else {
            self.base_repeat_ms
        };
        if now_ms.saturating_sub(self.last_emit_ms) >= interval {
            self.last_emit_ms = now_ms;
            self.has_moved = true;
            return dominant_direction(dx, dy);
        }
        None
    }

    /// End the pointing-stick gesture and recenter the nub.
    pub fn release(&mut self) {
        self.active = false;
        self.origin = (0.0, 0.0);
        self.current = (0.0, 0.0);
        self.step_anchor = (0.0, 0.0);
        self.has_moved = false;
    }

    /// Clamped `(dx, dy)` visual offset in pixels for rendering the nub cap.
    pub fn visual_offset(&self) -> (f32, f32) {
        if !self.active {
            return (0.0, 0.0);
        }
        let dx = self.current.0 - self.origin.0;
        let dy = self.current.1 - self.origin.1;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist <= 0.001 {
            return (0.0, 0.0);
        }
        let scale = (dist.min(self.max_visual_offset)) / dist;
        (dx * scale, dy * scale)
    }
}

fn dominant_direction(dx: f32, dy: f32) -> Option<CursorDirection> {
    if dx.abs() < 0.001 && dy.abs() < 0.001 {
        return None;
    }
    if dx.abs() >= dy.abs() {
        Some(if dx > 0.0 {
            CursorDirection::Right
        } else {
            CursorDirection::Left
        })
    } else {
        Some(if dy > 0.0 {
            CursorDirection::Down
        } else {
            CursorDirection::Up
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_suppresses_small_jitter() {
        let mut nub = CursorNub::default();
        nub.press(100.0, 100.0, 0);
        assert!(nub.drag(105.0, 104.0, 20).is_empty());
        assert!(nub.drag(95.0, 96.0, 40).is_empty());
        assert_eq!(nub.tick(500), None);
    }

    #[test]
    fn drag_emits_initial_and_subsequent_steps() {
        let mut nub = CursorNub::new(10.0, 14.0, 120, 55);
        nub.press(50.0, 50.0, 0);
        // Cross deadzone to the right.
        assert_eq!(nub.drag(62.0, 50.0, 10), vec![CursorDirection::Right]);
        // Drag another 30 px right -> 2 steps of 14 px.
        assert_eq!(
            nub.drag(92.0, 50.0, 20),
            vec![CursorDirection::Right, CursorDirection::Right]
        );
        // Drag up 16 px from anchor.
        assert_eq!(nub.drag(92.0, 34.0, 30), vec![CursorDirection::Up]);
    }

    #[test]
    fn hold_tick_repeats_and_accelerates() {
        let mut nub = CursorNub::new(10.0, 14.0, 120, 55);
        nub.press(50.0, 50.0, 0);
        assert_eq!(nub.drag(35.0, 50.0, 10), vec![CursorDirection::Left]);
        // Before 120 ms repeat interval -> None.
        assert_eq!(nub.tick(100), None);
        // At 130 ms -> Left repeat.
        assert_eq!(nub.tick(130), Some(CursorDirection::Left));
        // Push further left (> 2.5 * deadzone = 25 px) -> fast repeat (55 ms).
        let _ = nub.drag(20.0, 50.0, 140);
        assert_eq!(nub.tick(195), Some(CursorDirection::Left));
    }

    #[test]
    fn release_recenters_nub() {
        let mut nub = CursorNub::default();
        nub.press(10.0, 10.0, 0);
        let _ = nub.drag(40.0, 10.0, 10);
        let (ox, oy) = nub.visual_offset();
        assert!(ox > 7.5 && oy.abs() < 0.1);
        nub.release();
        assert!(!nub.is_active());
        assert_eq!(nub.visual_offset(), (0.0, 0.0));
        assert!(nub.drag(50.0, 50.0, 20).is_empty());
    }
}
