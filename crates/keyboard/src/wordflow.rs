// SPDX-License-Identifier: MIT
//! Pure-Rust geometric swipe-typing (Word-Flow) path recognizer.
//!
//! Given a sequence of normalized `(x, y)` touch points in `0.0..=1.0` over the
//! three alphabetic key rows, resamples the path and scores candidate dictionary
//! words by comparing the swipe curve against each word's ideal key-center path.

use crate::layout::AlphaLayout;
use crate::suggest::Suggester;
use std::collections::HashMap;

const SAMPLE_COUNT: usize = 32;

/// Normalized touch coordinate (`x` in `0.0..=1.0`, `y` in `0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn dist(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

/// Ranked candidate word recognized from a swipe path.
#[derive(Debug, Clone, PartialEq)]
pub struct SwipeCandidate {
    pub word: String,
    pub score: f32,
}

/// Key-center geometry for an alphabetic layout.
#[derive(Debug, Clone)]
pub struct KeyGeometry {
    centers: HashMap<char, Point>,
}

impl KeyGeometry {
    /// Build normalized key centers `(x, y)` for the 3 letter rows of `layout`.
    pub fn for_layout(layout: AlphaLayout) -> Self {
        let rows = layout.letter_rows();
        let mut centers = HashMap::new();
        let row_y = [1.0 / 6.0, 3.0 / 6.0, 5.0 / 6.0];
        let row_x_bounds = [
            (0.0_f32, 1.0_f32),
            (0.05_f32, 0.95_f32),
            (0.15_f32, 0.85_f32),
        ];

        for (r_idx, row) in rows.iter().enumerate() {
            let (x0, x1) = row_x_bounds[r_idx];
            let step = (x1 - x0) / row.len() as f32;
            for (c_idx, &label) in row.iter().enumerate() {
                if let Some(ch) = label.chars().next() {
                    let x = x0 + (c_idx as f32 + 0.5) * step;
                    centers.insert(ch, Point::new(x, row_y[r_idx]));
                }
            }
        }
        Self { centers }
    }

    /// Look up the normalized center of a lowercase ASCII letter.
    pub fn center(&self, ch: char) -> Option<Point> {
        self.centers.get(&ch.to_ascii_lowercase()).copied()
    }

    /// Return the `k` nearest keys to `p`, ordered by ascending distance.
    pub fn nearest_keys(&self, p: Point, k: usize) -> Vec<(char, f32)> {
        let mut list: Vec<(char, f32)> = self
            .centers
            .iter()
            .map(|(&ch, &pt)| (ch, p.dist(pt)))
            .collect();
        list.sort_by(|a, b| a.1.total_cmp(&b.1));
        list.truncate(k);
        list
    }
}

/// Recognize the most likely words from a normalized swipe gesture path.
pub fn recognize_swipe(
    points: &[Point],
    layout: AlphaLayout,
    suggester: &Suggester,
    max_results: usize,
) -> Vec<SwipeCandidate> {
    if points.len() < 2 || max_results == 0 {
        return Vec::new();
    }
    let total_len = polyline_length(points);
    // Ignore tiny taps; a genuine swipe spans at least ~12% of the keyboard width.
    if total_len < 0.12 {
        return Vec::new();
    }

    let geom = KeyGeometry::for_layout(layout);
    let start_keys = geom.nearest_keys(points[0], 3);
    let end_keys = geom.nearest_keys(*points.last().unwrap(), 3);
    let resampled = resample(points, SAMPLE_COUNT);
    let inflections = inflection_points(points, 0.06);

    let mut candidates: Vec<SwipeCandidate> = Vec::new();

    for (word, folded, freq) in suggester.dictionary() {
        let letters: Vec<char> = folded.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        if letters.len() < 2 {
            continue;
        }
        let first = letters[0];
        let last = *letters.last().unwrap();

        let Some(&(_, start_d)) = start_keys.iter().find(|(k, _)| *k == first) else {
            continue;
        };
        let Some(&(_, end_d)) = end_keys.iter().find(|(k, _)| *k == last) else {
            continue;
        };

        let Some(ideal_pts) = word_polyline(&letters, &geom) else {
            continue;
        };
        let ideal_len = polyline_length(&ideal_pts);
        // Reject words whose ideal swipe length is wildly different from the user's path.
        if ideal_len < 0.05 || (total_len / ideal_len) > 2.4 || (ideal_len / total_len) > 2.4 {
            continue;
        }

        let ideal_resampled = resample(&ideal_pts, SAMPLE_COUNT);
        let curve_err = mean_point_distance(&resampled, &ideal_resampled);

        // Inflection coverage: reward words whose letter centers pass close to the user's corners.
        let inflection_err = if inflections.is_empty() {
            0.0
        } else {
            let sum: f32 = inflections
                .iter()
                .map(|&ip| {
                    ideal_pts
                        .iter()
                        .map(|&kp| ip.dist(kp))
                        .fold(f32::INFINITY, f32::min)
                })
                .sum();
            sum / inflections.len() as f32
        };

        // Lower geometric cost is better; frequency gives a gentle tie-breaking boost.
        let freq_bonus = (freq as f32).ln_1p() * 0.012;
        let cost = curve_err * 1.0 + (start_d + end_d) * 0.45 + inflection_err * 0.35 - freq_bonus;
        let score = (1.0 - cost).max(0.0);

        candidates.push(SwipeCandidate {
            word: word.to_string(),
            score,
        });
    }

    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    candidates.truncate(max_results);
    candidates
}

fn word_polyline(letters: &[char], geom: &KeyGeometry) -> Option<Vec<Point>> {
    let mut pts = Vec::with_capacity(letters.len());
    for &ch in letters {
        let pt = geom.center(ch)?;
        // Collapse consecutive duplicate letters (e.g. "hello" -> h-e-l-o).
        if pts.last().copied() != Some(pt) {
            pts.push(pt);
        }
    }
    if pts.len() < 2 {
        return None;
    }
    Some(pts)
}

fn polyline_length(pts: &[Point]) -> f32 {
    pts.windows(2).map(|w| w[0].dist(w[1])).sum()
}

/// Resample a polyline to `n` evenly spaced points along its arc length.
fn resample(pts: &[Point], n: usize) -> Vec<Point> {
    if pts.is_empty() || n == 0 {
        return Vec::new();
    }
    if pts.len() == 1 || n == 1 {
        return vec![pts[0]; n];
    }
    let total = polyline_length(pts);
    if total <= 1e-6 {
        return vec![pts[0]; n];
    }

    let step = total / (n - 1) as f32;
    let mut out = Vec::with_capacity(n);
    out.push(pts[0]);

    let mut accumulated = 0.0_f32;
    let mut seg_idx = 0;
    let mut cur = pts[0];

    while out.len() < n - 1 && seg_idx + 1 < pts.len() {
        let next = pts[seg_idx + 1];
        let d = cur.dist(next);
        if accumulated + d >= step && d > 1e-6 {
            let t = (step - accumulated) / d;
            let interp = Point::new(cur.x + t * (next.x - cur.x), cur.y + t * (next.y - cur.y));
            out.push(interp);
            cur = interp;
            accumulated = 0.0;
        } else {
            accumulated += d;
            cur = next;
            seg_idx += 1;
        }
    }
    while out.len() < n {
        out.push(*pts.last().unwrap());
    }
    out
}

/// Extract sharp turning points (inflections) from a raw swipe path.
fn inflection_points(pts: &[Point], min_seg: f32) -> Vec<Point> {
    // First decimate tiny jitter segments.
    let mut simplified = Vec::new();
    for &p in pts {
        if simplified
            .last()
            .map_or(true, |last: &Point| last.dist(p) >= min_seg)
        {
            simplified.push(p);
        }
    }
    if simplified.len() < 3 {
        return Vec::new();
    }
    let mut turns = Vec::new();
    for w in simplified.windows(3) {
        let v1x = w[1].x - w[0].x;
        let v1y = w[1].y - w[0].y;
        let v2x = w[2].x - w[1].x;
        let v2y = w[2].y - w[1].y;
        let m1 = (v1x * v1x + v1y * v1y).sqrt();
        let m2 = (v2x * v2x + v2y * v2y).sqrt();
        if m1 > 1e-5 && m2 > 1e-5 {
            let cos_angle = (v1x * v2x + v1y * v2y) / (m1 * m2);
            // Turning angle > ~45 degrees (cos < 0.7).
            if cos_angle < 0.7 {
                turns.push(w[1]);
            }
        }
    }
    turns
}

fn mean_point_distance(a: &[Point], b: &[Point]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return f32::INFINITY;
    }
    let sum: f32 = a.iter().zip(b.iter()).map(|(p, q)| p.dist(*q)).sum();
    sum / a.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::suggest::Language;

    fn synthetic_swipe(word: &str, layout: AlphaLayout) -> Vec<Point> {
        let geom = KeyGeometry::for_layout(layout);
        let raw: Vec<Point> = word.chars().filter_map(|c| geom.center(c)).collect();
        let mut path = Vec::new();
        for w in raw.windows(2) {
            for i in 0..=4 {
                let t = i as f32 / 4.0;
                path.push(Point::new(
                    w[0].x + t * (w[1].x - w[0].x),
                    w[0].y + t * (w[1].y - w[0].y),
                ));
            }
        }
        path
    }

    #[test]
    fn recognizes_english_and_portuguese_swipes_on_qwerty() {
        let suggester = Suggester::new(Language::Bilingual);

        let hello_path = synthetic_swipe("hello", AlphaLayout::Qwerty);
        let res = recognize_swipe(&hello_path, AlphaLayout::Qwerty, &suggester, 4);
        assert!(!res.is_empty());
        assert_eq!(res[0].word, "hello");

        let world_path = synthetic_swipe("world", AlphaLayout::Qwerty);
        let res_w = recognize_swipe(&world_path, AlphaLayout::Qwerty, &suggester, 4);
        assert_eq!(res_w[0].word, "world");

        let pt_path = synthetic_swipe("obrigado", AlphaLayout::Qwerty);
        let res_pt = recognize_swipe(&pt_path, AlphaLayout::Qwerty, &suggester, 4);
        assert_eq!(res_pt[0].word, "obrigado");
    }

    #[test]
    fn recognizes_swipe_on_azerty_layout() {
        let suggester = Suggester::new(Language::Bilingual);
        let pt_path = synthetic_swipe("amigo", AlphaLayout::Azerty);
        let res = recognize_swipe(&pt_path, AlphaLayout::Azerty, &suggester, 4);
        assert!(!res.is_empty());
        assert_eq!(res[0].word, "amigo");
    }

    #[test]
    fn ignores_short_taps() {
        let suggester = Suggester::new(Language::Bilingual);
        let tap = vec![Point::new(0.5, 0.5), Point::new(0.51, 0.51)];
        assert!(recognize_swipe(&tap, AlphaLayout::Qwerty, &suggester, 4).is_empty());
    }
}
