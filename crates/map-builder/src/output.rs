//! Writing the map files.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use image::{Rgb, RgbImage, Rgba, RgbaImage};

use crate::BuiltMap;
use crate::partition::WATER;

pub const MAP_FILE: &str = "map.ron";
pub const ID_TEXTURE: &str = "locations.png";
pub const PREVIEW: &str = "preview.png";

/// Writes `map.ron`, `locations.png` and `preview.png` into `dir`.
pub fn write(built: &BuiltMap, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let config = ron::ser::PrettyConfig::new().depth_limit(2);
    let text = ron::ser::to_string_pretty(&built.map, config)?;
    fs::write(dir.join(MAP_FILE), text)?;
    id_texture(built).save(dir.join(ID_TEXTURE))?;
    preview(built).save(dir.join(PREVIEW))?;
    Ok(())
}

/// Location id in RGB (little-endian), alpha 255 on land, transparent water.
pub fn id_texture(built: &BuiltMap) -> RgbaImage {
    let g = &built.grid;
    RgbaImage::from_fn(g.width as u32, g.height as u32, |x, y| {
        let l = built.labels[y as usize * g.width + x as usize];
        if l == WATER {
            Rgba([0, 0, 0, 0])
        } else {
            let [r, gg, b, _] = l.to_le_bytes();
            Rgba([r, gg, b, 255])
        }
    })
}

fn color(seed: u32) -> [u8; 3] {
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    let [a, b, c, _] = h.to_le_bytes();
    // Muted, readable colours.
    [90 + a % 140, 90 + b % 140, 90 + c % 140]
}

/// Debug view: one colour per province, location borders thin and dark,
/// province borders darker, country borders black.
pub fn preview(built: &BuiltMap) -> RgbImage {
    let g = &built.grid;
    let map = &built.map;
    let at = |x: i64, y: i64| -> u32 {
        if x < 0 || y < 0 || x >= g.width as i64 || y >= g.height as i64 {
            WATER
        } else {
            built.labels[y as usize * g.width + x as usize]
        }
    };
    RgbImage::from_fn(g.width as u32, g.height as u32, |x, y| {
        let l = at(x as i64, y as i64);
        if l == WATER {
            return Rgb([28, 42, 64]);
        }
        let loc = &map.locations[l as usize];
        let mut c = color(loc.province);
        let mut factor = 1.0f32;
        for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
            let o = at(x as i64 + dx, y as i64 + dy);
            if o == WATER || o == l {
                continue;
            }
            let other = &map.locations[o as usize];
            factor = factor.min(if other.geo_country != loc.geo_country {
                0.0
            } else if other.province != loc.province {
                0.35
            } else {
                0.7
            });
        }
        for v in &mut c {
            *v = (*v as f32 * factor) as u8;
        }
        Rgb(c)
    })
}
