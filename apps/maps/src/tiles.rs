// SPDX-License-Identifier: MIT
//! OpenStreetMap PNG tile decoding and viewport compositing into Slint RGBA8 buffers.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Cursor;
use std::path::Path;

use slint::{Rgba8Pixel, SharedPixelBuffer};

use crate::geo::{
    clamp_zoom, lat_lon_to_frac_tile, tile_cache_path, Coord, TileCoord, TILE_SIZE_PX,
};

/// Maximum decoded tiles kept in memory (~16 MiB for 256x256 RGBA8 tiles).
const MAX_CACHED_TILES: usize = 64;
/// Reject malformed tiles with absurd dimensions.
const MAX_TILE_DIM: u32 = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedTile {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8 pixel data (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// A slippy tile placed at pixel offset `(dst_x, dst_y)` relative to the viewport top-left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedTile {
    pub coord: TileCoord,
    pub dst_x: i32,
    pub dst_y: i32,
}

/// Result of compositing cached tiles onto a viewport canvas.
pub struct CompositeResult {
    pub buffer: SharedPixelBuffer<Rgba8Pixel>,
    pub drawn_tiles: usize,
    pub missing_tiles: Vec<TileCoord>,
}

/// Bounded in-memory LRU-like cache of decoded PNG tiles.
#[derive(Default)]
pub struct TileMemoryCache {
    entries: HashMap<TileCoord, DecodedTile>,
    order: VecDeque<TileCoord>,
}

impl TileMemoryCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, coord: &TileCoord) -> Option<&DecodedTile> {
        self.entries.get(coord)
    }

    pub fn insert(&mut self, coord: TileCoord, tile: DecodedTile) {
        if self.entries.contains_key(&coord) {
            self.entries.insert(coord, tile);
            return;
        }
        while self.entries.len() >= MAX_CACHED_TILES {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        self.entries.insert(coord, tile);
        self.order.push_back(coord);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Decodes raw PNG bytes (palette, RGB, RGBA, grayscale, or 16-bit) into RGBA8 pixels.
pub fn decode_png_rgba(bytes: &[u8]) -> Result<DecodedTile, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("invalid png header: {e}"))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| "png output buffer size overflow".to_string())?;
    let mut raw = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut raw)
        .map_err(|e| format!("failed to decode png frame: {e}"))?;

    if info.width == 0 || info.height == 0 || info.width > MAX_TILE_DIM || info.height > MAX_TILE_DIM {
        return Err(format!(
            "unsupported tile dimensions: {}x{}",
            info.width, info.height
        ));
    }

    let frame = &raw[..info.buffer_size()];
    let pixel_count = (info.width as usize) * (info.height as usize);
    let rgba = match info.color_type {
        png::ColorType::Rgba => frame.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for chunk in frame.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for &g in frame {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for chunk in frame.chunks_exact(2) {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        other => return Err(format!("unsupported png color type: {other:?}")),
    };

    if rgba.len() != pixel_count * 4 {
        return Err("decoded png buffer length mismatch".to_string());
    }

    Ok(DecodedTile {
        width: info.width,
        height: info.height,
        rgba,
    })
}

/// Computes the list of OSM slippy tiles intersecting a viewport of `width x height`
/// centered at `(center, zoom)`, along with their destination pixel offsets.
pub fn visible_tiles(center: Coord, zoom: u8, width: u32, height: u32) -> Vec<PlacedTile> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let z = clamp_zoom(zoom);
    let n = 1i64 << z;
    let (cx, cy) = lat_lon_to_frac_tile(center.lat, center.lon, z);
    let origin_px_x = cx * TILE_SIZE_PX - (width as f64) * 0.5;
    let origin_px_y = cy * TILE_SIZE_PX - (height as f64) * 0.5;

    let min_tx = (origin_px_x / TILE_SIZE_PX).floor() as i64;
    let max_tx = ((origin_px_x + width as f64 - 1.0) / TILE_SIZE_PX).floor() as i64;
    let min_ty = (origin_px_y / TILE_SIZE_PX).floor() as i64;
    let max_ty = ((origin_px_y + height as f64 - 1.0) / TILE_SIZE_PX).floor() as i64;

    let mut tiles = Vec::new();
    for ty in min_ty..=max_ty {
        if ty < 0 || ty >= n {
            continue;
        }
        let dst_y = (ty as f64 * TILE_SIZE_PX - origin_px_y).round() as i32;
        for tx in min_tx..=max_tx {
            let wrapped_x = tx.rem_euclid(n) as u32;
            let dst_x = (tx as f64 * TILE_SIZE_PX - origin_px_x).round() as i32;
            tiles.push(PlacedTile {
                coord: TileCoord {
                    z,
                    x: wrapped_x,
                    y: ty as u32,
                },
                dst_x,
                dst_y,
            });
        }
    }
    tiles
}

/// Composites all locally cached tiles for the viewport into an RGBA8 `SharedPixelBuffer`.
/// Uncached areas stay transparent (`alpha = 0`) so the Slint fallback grid shows through.
pub fn compose_viewport(
    center: Coord,
    zoom: u8,
    width: u32,
    height: u32,
    tiles_dir: &Path,
    cache: &mut TileMemoryCache,
) -> CompositeResult {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    let placed = visible_tiles(center, zoom, width, height);
    let mut drawn_tiles = 0usize;
    let mut missing_tiles = Vec::new();

    let dst_bytes = buffer.make_mut_bytes();
    let canvas_w = width as i32;
    let canvas_h = height as i32;

    for tile in placed {
        if cache.get(&tile.coord).is_none() {
            let path = tile_cache_path(tiles_dir, tile.coord);
            match fs::read(&path).ok().and_then(|b| decode_png_rgba(&b).ok()) {
                Some(decoded) => cache.insert(tile.coord, decoded),
                None => {
                    if !missing_tiles.contains(&tile.coord) {
                        missing_tiles.push(tile.coord);
                    }
                    continue;
                }
            }
        }

        if let Some(decoded) = cache.get(&tile.coord) {
            blit_tile(
                dst_bytes,
                canvas_w,
                canvas_h,
                decoded,
                tile.dst_x,
                tile.dst_y,
            );
            drawn_tiles += 1;
        }
    }

    CompositeResult {
        buffer,
        drawn_tiles,
        missing_tiles,
    }
}

fn blit_tile(
    dst: &mut [u8],
    canvas_w: i32,
    canvas_h: i32,
    tile: &DecodedTile,
    dst_x: i32,
    dst_y: i32,
) {
    let tile_w = tile.width as i32;
    let tile_h = tile.height as i32;

    let src_x0 = (-dst_x).max(0);
    let src_y0 = (-dst_y).max(0);
    let src_x1 = (canvas_w - dst_x).min(tile_w);
    let src_y1 = (canvas_h - dst_y).min(tile_h);

    if src_x0 >= src_x1 || src_y0 >= src_y1 {
        return;
    }

    let copy_px = (src_x1 - src_x0) as usize;
    let copy_bytes = copy_px * 4;
    let src_stride = (tile.width as usize) * 4;
    let dst_stride = (canvas_w as usize) * 4;

    for sy in src_y0..src_y1 {
        let dy = (dst_y + sy) as usize;
        let dx = (dst_x + src_x0) as usize;
        let src_off = (sy as usize) * src_stride + (src_x0 as usize) * 4;
        let dst_off = dy * dst_stride + dx * 4;
        dst[dst_off..dst_off + copy_bytes]
            .copy_from_slice(&tile.rgba[src_off..src_off + copy_bytes]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::{lat_lon_to_tile, MAX_ZOOM, MIN_ZOOM};

    /// Encodes a solid-color RGB or RGBA PNG of `w x h` pixels for testing.
    fn encode_solid_png(w: u32, h: u32, color_type: png::ColorType, pixel: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, w, h);
            encoder.set_color(color_type);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let mut data = Vec::with_capacity((w * h) as usize * pixel.len());
            for _ in 0..(w * h) {
                data.extend_from_slice(pixel);
            }
            writer.write_image_data(&data).unwrap();
        }
        out
    }

    /// Encodes an indexed-palette PNG (common for OSM raster tiles).
    fn encode_indexed_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, w, h);
            encoder.set_color(png::ColorType::Indexed);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_palette(vec![rgb[0], rgb[1], rgb[2]]);
            let mut writer = encoder.write_header().unwrap();
            let data = vec![0u8; (w * h) as usize];
            writer.write_image_data(&data).unwrap();
        }
        out
    }

    #[test]
    fn decode_rgb_rgba_grayscale_and_indexed_pngs() {
        let rgb_png = encode_solid_png(4, 4, png::ColorType::Rgb, &[12, 34, 56]);
        let decoded = decode_png_rgba(&rgb_png).unwrap();
        assert_eq!((decoded.width, decoded.height), (4, 4));
        assert_eq!(&decoded.rgba[0..4], &[12, 34, 56, 255]);

        let rgba_png = encode_solid_png(2, 2, png::ColorType::Rgba, &[90, 80, 70, 200]);
        let decoded = decode_png_rgba(&rgba_png).unwrap();
        assert_eq!(&decoded.rgba[0..4], &[90, 80, 70, 200]);

        let gray_png = encode_solid_png(2, 2, png::ColorType::Grayscale, &[128]);
        let decoded = decode_png_rgba(&gray_png).unwrap();
        assert_eq!(&decoded.rgba[0..4], &[128, 128, 128, 255]);

        let indexed_png = encode_indexed_png(8, 8, [200, 220, 240]);
        let decoded = decode_png_rgba(&indexed_png).unwrap();
        assert_eq!((decoded.width, decoded.height), (8, 8));
        assert_eq!(&decoded.rgba[0..4], &[200, 220, 240, 255]);

        assert!(decode_png_rgba(b"not a png").is_err());
    }

    #[test]
    fn compose_viewport_blits_cached_tiles_and_falls_back_when_offline() {
        let tmp = tempfile::tempdir().unwrap();
        let tiles_dir = tmp.path().join("tiles");
        let lisbon = Coord::new(38.7223, -9.1393);
        let mut cache = TileMemoryCache::new();

        // Offline with no cached tiles: 0 drawn, all visible tiles reported missing, buffer transparent.
        let empty = compose_viewport(lisbon, 13, 448, 320, &tiles_dir, &mut cache);
        assert_eq!(empty.drawn_tiles, 0);
        assert!(!empty.missing_tiles.is_empty());
        assert!(empty.buffer.as_bytes().iter().all(|&b| b == 0));

        // Write a real 256x256 PNG for the center tile of Lisbon at zoom 13.
        let center_tile = lat_lon_to_tile(lisbon.lat, lisbon.lon, 13);
        let tile_path = tile_cache_path(&tiles_dir, center_tile);
        fs::create_dir_all(tile_path.parent().unwrap()).unwrap();
        let png_bytes = encode_solid_png(256, 256, png::ColorType::Rgb, &[42, 128, 210]);
        fs::write(&tile_path, &png_bytes).unwrap();

        let composed = compose_viewport(lisbon, 13, 448, 320, &tiles_dir, &mut cache);
        assert_eq!(composed.drawn_tiles, 1);
        assert!(!composed.missing_tiles.contains(&center_tile));
        assert_eq!(cache.len(), 1);

        // Center pixel of the canvas MUST be covered by the center tile with exact RGB(42, 128, 210, 255).
        let center_off = ((320 / 2) * 448 + (448 / 2)) * 4;
        let bytes = composed.buffer.as_bytes();
        assert_eq!(&bytes[center_off..center_off + 4], &[42, 128, 210, 255]);
    }

    #[test]
    fn visible_tiles_covers_zoom_2_to_18_and_wraps_antimeridian() {
        let dateline = Coord::new(0.0, 179.9);
        for z in [MIN_ZOOM, 5, 13, MAX_ZOOM] {
            let placed = visible_tiles(dateline, z, 448, 320);
            assert!(!placed.is_empty(), "zoom {z} should have visible tiles");
            let max_idx = (1u32 << z) - 1;
            for p in &placed {
                assert_eq!(p.coord.z, z);
                assert!(p.coord.x <= max_idx);
                assert!(p.coord.y <= max_idx);
            }
        }
        // At zoom 2 around the antimeridian, both x=0 and x=3 should appear.
        let z2 = visible_tiles(dateline, MIN_ZOOM, 448, 320);
        assert!(z2.iter().any(|p| p.coord.x == 0));
        assert!(z2.iter().any(|p| p.coord.x == 3));
    }
}
