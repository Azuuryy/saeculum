//! Pure client logic: what the map shows and what the inspector reports.
//!
//! Nothing here touches Bevy, so it can be unit-tested without a window or a GPU.
//! The client only reads the simulation: it builds colours and inspection data
//! from a `World` and never changes it.

use sim_core::economy::TAX_PER_POP;
use sim_core::{CountryId, LocId, N_POP_TYPES, PopType, World};
use sim_data::map::MapFile;

/// Colour lookup table row for one location: RGBA8, straight alpha.
pub type LutEntry = [u8; 4];

/// What the map shader colours by.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum MapMode {
    #[default]
    Owner,
    Development,
}

impl MapMode {
    pub const ALL: [MapMode; 2] = [MapMode::Owner, MapMode::Development];

    pub fn label(self) -> &'static str {
        match self {
            MapMode::Owner => "Owner",
            MapMode::Development => "Development",
        }
    }
}

/// Game days per real second, one entry per speed button. Index 0 is paused.
pub const SPEED_DAYS_PER_SECOND: [f64; 5] = [0.0, 1.0, 4.0, 16.0, 64.0];

/// Upper bound on days simulated in one rendered frame, so a long frame cannot
/// freeze the window while the simulation catches up.
pub const MAX_DAYS_PER_FRAME: u32 = 400;

/// Colour of locations with no owner.
pub const UNOWNED_COLOR: LutEntry = [58, 60, 66, 255];

/// Days the sim should advance this frame, given the speed index and the real
/// time elapsed. Returns the whole days to run and the leftover fraction to
/// carry into the next frame. Pure, so the pacing is testable.
pub fn days_to_advance(speed_index: usize, dt_secs: f64, carry: f64) -> (u32, f64) {
    let rate = SPEED_DAYS_PER_SECOND
        .get(speed_index)
        .copied()
        .unwrap_or(0.0);
    if rate <= 0.0 {
        return (0, 0.0);
    }
    let total = carry + rate * dt_secs.max(0.0);
    let whole = total.floor();
    let days = (whole as u32).min(MAX_DAYS_PER_FRAME);
    let carry = if days == MAX_DAYS_PER_FRAME {
        // Dropping the backlog is deliberate: the game slows down instead of freezing.
        0.0
    } else {
        total - whole
    };
    (days, carry)
}

/// Deterministic colour for a country. Same id, same colour, on every run.
pub fn country_color(country: CountryId) -> LutEntry {
    // SplitMix-style integer hash, then spread over the hue wheel.
    let mut x = u64::from(country.0).wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    let hue = (x % 360) as f32;
    let sat = 0.55 + ((x >> 16) % 30) as f32 / 100.0;
    let val = 0.75 + ((x >> 24) % 20) as f32 / 100.0;
    let [r, g, b] = hsv_to_rgb(hue, sat, val);
    [r, g, b, 255]
}

/// Colour ramp for development: dark blue, then teal, then pale yellow.
pub fn development_color(dev: f32, max_dev: f32) -> LutEntry {
    let t = if max_dev > 0.0 {
        (dev / max_dev).clamp(0.0, 1.0)
    } else {
        0.0
    };
    const STOPS: [[f32; 3]; 3] = [
        [22.0, 32.0, 84.0],
        [38.0, 150.0, 140.0],
        [250.0, 232.0, 128.0],
    ];
    let scaled = t * (STOPS.len() - 1) as f32;
    let i = (scaled.floor() as usize).min(STOPS.len() - 2);
    let f = scaled - i as f32;
    let mix = |a: f32, b: f32| (a + (b - a) * f).round() as u8;
    let [a, b] = [STOPS[i], STOPS[i + 1]];
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]), 255]
}

/// Fills `out` with one colour per location, indexed by `LocId`.
///
/// This walks every location, so callers rebuild it only when the mode changes
/// or when the data it reads changes. It is never called per frame.
pub fn build_lut(world: &World, mode: MapMode, out: &mut Vec<LutEntry>) {
    out.clear();
    out.reserve(world.len());
    match mode {
        MapMode::Owner => {
            for i in 0..world.len() {
                let entry = match world.owner(LocId::from_index(i)) {
                    Some(c) => country_color(c),
                    None => UNOWNED_COLOR,
                };
                out.push(entry);
            }
        }
        MapMode::Development => {
            let max_dev = (0..world.len())
                .map(|i| world.development(LocId::from_index(i)))
                .fold(0.0f32, f32::max);
            for i in 0..world.len() {
                out.push(development_color(
                    world.development(LocId::from_index(i)),
                    max_dev,
                ));
            }
        }
    }
}

/// Location id packed into RGB, as written by `map-builder`.
pub fn decode_id(r: u8, g: u8, b: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

/// CPU copy of the location-ID texture, used for picking under the cursor.
#[derive(Clone, Debug)]
pub struct IdMap {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8, row 0 at the top.
    pub rgba: Vec<u8>,
}

impl IdMap {
    /// The location under texel `(x, y)`, or `None` for water, off-map or bad ids.
    pub fn location_at(&self, x: i32, y: i32, n_locations: usize) -> Option<LocId> {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let px = self.rgba.get(i..i + 4)?;
        if px[3] == 0 {
            return None;
        }
        let id = decode_id(px[0], px[1], px[2]) as usize;
        (id < n_locations).then(|| LocId::from_index(id))
    }

    /// Checks that every land texel names a real location. Returns the first problem.
    pub fn validate(&self, n_locations: usize) -> Result<(), String> {
        let expected = self.width as usize * self.height as usize * 4;
        if self.rgba.len() != expected {
            return Err(format!(
                "location texture has {} bytes, expected {expected}",
                self.rgba.len()
            ));
        }
        for (i, px) in self.rgba.chunks_exact(4).enumerate() {
            if px[3] == 0 {
                continue;
            }
            let id = decode_id(px[0], px[1], px[2]) as usize;
            if id >= n_locations {
                let (x, y) = (i % self.width as usize, i / self.width as usize);
                return Err(format!(
                    "texel ({x}, {y}) names location {id}, but the map has {n_locations}"
                ));
            }
        }
        Ok(())
    }
}

/// Everything the inspector panel shows about one location.
#[derive(Clone, Debug, PartialEq)]
pub struct LocationInfo {
    pub id: LocId,
    pub name: Option<String>,
    pub province: u32,
    pub area_km2: f32,
    pub owner: Option<String>,
    pub development: f32,
    pub pops: [f32; N_POP_TYPES],
    /// Weekly tax before the owner's modifier, per pop type.
    pub tax_before_modifier: [f32; N_POP_TYPES],
    pub tax_multiplier: f32,
    /// Weekly income, as the sim computed it at the last weekly tick.
    pub income: f32,
    pub owner_treasury: Option<f64>,
}

/// Reads the inspection data for one location. Returns `None` for an unknown id.
pub fn inspect(map: &MapFile, world: &World, loc: LocId) -> Option<LocationInfo> {
    let def = map.locations.get(loc.index())?;
    let owner = world.owner(loc);
    let pops_slice = world.pops(loc);
    let mut pops = [0.0; N_POP_TYPES];
    let mut tax_before_modifier = [0.0; N_POP_TYPES];
    for t in PopType::ALL {
        let i = t.index();
        pops[i] = pops_slice[i];
        tax_before_modifier[i] = pops_slice[i] * TAX_PER_POP[i];
    }
    Some(LocationInfo {
        id: loc,
        name: def.name.clone(),
        province: def.province,
        area_km2: def.area_km2,
        owner: owner.and_then(|c| map.geo_countries.get(c.index()).map(|g| g.name.clone())),
        development: world.development(loc),
        pops,
        tax_before_modifier,
        tax_multiplier: world.tax_multiplier(loc),
        income: world.income(loc),
        owner_treasury: owner.map(|c| world.treasury(c)),
    })
}

/// Hue, saturation and value (all 0..1, hue in degrees) to 8-bit RGB.
fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let c = v * s;
    let hp = (h % 360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to_u8 = |value: f32| ((value + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [to_u8(r), to_u8(g), to_u8(b)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_zero_is_paused() {
        assert_eq!(days_to_advance(0, 10.0, 0.0), (0, 0.0));
    }

    #[test]
    fn carry_accumulates_fractions() {
        // 4 days per second, 0.1 s frames: 0.4 days per frame.
        let mut carry = 0.0;
        let mut total = 0;
        for _ in 0..10 {
            let (days, next) = days_to_advance(2, 0.1, carry);
            total += days;
            carry = next;
        }
        assert_eq!(total, 4);
    }

    #[test]
    fn backlog_is_capped_per_frame() {
        let (days, carry) = days_to_advance(4, 1_000.0, 0.0);
        assert_eq!(days, MAX_DAYS_PER_FRAME);
        assert_eq!(carry, 0.0);
    }

    #[test]
    fn country_colour_is_stable_and_opaque() {
        let a = country_color(CountryId(7));
        assert_eq!(a, country_color(CountryId(7)));
        assert_eq!(a[3], 255);
        assert_ne!(country_color(CountryId(7)), country_color(CountryId(8)));
    }

    #[test]
    fn development_ramp_hits_its_ends() {
        assert_eq!(development_color(0.0, 10.0), [22, 32, 84, 255]);
        assert_eq!(development_color(10.0, 10.0), [250, 232, 128, 255]);
        // Zero max must not divide by zero.
        assert_eq!(development_color(3.0, 0.0), [22, 32, 84, 255]);
    }

    #[test]
    fn id_round_trips_through_rgb() {
        for id in [0u32, 1, 255, 256, 1_485, 30_000, 0xFF_FFFF] {
            let r = (id & 0xFF) as u8;
            let g = ((id >> 8) & 0xFF) as u8;
            let b = ((id >> 16) & 0xFF) as u8;
            assert_eq!(decode_id(r, g, b), id);
        }
    }

    #[test]
    fn picking_skips_water_and_out_of_range() {
        // 2x1 map: land id 1, then water.
        let map = IdMap {
            width: 2,
            height: 1,
            rgba: vec![1, 0, 0, 255, 0, 0, 0, 0],
        };
        assert_eq!(map.location_at(0, 0, 5), Some(LocId(1)));
        assert_eq!(map.location_at(1, 0, 5), None);
        assert_eq!(map.location_at(-1, 0, 5), None);
        assert_eq!(map.location_at(0, 0, 1), None);
    }

    #[test]
    fn validate_reports_unknown_ids() {
        let map = IdMap {
            width: 1,
            height: 1,
            rgba: vec![9, 0, 0, 255],
        };
        assert!(map.validate(5).is_err());
        assert!(map.validate(10).is_ok());
    }
}
