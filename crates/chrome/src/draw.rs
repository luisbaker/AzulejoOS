// SPDX-License-Identifier: MIT
//! Crisp flat ARGB8888 pixel renderer for the top status bar and bottom navigation bar.

use crate::status::{Battery, Mobile, Status};

/// Logical height of the top status bar in Wayland surface coordinates.
pub const TOP_HEIGHT: u32 = 48;
/// Logical height of the bottom navigation bar in Wayland surface coordinates.
pub const BOTTOM_HEIGHT: u32 = 48;

/// Logical height of what shows the volume over an app.
pub const VOLUME_HEIGHT: u32 = 56;

pub const BLACK: u32 = 0xFF00_0000;
pub const WHITE: u32 = 0xFFFF_FFFF;
pub const MUTED: u32 = 0xFF59_5959;
pub const PRESS_BG: u32 = 0xFF26_2626;
pub const LOW_BATTERY: u32 = 0xFFE8_1123;

/// Bottom navigation bar keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    Back,
    Start,
    Search,
}

/// Hit-tests a logical `x` coordinate within a navigation bar of logical `width`.
///
/// The bar is divided into three equal zones: left = `Back`, center = `Start`, right = `Search`.
pub fn hit_nav(x: f64, width: u32) -> Option<NavKey> {
    if width == 0 || !x.is_finite() || x < 0.0 || x >= width as f64 {
        return None;
    }
    let third = width as f64 / 3.0;
    if x < third {
        Some(NavKey::Back)
    } else if x < third * 2.0 {
        Some(NavKey::Start)
    } else {
        Some(NavKey::Search)
    }
}

/// Minimal ARGB8888 pixel canvas supporting logical-to-physical scaling.
struct Canvas<'a> {
    buf: &'a mut [u32],
    width: i32,
    height: i32,
    scale: i32,
}

impl<'a> Canvas<'a> {
    fn new(buf: &'a mut [u32], width: usize, height: usize, scale: u32) -> Self {
        Self {
            buf,
            width: width as i32,
            height: height as i32,
            scale: scale.max(1) as i32,
        }
    }

    fn clear(&mut self, color: u32) {
        self.buf.fill(color);
    }

    /// Puts so much of a colour, 0 to 255, over what is there.
    fn mix_px(&mut self, x: i32, y: i32, color: u32, cover: u32) {
        if cover == 0 || x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let under = &mut self.buf[(y * self.width + x) as usize];
        let part = |shift: u32| ((color >> shift & 0xFF) * cover + (*under >> shift & 0xFF) * (255 - cover)) / 255;
        *under = 0xFF00_0000 | part(16) << 16 | part(8) << 8 | part(0);
    }

    /// Fills a rectangle in physical pixel coordinates.
    fn fill_px(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        for py in y0..y1 {
            let row = (py * self.width) as usize;
            for px in x0..x1 {
                self.buf[row + px as usize] = color;
            }
        }
    }

    /// Fills a rectangle in logical coordinates scaled by `self.scale`.
    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        self.fill_px(
            x * self.scale,
            y * self.scale,
            w * self.scale,
            h * self.scale,
            color,
        );
    }

    /// Fills what `inside` says is in the shape, with soft edges. The box and
    /// what `inside` is asked are in logical coordinates.
    fn shape(&mut self, (x, y, w, h): (f32, f32, f32, f32), color: u32, inside: impl Fn(f32, f32) -> bool) {
        let s = self.scale as f32;
        for py in (y * s).floor() as i32..((y + h) * s).ceil() as i32 {
            for px in (x * s).floor() as i32..((x + w) * s).ceil() as i32 {
                let part = |i: i32| (i as f32 + 0.5) / 4.0;
                let hits = (0..16).filter(|i| inside((px as f32 + part(i % 4)) / s, (py as f32 + part(i / 4)) / s)).count();
                self.mix_px(px, py, color, hits as u32 * 255 / 16);
            }
        }
    }

    /// Lines through points, `thick` wide.
    fn lines(&mut self, points: &[(f32, f32)], thick: f32, color: u32) {
        let half = thick / 2.0;
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in points {
            (x0, y0, x1, y1) = (x0.min(*x), y0.min(*y), x1.max(*x), y1.max(*y));
        }
        self.shape((x0 - half, y0 - half, x1 - x0 + thick, y1 - y0 + thick), color, |x, y| {
            points.windows(2).any(|p| to_segment((x, y), p[0], p[1]) <= half)
        });
    }

    /// Draws a 1-px-cell 5x7 bitmap glyph at logical `(x, y)` with logical pixel size `cell`.
    fn draw_char(&mut self, ch: char, x: i32, y: i32, cell: i32, color: u32) {
        let rows = glyph_5x7(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if (bits & (1 << (4 - rx))) != 0 {
                    self.fill_rect(x + rx * cell, y + ry as i32 * cell, cell, cell, color);
                }
            }
        }
    }

    /// Draws a short ASCII string in logical coordinates; returns total logical width drawn.
    fn draw_text(&mut self, text: &str, x: i32, y: i32, cell: i32, color: u32) -> i32 {
        if let Some(mask) = font().and_then(|f| azulejo_splash::text::draw(f, text, text_size(cell) * self.scale as f32)) {
            // In the middle of where the squares would be.
            let (left, top) = (x * self.scale, (y * 2 + 7 * cell) * self.scale / 2 - mask.height as i32 / 2);
            for (dy, row) in mask.rows().enumerate() {
                for (dx, cover) in row.iter().enumerate() {
                    self.mix_px(left + dx as i32, top + dy as i32, color, *cover as u32);
                }
            }
            return text_width(text, cell);
        }
        let mut cx = x;
        for ch in text.chars() {
            let w = char_advance(ch, cell);
            self.draw_char(ch, cx, y, cell, color);
            cx += w;
        }
        cx - x
    }
}

/// How far a point is from a line between two others.
fn to_segment((x, y): (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(f32::EPSILON)).clamp(0.0, 1.0);
    (x - a.0 - along * dx).hypot(y - a.1 - along * dy)
}

fn char_advance(ch: char, cell: i32) -> i32 {
    match ch {
        ':' => 3 * cell,
        ' ' => 4 * cell,
        _ => 6 * cell,
    }
}

/// Logical size of the letters, as on the start screen's bar: small ones for
/// the technology of the network.
fn text_size(cell: i32) -> f32 {
    if cell == 1 { 11.0 } else { 15.0 }
}

/// The phone's font. Without it the letters are made of squares.
fn font() -> Option<&'static [u8]> {
    static FONT: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        ["/usr/share/fonts/TTF/OpenSans-Regular.ttf", "/usr/share/fonts/truetype/open-sans/OpenSans-Regular.ttf"]
            .iter()
            .find_map(|p| std::fs::read(p).ok())
    })
    .as_deref()
}

fn text_width(text: &str, cell: i32) -> i32 {
    if let Some(mask) = font().and_then(|f| azulejo_splash::text::draw(f, text, text_size(cell))) {
        return mask.width as i32;
    }
    if text.is_empty() {
        return 0;
    }
    let total: i32 = text.chars().map(|c| char_advance(c, cell)).sum();
    total - cell
}

/// Crisp 5x7 bitmap glyphs (5 bits wide, MSB on the left, 7 rows).
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        ':' => [0b00000, 0b01000, 0b01000, 0b00000, 0b01000, 0b01000, 0b00000],
        '%' => [0b11001, 0b11010, 0b00100, 0b00100, 0b01011, 0b10011, 0b00000],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        _ => [0; 7],
    }
}

/// Renders the top status bar into `buf` (ARGB8888, `width * height` physical pixels).
pub fn draw_status_bar(buf: &mut [u32], width: usize, height: usize, scale: u32, status: &Status) {
    if buf.len() < width * height || width == 0 || height == 0 {
        return;
    }
    let scale = scale.max(1);
    let logical_w = (width as i32) / (scale as i32);
    let logical_h = (height as i32) / (scale as i32);
    let mut canvas = Canvas::new(buf, width, height, scale);
    canvas.clear(BLACK);

    let cell = 2; // 10x14 logical px glyphs for crisp legibility
    let text_y = (logical_h - 7 * cell) / 2;
    let baseline = logical_h / 2 + 7;

    // At the left: the technology, small and high, the signal, Wi-Fi
    let mut left_x = 24;
    if let Some(mobile) = &status.mobile {
        left_x = draw_mobile(&mut canvas, mobile, left_x, baseline) + 9;
    }
    if let Some(wifi_bars) = status.wifi {
        draw_wifi(&mut canvas, left_x, baseline, wifi_bars);
    }

    // At the right, from the edge: the time, the battery. Its number is on the panel.
    let mut right_x = logical_w - 24;
    if !status.time.is_empty() {
        let tw = text_width(&status.time, cell);
        right_x -= tw;
        canvas.draw_text(&status.time, right_x, text_y, cell, WHITE);
        right_x -= 9;
    }

    if let Some(bat) = &status.battery {
        let (w, h) = (23, 12);
        right_x -= w + 3; // with its tip
        draw_battery(&mut canvas, bat, right_x, (logical_h - h) / 2, w, h);
    }
    if status.light {
        // Black on white, as the page under it; the red stays.
        buf.iter_mut().filter(|p| **p != LOW_BATTERY).for_each(|p| *p ^= 0x00FF_FFFF);
    }
}

/// Shows the volume, 0 to 100: a loudspeaker, how much, and the number.
pub fn draw_volume(buf: &mut [u32], width: usize, height: usize, scale: u32, percent: u8) {
    if buf.len() < width * height || width == 0 || height == 0 {
        return;
    }
    let scale = scale.max(1);
    let (w, h) = (width as i32 / scale as i32, height as i32 / scale as i32);
    let mut canvas = Canvas::new(buf, width, height, scale);
    canvas.clear(PRESS_BG);
    let middle = h / 2;
    canvas.fill_rect(24, middle - 4, 6, 8, WHITE);
    for i in 0..8 {
        canvas.fill_rect(30 + i, middle - 4 - i, 1, 8 + 2 * i, WHITE);
    }
    let percent = percent.min(100) as i32;
    let (x, end) = (56, w - 72);
    canvas.fill_rect(x, middle - 2, end - x, 4, MUTED);
    canvas.fill_rect(x, middle - 2, (end - x) * percent / 100, 4, WHITE);
    let text = percent.to_string();
    canvas.draw_text(&text, w - 24 - text_width(&text, 2), middle - 7, 2, WHITE);
}

/// Gives where it ends.
fn draw_mobile(canvas: &mut Canvas<'_>, mobile: &Mobile, mut x: i32, baseline: i32) -> i32 {
    if mobile.radio_off {
        // A small cross in place of the technology.
        let (l, t) = (x as f32 + 1.0, baseline as f32 - 13.0);
        canvas.lines(&[(l, t), (l + 6.0, t + 6.0)], 1.2, WHITE);
        canvas.lines(&[(l + 6.0, t), (l, t + 6.0)], 1.2, WHITE);
        x += 11;
    } else if !mobile.network.is_empty() {
        x += canvas.draw_text(&mobile.network, x, baseline - 14, 1, WHITE) + 3;
    }
    for i in 0..5u8 {
        let color = if !mobile.radio_off && i < mobile.bars { WHITE } else { MUTED };
        let (left, high) = (x as f32 + i as f32 * 4.0, 3.0 + i as f32 * 2.75);
        canvas.shape((left, baseline as f32 - high, 2.5, high), color, |px, py| {
            px >= left && px < left + 2.5 && py >= baseline as f32 - high && py < baseline as f32
        });
    }
    x + 19
}

/// A quarter of a fan that opens to the upper left, from its dot.
fn draw_wifi(canvas: &mut Canvas<'_>, x: i32, baseline: i32, bars: u8) {
    let (cx, cy) = (x as f32 + 14.0, baseline as f32 - 1.6);
    let color = |min| if bars >= min { WHITE } else { MUTED };
    canvas.shape((cx - 1.6, cy - 1.6, 3.2, 3.2), color(1), |px, py| (px - cx).hypot(py - cy) <= 1.6);
    for (r, min) in [(4.5f32, 2), (8.25, 3), (12.0, 4)] {
        canvas.shape((cx - r - 1.0, cy - r - 1.0, r + 1.0, r + 1.0), color(min), |px, py| {
            px <= cx && py <= cy && ((px - cx).hypot(py - cy) - r).abs() <= 0.75
        });
    }
}

fn draw_battery(canvas: &mut Canvas<'_>, bat: &Battery, x: i32, y: i32, w: i32, h: i32) {
    canvas.fill_rect(x, y, w, 1, WHITE);
    canvas.fill_rect(x, y + h - 1, w, 1, WHITE);
    canvas.fill_rect(x, y, 1, h, WHITE);
    canvas.fill_rect(x + w - 1, y, 1, h, WHITE);
    canvas.fill_rect(x + w, y + 3, 2, h - 6, WHITE);

    let color = if bat.percent <= 10 && !bat.charging { LOW_BATTERY } else { WHITE };
    canvas.fill_px((x + 2) * canvas.scale, (y + 2) * canvas.scale, ((w - 4) * canvas.scale * bat.percent.min(100) as i32 / 100).max(1), (h - 4) * canvas.scale, color);

    // A bolt before it while it charges.
    if bat.charging {
        let (l, t) = (x as f32 - 12.0, y as f32 - 1.0);
        canvas.lines(&[(l + 5.0, t), (l + 1.0, t + 7.5), (l + 6.5, t + 6.5), (l + 2.5, t + 14.0)], 1.5, WHITE);
    }
}

/// Renders the bottom navigation bar into `buf` (ARGB8888, `width * height` physical pixels).
pub fn draw_nav_bar(
    buf: &mut [u32],
    width: usize,
    height: usize,
    scale: u32,
    pressed: Option<NavKey>,
) {
    if buf.len() < width * height || width == 0 || height == 0 {
        return;
    }
    let scale = scale.max(1);
    let s = scale as i32;
    let mut canvas = Canvas::new(buf, width, height, scale);
    canvas.clear(BLACK);

    let third = (width as i32) / 3;
    if let Some(key) = pressed {
        let (x0, w) = match key {
            NavKey::Back => (0, third),
            NavKey::Start => (third, third),
            NavKey::Search => (third * 2, width as i32 - third * 2),
        };
        canvas.fill_px(x0, 0, w, height as i32, PRESS_BG);
    }

    let cy = (height as i32) / 2;
    let back_cx = third / 2;
    let start_cx = (width as i32) / 2;
    let search_cx = width as i32 - third / 2;

    // The same signs as in the start screen's bar, on a square of 24.
    let at = |cx: i32| (cx as f32 / s as f32 - 12.0, cy as f32 / s as f32 - 12.0);
    let (x, y) = at(back_cx);
    canvas.lines(&[(x + 21.0, y + 12.0), (x + 4.0, y + 12.0)], 1.5, WHITE);
    canvas.lines(&[(x + 11.0, y + 4.5), (x + 3.5, y + 12.0), (x + 11.0, y + 19.5)], 1.5, WHITE);
    let (x, y) = at(start_cx);
    // An azulejo: a frame and a diamond in it.
    canvas.shape((x + 2.0, y + 2.0, 20.0, 20.0), WHITE, |px, py| {
        let (dx, dy) = ((px - x - 12.0).abs(), (py - y - 12.0).abs());
        dx.max(dy) <= 10.0 && dx.max(dy) >= 8.0 || dx + dy <= 5.5
    });
    let (x, y) = at(search_cx);
    canvas.shape((x + 7.0, y + 2.0, 15.0, 15.0), WHITE, |px, py| ((px - x - 14.5).hypot(py - y - 9.5) - 6.0).abs() <= 0.75);
    canvas.lines(&[(x + 10.2, y + 13.8), (x + 3.0, y + 21.0)], 1.5, WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{Battery, Mobile, Status};

    #[test]
    fn nav_bar_hit_testing() {
        assert_eq!(hit_nav(-1.0, 360), None);
        assert_eq!(hit_nav(360.0, 360), None);
        assert_eq!(hit_nav(10.0, 0), None);

        assert_eq!(hit_nav(0.0, 360), Some(NavKey::Back));
        assert_eq!(hit_nav(119.9, 360), Some(NavKey::Back));
        assert_eq!(hit_nav(120.0, 360), Some(NavKey::Start));
        assert_eq!(hit_nav(239.9, 360), Some(NavKey::Start));
        assert_eq!(hit_nav(240.0, 360), Some(NavKey::Search));
        assert_eq!(hit_nav(359.0, 360), Some(NavKey::Search));
    }

    #[test]
    fn status_bar_renders_visible_pixels() {
        let scale = 3;
        let w = 360 * scale as usize;
        let h = TOP_HEIGHT as usize * scale as usize;
        let mut buf = vec![0u32; w * h];
        let status = Status {
            mobile: Some(Mobile {
                bars: 4,
                network: "5G".into(),
                radio_off: false,
            }),
            wifi: Some(3),
            battery: Some(Battery {
                percent: 82,
                charging: true,
            }),
            time: "14:32".into(),
            light: false,
        };

        draw_status_bar(&mut buf, w, h, scale, &status);

        let lit = buf.iter().filter(|&&p| p == WHITE).count();
        let bg = buf.iter().filter(|&&p| p == BLACK).count();
        assert!(lit > 500, "expected crisp white status pixels, got {lit}");
        assert!(bg > lit, "expected black bar background, got {bg}");
    }

    #[test]
    fn light_is_the_other_way_round() {
        let (w, h) = (480, TOP_HEIGHT as usize);
        let drawn = |light| {
            let mut buf = vec![0u32; w * h];
            draw_status_bar(&mut buf, w, h, 1, &Status { time: "14:32".into(), light, ..Default::default() });
            buf
        };
        let (dark, light) = (drawn(false), drawn(true));
        assert!(dark.iter().zip(&light).all(|(d, l)| *d ^ *l == 0x00FF_FFFF));
        // Nothing under the camera hole.
        assert!(dark.chunks(w).all(|row| row[204..276].iter().all(|p| *p == BLACK)));
    }

    #[test]
    fn volume_goes_with_the_number() {
        let (w, h) = (480, VOLUME_HEIGHT as usize);
        let lit = |percent| {
            let mut buf = vec![0u32; w * h];
            draw_volume(&mut buf, w, h, 1, percent);
            buf[h / 2 * w..(h / 2 + 1) * w][56..w - 72].iter().filter(|p| **p == WHITE).count()
        };
        assert_eq!((lit(0), lit(50), lit(100)), (0, 176, 352));
    }

    #[test]
    fn nav_bar_renders_all_three_icons_and_press_highlight() {
        let scale = 3;
        let w = 360 * scale as usize;
        let h = BOTTOM_HEIGHT as usize * scale as usize;
        let mut normal = vec![0u32; w * h];
        let mut pressed = vec![0u32; w * h];

        draw_nav_bar(&mut normal, w, h, scale, None);
        draw_nav_bar(&mut pressed, w, h, scale, Some(NavKey::Start));

        let third = w / 3;
        for zone in 0..3 {
            let mut white_in_zone = 0;
            for y in 0..h {
                for x in (zone * third)..((zone + 1) * third) {
                    if normal[y * w + x] == WHITE {
                        white_in_zone += 1;
                    }
                }
            }
            assert!(
                white_in_zone > 100,
                "expected visible white icon in zone {zone}, got {white_in_zone}"
            );
        }

        let highlight_px = pressed.iter().filter(|&&p| p == PRESS_BG).count();
        assert!(
            highlight_px > 1000,
            "expected press highlight background pixels, got {highlight_px}"
        );
        assert_ne!(normal, pressed);
    }
}
