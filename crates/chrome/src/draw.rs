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
pub const MUTED: u32 = 0xFF4D_4D4D;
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

    fn set_px(&mut self, x: i32, y: i32, color: u32) {
        if x >= 0 && y >= 0 && x < self.width && y < self.height {
            self.buf[(y * self.width + x) as usize] = color;
        }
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

    /// Strokes a hollow rectangle in logical coordinates with stroke `t` logical px.
    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, color: u32) {
        self.fill_rect(x, y, w, t, color);
        self.fill_rect(x, y + h - t, w, t, color);
        self.fill_rect(x, y, t, h, color);
        self.fill_rect(x + w - t, y, t, h, color);
    }

    /// Draws a thick line segment in physical pixels using integer stepping.
    fn draw_line_px(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, color: u32) {
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        let steps = dx.max(dy).max(1);
        let half = thickness / 2;
        for i in 0..=steps {
            let x = x0 + (x1 - x0) * i / steps;
            let y = y0 + (y1 - y0) * i / steps;
            self.fill_px(x - half, y - half, thickness, thickness, color);
        }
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
        if let Some(mask) = font().and_then(|f| azulejo_splash::text::draw(f, text, TEXT_SIZE * self.scale as f32)) {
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

fn char_advance(ch: char, cell: i32) -> i32 {
    match ch {
        ':' => 3 * cell,
        ' ' => 4 * cell,
        _ => 6 * cell,
    }
}

/// Logical size of the letters, as on the start screen's bar.
const TEXT_SIZE: f32 = 16.0;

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
    if let Some(mask) = font().and_then(|f| azulejo_splash::text::draw(f, text, TEXT_SIZE)) {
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
    let baseline = (logical_h + 12) / 2;

    // Left cluster: cellular signal + network label + Wi-Fi
    let mut left_x = 24;
    if let Some(mobile) = &status.mobile {
        left_x = draw_mobile(&mut canvas, mobile, left_x, baseline, text_y, cell);
        left_x += 8;
    }
    if let Some(wifi_bars) = status.wifi {
        draw_wifi(&mut canvas, left_x, baseline, wifi_bars);
    }

    // Right cluster (laid out right-to-left): clock, battery percentage, battery icon
    let mut right_x = logical_w - 24;
    if !status.time.is_empty() {
        let tw = text_width(&status.time, cell);
        right_x -= tw;
        canvas.draw_text(&status.time, right_x, text_y, cell, WHITE);
        right_x -= 10;
    }

    if let Some(bat) = &status.battery {
        let pct_str = format!("{}%", bat.percent.min(100));
        let pw = text_width(&pct_str, cell);
        right_x -= pw;
        canvas.draw_text(&pct_str, right_x, text_y, cell, WHITE);
        right_x -= 6;

        let bat_w = 20;
        let bat_h = 10;
        right_x -= bat_w + 2; // body + 2px terminal nub
        let bat_y = (logical_h - bat_h) / 2;
        draw_battery(&mut canvas, bat, right_x, bat_y, bat_w, bat_h);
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

fn draw_mobile(
    canvas: &mut Canvas<'_>,
    mobile: &Mobile,
    x: i32,
    baseline: i32,
    text_y: i32,
    cell: i32,
) -> i32 {
    let bar_w = 2;
    let gap = 2;
    let heights = [4, 6, 8, 10, 12];
    for (i, &h) in heights.iter().enumerate() {
        let bx = x + i as i32 * (bar_w + gap);
        let color = if !mobile.radio_off && (i as u8) < mobile.bars {
            WHITE
        } else {
            MUTED
        };
        canvas.fill_rect(bx, baseline - h, bar_w, h, color);
    }
    let mut next_x = x + 5 * (bar_w + gap);

    if mobile.radio_off {
        // Small X indicator when radio is off
        let s = canvas.scale;
        let x0 = (next_x + 1) * s;
        let y0 = (baseline - 9) * s;
        let sz = 6 * s;
        let t = s.max(1);
        canvas.draw_line_px(x0, y0, x0 + sz, y0 + sz, t, WHITE);
        canvas.draw_line_px(x0 + sz, y0, x0, y0 + sz, t, WHITE);
        next_x += 10;
    } else if !mobile.network.is_empty() {
        next_x += 3;
        let nw = canvas.draw_text(&mobile.network, next_x, text_y, cell, WHITE);
        next_x += nw;
    }
    next_x
}

fn draw_wifi(canvas: &mut Canvas<'_>, x: i32, baseline: i32, bars: u8) {
    let s = canvas.scale;
    let cx = (x + 7) * s;
    let cy = (baseline - 1) * s;

    // Base dot
    let dot_color = if bars >= 1 { WHITE } else { MUTED };
    canvas.fill_px(cx - s, cy - s, 2 * s, 2 * s, dot_color);

    // Three concentric upper-quadrant arcs
    let radii = [(4, 2), (7, 3), (10, 4)];
    for &(r_log, min_bar) in &radii {
        let r = r_log * s;
        let color = if bars >= min_bar { WHITE } else { MUTED };
        let r_inner_sq = (r - s).max(0).pow(2);
        let r_outer_sq = (r + s / 2).pow(2);
        for dy in -r..=0 {
            for dx in -r..=r {
                // Keep within ~90-degree upward cone (|dx| <= |dy|)
                if dx.abs() <= -dy {
                    let d2 = dx * dx + dy * dy;
                    if d2 >= r_inner_sq && d2 <= r_outer_sq {
                        canvas.set_px(cx + dx, cy + dy, color);
                    }
                }
            }
        }
    }
}

fn draw_battery(canvas: &mut Canvas<'_>, bat: &Battery, x: i32, y: i32, w: i32, h: i32) {
    // Outer frame and right-side positive terminal nub
    canvas.stroke_rect(x, y, w, h, 1, WHITE);
    canvas.fill_rect(x + w, y + 3, 2, h - 6, WHITE);

    // Inner fill bar
    let inner_max = w - 4;
    let fill_w = ((inner_max as u32 * bat.percent.min(100) as u32) / 100) as i32;
    let fill_color = if bat.percent <= 15 && !bat.charging {
        LOW_BATTERY
    } else {
        WHITE
    };
    if fill_w > 0 {
        canvas.fill_rect(x + 2, y + 2, fill_w, h - 4, fill_color);
    }

    // Crisp charging bolt placed just to the left of the battery body
    if bat.charging {
        let s = canvas.scale;
        let bx = (x - 6) * s;
        let by = (y + 1) * s;
        let t = s.max(1);
        canvas.draw_line_px(bx + 3 * s, by, bx, by + 4 * s, t, WHITE);
        canvas.draw_line_px(bx, by + 4 * s, bx + 3 * s, by + 4 * s, t, WHITE);
        canvas.draw_line_px(bx + 3 * s, by + 4 * s, bx + s, by + 8 * s, t, WHITE);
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

    draw_back_icon(&mut canvas, back_cx, cy, s);
    draw_start_icon(&mut canvas, start_cx, cy, s);
    draw_search_icon(&mut canvas, search_cx, cy, s);
}

/// Crisp left-pointing back arrow (`←`).
fn draw_back_icon(canvas: &mut Canvas<'_>, cx: i32, cy: i32, s: i32) {
    let stroke = (2 * s).max(2);
    let half_w = 8 * s;
    let head = 6 * s;
    let tip_x = cx - half_w;
    let tail_x = cx + half_w;

    // Horizontal shaft
    canvas.draw_line_px(tip_x, cy, tail_x, cy, stroke, WHITE);
    // Upper and lower 45-degree arrowhead wings
    canvas.draw_line_px(tip_x, cy, tip_x + head, cy - head, stroke, WHITE);
    canvas.draw_line_px(tip_x, cy, tip_x + head, cy + head, stroke, WHITE);
}

/// Crisp 4-tile Azulejo Start mark (2x2 flat squares).
fn draw_start_icon(canvas: &mut Canvas<'_>, cx: i32, cy: i32, s: i32) {
    let tile = 7 * s;
    let gap = 2 * s;
    let total = tile * 2 + gap;
    let x0 = cx - total / 2;
    let y0 = cy - total / 2;

    canvas.fill_px(x0, y0, tile, tile, WHITE);
    canvas.fill_px(x0 + tile + gap, y0, tile, tile, WHITE);
    canvas.fill_px(x0, y0 + tile + gap, tile, tile, WHITE);
    canvas.fill_px(x0 + tile + gap, y0 + tile + gap, tile, tile, WHITE);
}

/// Crisp magnifying glass (`⌕`) icon.
fn draw_search_icon(canvas: &mut Canvas<'_>, cx: i32, cy: i32, s: i32) {
    let r = 6 * s;
    let stroke = (2 * s).max(2);
    let ox = cx - 2 * s;
    let oy = cy - 2 * s;

    let r_inner_sq = (r - stroke).max(0).pow(2);
    let r_outer_sq = r * r;
    for dy in -r..=r {
        for dx in -r..=r {
            let d2 = dx * dx + dy * dy;
            if d2 >= r_inner_sq && d2 <= r_outer_sq {
                canvas.set_px(ox + dx, oy + dy, WHITE);
            }
        }
    }

    // Diagonal handle extending down-right from circle edge
    let start_offset = (r * 7) / 10;
    let hx0 = ox + start_offset;
    let hy0 = oy + start_offset;
    let hx1 = hx0 + 5 * s;
    let hy1 = hy0 + 5 * s;
    canvas.draw_line_px(hx0, hy0, hx1, hy1, stroke, WHITE);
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
