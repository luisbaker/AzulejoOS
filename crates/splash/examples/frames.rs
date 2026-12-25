// SPDX-License-Identifier: MIT
//! Draws the start-up picture without a phone, into FOLDER: `mark.png` at the
//! phone's size, `frames.png` with its moments side by side, and `boot.gif`.
//!   frames FOLDER [FONT]

use azulejo_splash::{Look, Moment, Splash, FORMED, WAVE};
use std::{fs::File, time::Duration};

struct Picture { width: usize, height: usize, rgb: Vec<u8> }

fn shot(splash: &Splash, (width, height): (usize, usize), ms: u64) -> Picture {
    let area = splash.area;
    let mut part = vec![0; area.width * area.height];
    splash.draw(&Moment::at(Duration::from_millis(ms), false), &mut part);
    let mut rgb = vec![0u8; width * height * 3];
    for (i, p) in part.iter().enumerate() {
        let at = ((area.y + i / area.width) * width + area.x + i % area.width) * 3;
        rgb[at..at + 3].copy_from_slice(&p.to_be_bytes()[1..]);
    }
    Picture { width, height, rgb }
}

fn save(path: String, p: &Picture) {
    let mut png = png::Encoder::new(File::create(path).unwrap(), p.width as u32, p.height as u32);
    png.set_color(png::ColorType::Rgb);
    png.write_header().unwrap().write_image_data(&p.rgb).unwrap();
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args.next().expect("frames FOLDER [FONT]");
    let font = args.next().map(|f| std::fs::read(f).unwrap()).or_else(azulejo_splash::font);
    let screen = |size: (usize, usize)| (Splash::new(size.0, size.1, Look::default(), font.as_deref()), size);

    let (splash, size) = screen((1440, 3120));
    save(format!("{folder}/mark.png"), &shot(&splash, size, FORMED as u64));

    let (splash, size) = screen((288, 624));
    let wave = (FORMED + WAVE) as u64;
    let times = [120, 300, 560, 700, 820, 950, 1100, 1300, FORMED as u64, wave - 600, wave - 400, wave - 200];
    let mut sheet = Picture { width: 6 * (size.0 + 8), height: 2 * (size.1 + 8), rgb: vec![70; 6 * (size.0 + 8) * 2 * (size.1 + 8) * 3] };
    for (i, ms) in times.into_iter().enumerate() {
        let p = shot(&splash, size, ms);
        for (y, row) in p.rgb.chunks(p.width * 3).enumerate() {
            let at = ((i / 6 * (size.1 + 8) + y) * sheet.width + i % 6 * (size.0 + 8)) * 3;
            sheet.rgb[at..at + row.len()].copy_from_slice(row);
        }
    }
    save(format!("{folder}/frames.png"), &sheet);

    let (splash, size) = screen((480, 1040));
    let mut gif = gif::Encoder::new(File::create(format!("{folder}/boot.gif")).unwrap(), size.0 as u16, size.1 as u16, &[]).unwrap();
    gif.set_repeat(gif::Repeat::Infinite).unwrap();
    for ms in (0..wave + WAVE as u64).step_by(30) {
        let mut frame = gif::Frame::from_rgb_speed(size.0 as u16, size.1 as u16, &shot(&splash, size, ms).rgb, 10);
        frame.delay = 3;
        gif.write_frame(&frame).unwrap();
    }
    println!("{:?}", splash.area);
}
