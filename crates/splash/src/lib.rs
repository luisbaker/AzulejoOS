// SPDX-License-Identifier: MIT
//! The start-up picture, without a screen: what shows at a moment, and its
//! pixels. `kms` puts it on the bare display, `window` over the first windows.

pub mod text;
#[cfg(target_os = "linux")]
pub mod kms;
#[cfg(target_os = "linux")]
pub mod window;

use std::{ops::Range, time::Duration};

/// Tiles in a row of the mark, and in a column.
pub const SIDE: usize = 4;
const TILES: usize = SIDE * SIDE;
// Lengths are in the design's pixels, 480 across the screen.
const TILE: f32 = 56.0;
const GAP: f32 = 3.0;
const NAME: f32 = 40.0;
/// From the mark to the top of the name's line.
const SPACE: f32 = 36.0;
const RISE: f32 = 12.0;

// Times in milliseconds.
const TURN: f32 = 500.0;
const ENTER: f32 = 240.0;
const PAINT: f32 = 520.0;
const NAME_AT: f32 = 1200.0;
/// When everything is in place.
pub const FORMED: f32 = 1500.0;
/// From one wave over the finished mark to the next.
pub const WAVE: f32 = 3000.0;
/// How long tiles in the middle of a turn take to lie flat when asked to stop.
pub const SETTLE: Duration = Duration::from_millis(160);

/// How the owner wants every screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look { pub accent: u32, pub still: bool }
impl Default for Look { fn default() -> Self { Look { accent: 0x0072CE, still: false } } }

impl Look {
    /// From the start screen's settings.
    pub fn from_settings(json: &str) -> Option<Look> {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        Some(Look {
            accent: v["accent"].as_str().and_then(colour).unwrap_or(Look::default().accent),
            still: v["reducedMotion"].as_bool().unwrap_or(false),
        })
    }
    /// One line: the colour, and "still" for reduced motion.
    pub fn line(&self) -> String { format!("#{:06X}{}", self.accent, if self.still { " still" } else { "" }) }
    pub fn from_line(line: &str) -> Option<Look> {
        let mut words = line.split_whitespace();
        Some(Look { accent: colour(words.next()?)?, still: words.next() == Some("still") })
    }
}
fn colour(s: &str) -> Option<u32> { s.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()) }

/// What shows: each tile's height, 0 to 1, and whether its drawing is on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment { pub tiles: [(f32, bool); TILES], pub name: f32 }

fn part(ms: f32, from: f32, length: f32) -> f32 { ((ms - from) / length).clamp(0.0, 1.0) }
// The design's ease-enter and ease-leave are these cubics.
fn enter(x: f32) -> f32 { 1.0 - (1.0 - x).powi(3) }
fn leave(x: f32) -> f32 { x.powi(3) }
/// A turn: the height goes away and comes back, the face changes in the middle.
fn turn(x: f32) -> f32 { if x < 0.5 { 1.0 - leave(x * 2.0) } else { enter(x * 2.0 - 1.0) } }

impl Moment {
    /// The finished mark, lying still.
    pub fn rest() -> Moment { Moment { tiles: [(1.0, true); TILES], name: 1.0 } }

    pub fn at(t: Duration, still: bool) -> Moment {
        let ms = t.as_secs_f32() * 1000.0;
        if still {
            // A fade needs colours, which only the name has: the tiles are just there.
            return Moment { name: part(ms, 0.0, 100.0), ..Moment::rest() };
        }
        let mut m = Moment::rest();
        if ms < FORMED { m.name = enter(part(ms, NAME_AT, ENTER)) }
        for (i, tile) in m.tiles.iter_mut().enumerate() {
            let (x, y) = (i % SIDE, i / SIDE);
            let diagonal = (x + y) as f32;
            *tile = if ms < FORMED {
                // Out from the middle: 0 for the four inner tiles, 1 at the sides, 2 in the corners.
                let far = [x, y].iter().filter(|&&v| v == 0 || v == SIDE - 1).count() as f32;
                let painted = part(ms, PAINT + far * 100.0, TURN);
                if painted > 0.0 { (turn(painted), painted >= 0.5) } else { (enter(part(ms, diagonal * 45.0, ENTER)), false) }
            } else {
                let wave = (ms - FORMED) % WAVE;
                (turn(part(wave, WAVE - Self::wave_length() + diagonal * 60.0, TURN)), true)
            };
        }
        m
    }

    /// The finished mark closes along its diagonal before the screen goes black.
    pub fn shutdown(t: Duration, still: bool) -> Moment {
        let ms = t.as_secs_f32() * 1000.0;
        if still {
            return if ms < 140.0 { Moment::rest() } else { Moment { tiles: [(0.0, true); TILES], name: 0.0 } };
        }
        let mut m = Moment::rest();
        m.name = 1.0 - enter(part(ms, 0.0, 170.0));
        for (i, tile) in m.tiles.iter_mut().enumerate() {
            let diagonal = (2 * SIDE - 2 - i % SIDE - i / SIDE) as f32;
            *tile = (1.0 - enter(part(ms, 70.0 + diagonal * 27.0, 180.0)), true);
        }
        m
    }
    fn wave_length() -> f32 { (2 * SIDE - 2) as f32 * 60.0 + TURN }

    /// How long from `t` until something moves; zero while it does.
    pub fn quiet(t: Duration, still: bool) -> Duration {
        let ms = t.as_secs_f32() * 1000.0;
        let left = if still { if ms < 100.0 { 0.0 } else { WAVE } }
            else if ms < FORMED { 0.0 }
            else { (WAVE - Self::wave_length() - (ms - FORMED) % WAVE).max(0.0) };
        Duration::from_secs_f32(left / 1000.0)
    }

    /// On the way from here to rest, `k` from 0 to 1.
    pub fn settle(&self, k: f32) -> Moment {
        if k >= 1.0 { return Moment::rest() }
        let mut m = self.clone();
        for (height, painted) in &mut m.tiles {
            if *painted { *height += (1.0 - *height) * enter(k) }
            else if k < 0.5 { *height *= 1.0 - 2.0 * k }
            else { (*height, *painted) = (enter(2.0 * k - 1.0), true) }
        }
        m.name += (1.0 - m.name) * k;
        m
    }
}

/// The part of the screen that ever changes; the rest is black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: usize, pub y: usize, pub width: usize, pub height: usize }

/// Everything that is worked out once for a screen.
pub struct Splash {
    pub area: Area,
    pub look: Look,
    side: usize,
    step: usize,
    left: usize,
    /// How much white is on each point of a tile, for both ways a leaf can lie.
    faces: [Vec<u8>; 2],
    name: Option<text::Mask>,
    name_at: (usize, f32),
    rise: f32,
}

impl Splash {
    pub fn new(width: usize, height: usize, look: Look, font: Option<&[u8]>) -> Splash {
        let unit = (width as f32 / 480.0).min(height as f32 / 800.0);
        let side = ((TILE * unit).round() as usize).max(2);
        let step = side + (GAP * unit).round() as usize;
        let mark = step * (SIDE - 1) + side;
        let name = font.and_then(|f| text::draw(f, "AzulejoOS", NAME * unit));
        let rise = RISE * unit;
        let space = (SPACE * unit) as usize;
        let across = name.as_ref().map_or(0, |n| n.width).max(mark).min(width);
        let down = (mark + name.as_ref().map_or(0, |n| space + n.height + rise.ceil() as usize)).min(height);
        // The mark's middle is a little above the screen's.
        let y = (height * 45 / 100).saturating_sub(mark / 2).min(height - down);
        let area = Area { x: (width - across) / 2, y, width: across, height: down };
        let name_at = (name.as_ref().map_or(0, |n| across.saturating_sub(n.width) / 2), (mark + space) as f32);
        Splash { area, look, side, step, left: across.saturating_sub(mark) / 2, faces: [face(side, false), face(side, true)], name, name_at, rise }
    }

    /// Draws the area, `area.width` by `area.height`, as 0xFFRRGGBB.
    pub fn draw(&self, moment: &Moment, out: &mut [u32]) {
        out.fill(0xFF00_0000);
        for (i, &(height, painted)) in moment.tiles.iter().enumerate() {
            let (x, y) = (i % SIDE, i / SIDE);
            self.tile(out, self.left + x * self.step, y * self.step, height, painted.then(|| &self.faces[(x + y) % 2]));
        }
        if let Some(name) = self.name.as_ref().filter(|_| moment.name > 0.0) {
            let top = (self.name_at.1 + self.rise * (1.0 - moment.name)).round() as usize;
            for (y, row) in name.rows().enumerate() {
                let from = (top + y) * self.area.width + self.name_at.0;
                let Some(line) = out.get_mut(from..from + row.len().min(self.area.width - self.name_at.0)) else { break };
                for (o, &c) in line.iter_mut().zip(row) { *o = grey((f32::from(c) * moment.name) as u32) }
            }
        }
    }

    fn tile(&self, out: &mut [u32], left: usize, top: usize, height: f32, face: Option<&Vec<u8>>) {
        let side = self.side as f32;
        let tall = side * height;
        if tall < 0.05 { return }
        let (from, to) = ((side - tall) / 2.0, (side + tall) / 2.0);
        for y in from as usize..(to.ceil() as usize).min(self.side) {
            // How much of this row the tile covers, for soft edges.
            let (a, b) = ((y as f32).max(from), ((y + 1) as f32).min(to));
            let cover = ((b - a) * 256.0) as u32;
            let source = rows((a - from) / height, (b - from) / height, self.side);
            let start = (top + y) * self.area.width + left;
            let Some(line) = out.get_mut(start..start + self.side) else { return };
            match face {
                None => line.fill(shade(self.look.accent, 0, cover)),
                Some(face) => for (x, o) in line.iter_mut().enumerate() {
                    let n = source.len() as u32;
                    let white = source.clone().map(|r| u32::from(face[r * self.side + x])).sum::<u32>() / n;
                    *o = shade(self.look.accent, white, cover);
                }
            }
        }
    }
}

/// The rows of a face that one row on the screen shows.
fn rows(a: f32, b: f32, side: usize) -> Range<usize> {
    let from = (a as usize).min(side - 1);
    from..(b.ceil() as usize).clamp(from + 1, side)
}

fn grey(v: u32) -> u32 { 0xFF00_0000 | v << 16 | v << 8 | v }

/// The accent with `white` of 255 white on it, then `cover` of 256 of that on black.
fn shade(accent: u32, white: u32, cover: u32) -> u32 {
    let one = |shift: u32| {
        let c = accent >> shift & 255;
        ((c * (255 - white) + 255 * white + 127) / 255 * cover / 256) << shift
    };
    0xFF00_0000 | one(16) | one(8) | one(0)
}

/// One tile's drawing: a leaf from corner to corner, where two quarter circles
/// meet. Four leaves around a corner are a flower, and the rest make circles.
fn face(side: usize, other: bool) -> Vec<u8> {
    let s = side as f32;
    let mut out = vec![0; side * side];
    for (i, o) in out.iter_mut().enumerate() {
        let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
        let x = if other { s - x } else { x };
        let inside = |cx: f32, cy: f32| s - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        let edge = inside(s, 0.0).min(inside(0.0, s));
        *o = ((edge + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
    }
    out
}

/// Where the system's font may be.
pub fn font() -> Option<Vec<u8>> {
    ["/usr/share/fonts/TTF/OpenSans-Light.ttf", "/usr/share/fonts/truetype/open-sans/OpenSans-Light.ttf"].iter().find_map(|p| std::fs::read(p).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: f32) -> Duration { Duration::from_secs_f32(v / 1000.0) }
    fn picture(s: &Splash, m: &Moment) -> Vec<u32> {
        let mut out = vec![0; s.area.width * s.area.height];
        s.draw(m, &mut out);
        out
    }

    #[test]
    fn starts_black_and_ends_as_the_mark() {
        let s = Splash::new(1440, 3120, Look::default(), None);
        assert!(picture(&s, &Moment::at(Duration::ZERO, false)).iter().all(|&p| p == 0xFF00_0000));
        assert_eq!(Moment::at(ms(FORMED), false), Moment::rest());
        let mark = picture(&s, &Moment::rest());
        assert!(mark.contains(&0xFF00_72CE) && mark.contains(&0xFFFF_FFFF));
        // The same from left to right, as the leaves mirror each other.
        for row in mark.chunks(s.area.width) { assert!(row.iter().eq(row.iter().rev())) }
    }

    #[test]
    fn nothing_jumps() {
        // Not even with a wave's end and the next one's start.
        let step = 4.0;
        let mut before = Moment::at(Duration::ZERO, false);
        for i in 1..(FORMED + 2.5 * WAVE) as usize / step as usize {
            let m = Moment::at(ms(i as f32 * step), false);
            for (a, b) in before.tiles.iter().zip(&m.tiles) {
                assert!((a.0 - b.0).abs() < 0.08, "at {} ms: {a:?} {b:?}", i as f32 * step);
                assert!(a.1 == b.1 || a.0.min(b.0) < 0.08, "a face changes while it can be seen");
            }
            before = m;
        }
    }

    #[test]
    fn quiet_is_quiet() {
        for t in (0..9000).step_by(37) {
            let t = Duration::from_millis(t);
            let q = Moment::quiet(t, false);
            if q > ms(2.0) {
                assert_eq!(Moment::at(t, false), Moment::rest());
                assert_eq!(Moment::at(t + q - ms(2.0), false), Moment::rest());
                assert_ne!(Moment::at(t + q + ms(100.0), false), Moment::rest());
            }
        }
        assert!(Moment::quiet(ms(FORMED + 10.0), false) > ms(2000.0), "most of the time nothing is drawn");
    }

    #[test]
    fn stops_from_anywhere() {
        for t in (0..6000).step_by(41) {
            let m = Moment::at(Duration::from_millis(t), false);
            assert_eq!(m.settle(0.0), m);
            let end = m.settle(1.0);
            assert!(end.tiles.iter().all(|t| t.1 && t.0 > 0.999) && end.name > 0.999);
            assert_eq!(m.settle(7.0), Moment::rest(), "late is at rest exactly");
        }
    }

    #[test]
    fn reduced_motion_only_fades() {
        assert_eq!(Moment::at(Duration::ZERO, true).tiles, Moment::rest().tiles);
        for t in [100, 2500, 4000, 60_000] { assert_eq!(Moment::at(Duration::from_millis(t), true), Moment::rest()) }
    }

    #[test]
    fn shutdown_closes_the_mark_and_ends_on_black() {
        assert_eq!(Moment::shutdown(Duration::ZERO, false), Moment::rest());
        let a = Moment::shutdown(ms(130.0), false);
        assert!(a.tiles[0].0 > a.tiles[TILES - 1].0);
        let end = Moment::shutdown(ms(450.0), false);
        assert_eq!(end.name, 0.0);
        assert!(end.tiles.iter().all(|tile| tile.0 == 0.0));
        assert_eq!(Moment::shutdown(ms(100.0), true), Moment::rest());
        assert_eq!(Moment::shutdown(ms(150.0), true), end);
    }

    #[test]
    fn fits_every_screen() {
        let font = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../recovery/app/ui/Ubuntu-Light.ttf")).unwrap();
        for (w, h) in [(1440, 3120), (720, 1280), (480, 1040), (1920, 1080), (64, 64), (1, 1)] {
            let s = Splash::new(w, h, Look::default(), Some(&font));
            assert!(s.area.x + s.area.width <= w && s.area.y + s.area.height <= h, "{w}x{h}: {:?}", s.area);
            for t in [0, 300, 900, 1300, 1500, 4200] { picture(&s, &Moment::at(Duration::from_millis(t), false)); }
        }
    }

    #[test]
    fn the_name_is_drawn() {
        let font = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../recovery/app/ui/Ubuntu-Light.ttf")).unwrap();
        let s = Splash::new(1440, 3120, Look::default(), Some(&font));
        let all = picture(&s, &Moment::rest());
        let below = &all[(s.step * SIDE) * s.area.width..];
        let lit = below.iter().filter(|&&p| p != 0xFF00_0000).count() as f32 / below.len() as f32;
        assert!((0.01..0.2).contains(&lit), "{lit}");
        assert!(text::draw(b"no font", "a", 20.0).is_none());
    }

    #[test]
    fn the_look_is_the_owners() {
        let l = Look::from_settings(r##"{"accent":"#C24A14","reducedMotion":true}"##).unwrap();
        assert_eq!(l, Look { accent: 0xC24A14, still: true });
        assert_eq!(Look::from_line(&l.line()), Some(l));
        assert_eq!(Look::from_settings("{}"), Some(Look::default()));
        assert_eq!(Look::from_settings("?"), None);
        assert_eq!(Look::from_line("#12"), None);
    }
}
