// SPDX-License-Identifier: MIT
//! One line of text as a picture, straight from the font's outlines.

use ttf_parser::{Face, OutlineBuilder};

/// How much of each point the text covers, 0 to 255.
pub struct Mask { pub width: usize, pub height: usize, data: Vec<u8> }
impl Mask { pub fn rows(&self) -> impl Iterator<Item = &[u8]> { self.data.chunks(self.width) } }

/// Areas under the outline's lines, summed along each row at the end.
struct Sheet { width: usize, height: usize, sums: Vec<f32>, scale: f32, x: f32, base: f32, at: (f32, f32), first: (f32, f32) }

impl Sheet {
    fn place(&self, x: f32, y: f32) -> (f32, f32) { (self.x + x * self.scale, self.base - y * self.scale) }
    fn line(&mut self, to: (f32, f32)) {
        let from = std::mem::replace(&mut self.at, to);
        if from.1 == to.1 { return }
        let (sign, a, b) = if from.1 < to.1 { (1.0, from, to) } else { (-1.0, to, from) };
        let slope = (b.0 - a.0) / (b.1 - a.1);
        for y in a.1.max(0.0) as usize..(b.1.ceil().max(0.0) as usize).min(self.height) {
            let (y0, y1) = ((y as f32).max(a.1), ((y + 1) as f32).min(b.1));
            if y1 <= y0 { continue }
            let (xa, xb) = (a.0 + (y0 - a.1) * slope, a.0 + (y1 - a.1) * slope);
            let (l, r) = (xa.min(xb).max(0.0), xa.max(xb).max(0.0));
            let full = sign * (y1 - y0);
            // What is right of the line, up to each edge between points.
            let right = |edge: f32| if edge <= l { 0.0 } else if edge >= r { edge - (l + r) / 2.0 } else { (edge - l).powi(2) / (2.0 * (r - l)) };
            let mut before = 0.0;
            for x in l as usize..self.width {
                let here = right((x + 1) as f32) - right(x as f32);
                self.sums[y * self.width + x] += full * (here - before);
                before = here;
                if x as f32 >= r { break }
            }
        }
    }
    fn curve(&mut self, point: impl Fn(f32) -> (f32, f32)) { for i in 1..=12 { self.line(point(i as f32 / 12.0)) } }
}

impl OutlineBuilder for Sheet {
    fn move_to(&mut self, x: f32, y: f32) { self.at = self.place(x, y); self.first = self.at }
    fn line_to(&mut self, x: f32, y: f32) { let p = self.place(x, y); self.line(p) }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, b, c) = (self.at, self.place(x1, y1), self.place(x, y));
        let mix = |t: f32, a: f32, b: f32, c: f32| (1.0 - t).powi(2) * a + 2.0 * t * (1.0 - t) * b + t * t * c;
        self.curve(|t| (mix(t, a.0, b.0, c.0), mix(t, a.1, b.1, c.1)));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.at, self.place(x1, y1), self.place(x2, y2), self.place(x, y));
        let mix = |t: f32, a: f32, b: f32, c: f32, d: f32| { let u = 1.0 - t; u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d };
        self.curve(|t| (mix(t, a.0, b.0, c.0, d.0), mix(t, a.1, b.1, c.1, d.1)));
    }
    fn close(&mut self) { let p = self.first; self.line(p) }
}

/// The text at this size, or nothing if the font can't be read.
pub fn draw(font: &[u8], text: &str, size: f32) -> Option<Mask> {
    let face = Face::parse(font, 0).ok()?;
    let scale = size / f32::from(face.units_per_em());
    let glyphs: Vec<_> = text.chars().map(|c| face.glyph_index(c)).collect::<Option<_>>()?;
    let wide = |g| f32::from(face.glyph_hor_advance(g).unwrap_or(0)) * scale;
    let width = glyphs.iter().map(|&g| wide(g)).sum::<f32>().ceil() as usize + 1;
    let up = f32::from(face.ascender()) * scale;
    let height = (up - f32::from(face.descender()) * scale).ceil() as usize;
    if width > 8192 || height > 8192 || height == 0 { return None }
    let mut sheet = Sheet { width, height, sums: vec![0.0; width * height], scale, x: 0.0, base: up.round(), at: (0.0, 0.0), first: (0.0, 0.0) };
    for g in glyphs {
        face.outline_glyph(g, &mut sheet);
        sheet.x += wide(g);
    }
    let mut data = vec![0; width * height];
    for (out, row) in data.chunks_mut(width).zip(sheet.sums.chunks(width)) {
        let mut sum = 0.0;
        for (o, v) in out.iter_mut().zip(row) { sum += v; *o = (sum.abs().min(1.0) * 255.0).round() as u8 }
    }
    Some(Mask { width, height, data })
}
