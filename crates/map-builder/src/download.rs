//! Fetching and caching source files.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Natural Earth GeoJSON, pinned to a release.
const NATURAL_EARTH: &str =
    "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/v5.1.2/geojson";

pub const COUNTRIES: &str = "ne_10m_admin_0_countries.geojson";
pub const LAKES: &str = "ne_10m_lakes.geojson";
pub const PLACES: &str = "ne_10m_populated_places_simple.geojson";

/// Returns the cached path of a Natural Earth file, downloading it first if
/// needed (unless `offline`).
pub fn natural_earth(cache: &Path, file: &str, offline: bool) -> Result<PathBuf> {
    let path = cache.join(file);
    if path.exists() {
        return Ok(path);
    }
    anyhow::ensure!(
        !offline,
        "{} is missing and --offline is set",
        path.display()
    );
    fs::create_dir_all(cache)?;
    let url = format!("{NATURAL_EARTH}/{file}");
    eprintln!("downloading {url}");
    let mut body = Vec::new();
    ureq::get(&url)
        .call()
        .with_context(|| format!("downloading {url}"))?
        .into_body()
        .into_reader()
        .read_to_end(&mut body)?;
    let tmp = path.with_extension("part");
    fs::write(&tmp, &body)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}
