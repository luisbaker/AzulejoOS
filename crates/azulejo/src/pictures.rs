// SPDX-License-Identifier: MIT
//! The user's pictures: where they are, when they were taken, small copies of
//! them, and the ones behind the lock and the tiles. All of it is slow, so it
//! belongs on other threads: `Loader` has them.

use std::{
    collections::HashMap, fs, hash::{DefaultHasher, Hash, Hasher}, io::{self, Read}, panic,
    path::{Path, PathBuf}, sync::{Arc, Condvar, Mutex}, thread, time::UNIX_EPOCH,
};

use chrono::{Local, NaiveDateTime, TimeZone};
use image::{codecs::jpeg::JpegEncoder, imageops, DynamicImage, ImageDecoder, ImageReader, Limits, RgbImage};
use serde::{Deserialize, Serialize};
use slint::{Rgb8Pixel, SharedPixelBuffer};

use crate::paths;

/// What crosses from a thread to the window's: `Image::from_rgb8` takes it.
pub type Pixels = SharedPixelBuffer<Rgb8Pixel>;

/// A side of the small copies: a quarter of the first phone's 1440 pixels.
pub const THUMB: u32 = 360;
/// The first phone's screen, which the pictures behind things are cut to.
pub const SCREEN: (u32, u32) = (1440, 3120);
/// Larger ones don't fit in every graphics chip.
pub const LARGEST: u32 = 4096;
const DEEP: usize = 8;
const MOST_THUMBS: usize = 20_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Picture { pub path: PathBuf, /// When it was taken, or else changed.
    pub at: i64 }
impl Picture {
    /// The folder it is in.
    pub fn album(&self) -> &Path { self.path.parent().unwrap_or(&self.path) }
}

pub fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "webp", "gif"].contains(&e.to_ascii_lowercase().as_str()))
}

// ---------------------------------------------------------- finding them
#[derive(Default, Serialize, Deserialize, PartialEq, Clone)]
struct Known { size: u64, changed: i64, at: i64 }

fn changed(m: &fs::Metadata) -> i64 { m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |t| t.as_millis() as i64) }

fn walk(dir: &Path, deep: usize, found: &mut Vec<(PathBuf, fs::Metadata)>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with('.') { continue }
        // Not through links, which can go round.
        let (path, Ok(m)) = (e.path(), e.metadata()) else { continue };
        if m.is_dir() && deep > 0 { walk(&path, deep - 1, found) } else if m.is_file() && is_picture(&path) { found.push((path, m)) }
    }
}

/// Every picture in Pictures, Downloads and DCIM, the newest first. What was
/// read of a file before is kept, and read again only when the file changed.
pub fn find() -> Vec<Picture> {
    let mut files = Vec::new();
    for folder in ["Pictures", "Downloads", "DCIM"] { walk(&paths::home().join(folder), DEEP, &mut files) }
    let index = paths::cache().join("pictures.json");
    let before: HashMap<PathBuf, Known> = fs::read_to_string(&index).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let now: HashMap<PathBuf, Known> = files.into_iter().map(|(path, m)| {
        let (size, changed) = (m.len(), changed(&m));
        let known = before.get(&path).filter(|k| (k.size, k.changed) == (size, changed)).cloned()
            .unwrap_or_else(|| Known { size, changed, at: taken(&path).unwrap_or(changed) });
        (path, known)
    }).collect();
    if now != before {
        if let Err(e) = paths::write_atomic(&index, &serde_json::to_string(&now).unwrap_or_default()) { eprintln!("azulejo: pictures: {e}") }
    }
    let mut all: Vec<_> = now.into_iter().map(|(path, k)| Picture { path, at: k.at }).collect();
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
    all
}

/// When the camera took it, from the first part of a JPEG.
fn taken(path: &Path) -> Option<i64> {
    let mut b = Vec::new();
    fs::File::open(path).ok()?.take(1 << 17).read_to_end(&mut b).ok()?;
    if b.get(..2)? != [0xFF, 0xD8] { return None }
    let mut at = 2;
    loop {
        let head = b.get(at..at + 4)?;
        if head[0] != 0xFF || head[1] == 0xDA { return None }
        let long = u16::from_be_bytes([head[2], head[3]]) as usize;
        let body = b.get(at + 4..(at + 2 + long).min(b.len()))?;
        if let (0xE1, Some(tiff)) = (head[1], body.strip_prefix(b"Exif\0\0")) { return date(tiff) }
        at += 2 + long;
    }
}

/// DateTimeOriginal, or DateTime, from an Exif block.
fn date(t: &[u8]) -> Option<i64> {
    let little = t.get(..2)? == b"II";
    let n = |at: usize, long: usize| -> Option<usize> {
        let b = t.get(at..at.checked_add(long)?)?;
        let sum = |all: &mut dyn Iterator<Item = &u8>| all.fold(0, |n, b| n << 8 | *b as usize);
        Some(if little { sum(&mut b.iter().rev()) } else { sum(&mut b.iter()) })
    };
    // The value of a tag in the list at `list`.
    let tag = |list: usize, id: usize| -> Option<usize> {
        (0..n(list, 2)?).map(|i| list + 2 + i * 12).find(|e| n(*e, 2) == Some(id)).and_then(|e| n(e + 8, 4))
    };
    let first = n(4, 4)?;
    let at = tag(first, 0x8769).and_then(|l| tag(l, 0x9003)).or_else(|| tag(first, 0x0132))?;
    let text = std::str::from_utf8(t.get(at..at.checked_add(19)?)?).ok()?;
    let time = NaiveDateTime::parse_from_str(text, "%Y:%m:%d %H:%M:%S").ok()?;
    Some(Local.from_local_datetime(&time).earliest()?.timestamp_millis())
}

// ---------------------------------------------------------- reading them
/// Turned as the camera was held. A broken file, or one that wants too much
/// memory, is an error and never the end of the app.
fn decode(path: &Path) -> Option<DynamicImage> {
    let read = || -> image::ImageResult<DynamicImage> {
        let mut reader = ImageReader::open(path)?.with_guessed_format()?;
        let mut limits = Limits::default();
        limits.max_alloc = Some(600 << 20);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let turned = decoder.orientation()?;
        let mut picture = DynamicImage::from_decoder(decoder)?;
        picture.apply_orientation(turned);
        Ok(picture)
    };
    panic::catch_unwind(panic::AssertUnwindSafe(read)).ok()?.ok()
}

/// Without what can be seen through, which is white.
fn solid(p: DynamicImage) -> RgbImage {
    if !p.color().has_alpha() { return p.into_rgb8() }
    let p = p.into_rgba8();
    RgbImage::from_fn(p.width(), p.height(), |x, y| {
        let [r, g, b, a] = p.get_pixel(x, y).0;
        image::Rgb([r, g, b].map(|c| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8))
    })
}

/// As large as fits in a square of `side`, and never larger than it is.
fn inside(p: DynamicImage, side: u32) -> RgbImage {
    let (w, h) = (p.width(), p.height());
    if w.max(h) <= side { return solid(p) }
    let by = side as f64 / w.max(h) as f64;
    let to = |n: u32| ((n as f64 * by).round() as u32).max(1);
    imageops::thumbnail(&solid(p), to(w), to(h))
}

/// The middle of it, in the shape of `w` × `h`, and no larger than it is.
fn cover(p: DynamicImage, w: u32, h: u32) -> RgbImage {
    let (pw, ph) = (p.width() as u64, p.height() as u64);
    let (cw, ch) = if pw * h as u64 > ph * w as u64 { ((ph * w as u64 / h as u64).max(1), ph) } else { (pw, (pw * h as u64 / w as u64).max(1)) };
    let cut = solid(p.crop_imm(((pw - cw) / 2) as u32, ((ph - ch) / 2) as u32, cw as u32, ch as u32));
    if cut.width() <= w { cut } else { imageops::thumbnail(&cut, w, h) }
}

fn pixels(p: &RgbImage) -> Pixels { SharedPixelBuffer::clone_from_slice(p.as_raw(), p.width(), p.height()) }

fn save(p: &RgbImage, to: &Path, quality: u8) -> io::Result<()> {
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(p).map_err(io::Error::other)?;
    paths::write_bytes(to, &bytes)
}

/// Where a copy of this picture goes in `folder`: another name when it changes.
pub fn copy_name(path: &Path, folder: &Path) -> Option<PathBuf> {
    let m = fs::metadata(path).ok()?;
    let mut h = DefaultHasher::new();
    (path, m.len(), changed(&m)).hash(&mut h);
    Some(folder.join(format!("{:016x}.jpg", h.finish())))
}

/// A small square copy, kept for the next time.
pub fn thumb(path: &Path) -> Option<Pixels> {
    let file = copy_name(path, &paths::cache().join("thumbs"))?;
    if let Some(p) = file.is_file().then(|| decode(&file)).flatten() { return Some(pixels(&p.into_rgb8())) }
    let small = cover(decode(path)?, THUMB, THUMB);
    if let Err(e) = save(&small, &file, 85) { eprintln!("azulejo: thumbnail: {e}") }
    Some(pixels(&small))
}

pub fn whole(path: &Path, side: u32) -> Option<Pixels> { Some(pixels(&inside(decode(path)?, side.min(LARGEST)))) }

/// Width and height, as it is seen, without reading all of it.
pub fn size(path: &Path) -> Option<(u32, u32)> {
    let mut d = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let ((w, h), turned) = (d.dimensions(), d.orientation().ok()?);
    use image::metadata::Orientation::*;
    Some(if matches!(turned, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) { (h, w) } else { (w, h) })
}

/// A copy for a wide live tile.
pub fn for_tile(path: &Path, to: &Path) -> bool {
    decode(path).is_some_and(|p| save(&cover(p, 906, 444), to, 85).is_ok())
}

/// Throws the small copies away when there are too many of them.
pub fn tidy() {
    let dir = paths::cache().join("thumbs");
    if fs::read_dir(&dir).is_ok_and(|d| d.count() > MOST_THUMBS) { let _ = fs::remove_dir_all(dir); }
}

// --------------------------------------------- behind the lock and the tiles
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Behind { Lock, Start }
impl Behind {
    /// The picture's copy, in the shape of the screen. The start screen shows
    /// it while it is there.
    pub fn file(self) -> PathBuf {
        paths::data().join("azulejo/behind").join(match self { Behind::Lock => "lock.jpg", Behind::Start => "start.jpg" })
    }
    pub fn set(self, path: &Path) -> bool {
        let Some(p) = decode(path) else { return false };
        save(&cover(p, SCREEN.0, SCREEN.1), &self.file(), 90).map_err(|e| eprintln!("azulejo: picture: {e}")).is_ok()
    }
    pub fn clear(self) -> bool {
        match fs::remove_file(self.file()) { Err(e) => e.kind() == io::ErrorKind::NotFound, Ok(()) => true }
    }
    /// Changes when the picture does; nothing without one.
    pub fn stamp(self) -> Option<(i64, u64)> { fs::metadata(self.file()).ok().map(|m| (changed(&m), m.len())) }
}

// --------------------------------------------------------------- threads
/// What to read, and how large.
pub enum Want { Thumb(PathBuf), Whole(PathBuf, u32) }

struct Queue<K> { jobs: Vec<(K, Want)>, closed: bool }
/// Reads pictures beside the window. What was asked last is read first, as it
/// is what is on the screen now.
pub struct Loader<K: Send + 'static>(Arc<(Mutex<Queue<K>>, Condvar)>);

impl<K: Send + 'static> Loader<K> {
    /// `done` is called from those threads; nothing means it can't be read.
    pub fn new(done: impl Fn(K, Option<Pixels>) + Send + Sync + 'static) -> Self {
        let queue = Arc::new((Mutex::new(Queue { jobs: Vec::new(), closed: false }), Condvar::new()));
        let done = Arc::new(done);
        for _ in 0..2 {
            let (queue, done) = (queue.clone(), done.clone());
            thread::spawn(move || loop {
                let (key, want) = {
                    let mut q = queue.0.lock().unwrap();
                    loop {
                        if q.closed { return }
                        if let Some(job) = q.jobs.pop() { break job }
                        q = queue.1.wait(q).unwrap();
                    }
                };
                done(key, match want { Want::Thumb(p) => thumb(&p), Want::Whole(p, side) => whole(&p, side) });
            });
        }
        Loader(queue)
    }
    /// Again for one that waits: it comes sooner.
    pub fn ask(&self, key: K, want: Want) where K: PartialEq {
        let mut q = self.0.0.lock().unwrap();
        q.jobs.retain(|(k, _)| *k != key);
        q.jobs.push((key, want));
        drop(q);
        self.0.1.notify_one();
    }
    /// Those that aren't being read yet aren't wanted any more.
    pub fn forget(&self, which: impl Fn(&K) -> bool) { self.0.0.lock().unwrap().jobs.retain(|(k, _)| !which(k)) }
}
impl<K: Send + 'static> Drop for Loader<K> {
    fn drop(&mut self) {
        let mut q = self.0.0.lock().unwrap();
        q.closed = true;
        q.jobs.clear();
        drop(q);
        self.0.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exif(little: bool) -> Vec<u8> {
        let (two, four) = (|n: u16| if little { n.to_le_bytes() } else { n.to_be_bytes() }, |n: u32| if little { n.to_le_bytes() } else { n.to_be_bytes() });
        let mut t = if little { b"II".to_vec() } else { b"MM".to_vec() };
        t.extend(two(42)); t.extend(four(8));
        // One entry that says where the second list is, and that list's date.
        t.extend(two(1)); t.extend(two(0x8769)); t.extend(two(4)); t.extend(four(1)); t.extend(four(26)); t.extend(four(0));
        t.extend(two(1)); t.extend(two(0x9003)); t.extend(two(2)); t.extend(four(20)); t.extend(four(44)); t.extend(four(0));
        t.extend(b"2024:07:03 18:30:00\0");
        t
    }

    #[test]
    fn the_cameras_date() {
        let want = Local.with_ymd_and_hms(2024, 7, 3, 18, 30, 0).unwrap().timestamp_millis();
        for little in [true, false] {
            assert_eq!(date(&exif(little)), Some(want));
            // Cut anywhere, it is nothing and not a crash.
            for n in 0..exif(little).len() - 1 { assert_eq!(date(&exif(little)[..n]), None, "{n}") }
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.jpg");
        let mut b = vec![0xFF, 0xD8, 0xFF, 0xE1];
        b.extend((exif(true).len() as u16 + 8).to_be_bytes());
        b.extend(b"Exif\0\0"); b.extend(exif(true));
        fs::write(&file, b).unwrap();
        assert_eq!(taken(&file), Some(want));
        assert!(decode(&file).is_none(), "and there is no picture in it");
    }

    #[test]
    fn shapes() {
        let p = |w, h| DynamicImage::ImageRgb8(RgbImage::new(w, h));
        let size = |p: RgbImage| (p.width(), p.height());
        assert_eq!(size(cover(p(4000, 3000), 360, 360)), (360, 360));
        assert_eq!(size(cover(p(4000, 3000), 1440, 3120)), (1384, 3000), "not made larger");
        assert_eq!(size(cover(p(5, 4000), 906, 444)), (5, 2));
        assert_eq!(size(cover(p(1, 1), 1440, 3120)), (1, 1));
        assert_eq!(size(inside(p(8000, 100), 4096)), (4096, 51));
        assert_eq!(size(inside(p(300, 200), 4096)), (300, 200));
        let mut glass = image::RgbaImage::new(1, 1);
        glass.put_pixel(0, 0, image::Rgba([10, 10, 10, 0]));
        assert_eq!(solid(DynamicImage::ImageRgba8(glass)).get_pixel(0, 0).0, [255; 3]);
    }
}
