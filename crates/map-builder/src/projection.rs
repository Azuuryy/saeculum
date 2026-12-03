//! Spherical Lambert azimuthal equal-area projection. Equal area keeps
//! location sizes comparable from Iberia to Scandinavia.

/// Mean Earth radius in km.
pub const EARTH_RADIUS_KM: f64 = 6371.0088;

#[derive(Copy, Clone, Debug)]
pub struct Laea {
    lon0: f64,
    sin0: f64,
    cos0: f64,
    r: f64,
}

impl Laea {
    /// Projection centred on `(lon0, lat0)` in degrees.
    pub fn new(lon0: f64, lat0: f64) -> Self {
        let lat0 = lat0.to_radians();
        Self {
            lon0: lon0.to_radians(),
            sin0: lat0.sin(),
            cos0: lat0.cos(),
            r: EARTH_RADIUS_KM,
        }
    }

    /// Degrees to projected km, `y` pointing north.
    pub fn forward(&self, lon: f64, lat: f64) -> (f64, f64) {
        let (lam, phi) = (lon.to_radians() - self.lon0, lat.to_radians());
        let (sp, cp) = phi.sin_cos();
        let cl = lam.cos();
        let denom = 1.0 + self.sin0 * sp + self.cos0 * cp * cl;
        let k = (2.0 / denom.max(1e-12)).sqrt();
        (
            self.r * k * cp * lam.sin(),
            self.r * k * (self.cos0 * sp - self.sin0 * cp * cl),
        )
    }

    /// Projected km back to degrees.
    pub fn inverse(&self, x: f64, y: f64) -> (f64, f64) {
        let rho = (x * x + y * y).sqrt();
        if rho < 1e-9 {
            return (self.lon0.to_degrees(), self.sin0.asin().to_degrees());
        }
        let c = 2.0 * (rho / (2.0 * self.r)).clamp(-1.0, 1.0).asin();
        let (sc, cc) = c.sin_cos();
        let phi = (cc * self.sin0 + y * sc * self.cos0 / rho)
            .clamp(-1.0, 1.0)
            .asin();
        let lam = self.lon0 + (x * sc).atan2(rho * self.cos0 * cc - y * self.sin0 * sc);
        (lam.to_degrees(), phi.to_degrees())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let p = Laea::new(15.0, 52.0);
        for (lon, lat) in [(-10.0, 35.0), (40.0, 70.0), (15.0, 52.0), (2.35, 48.85)] {
            let (x, y) = p.forward(lon, lat);
            let (lon2, lat2) = p.inverse(x, y);
            assert!((lon - lon2).abs() < 1e-9 && (lat - lat2).abs() < 1e-9);
        }
    }

    #[test]
    fn distances_are_plausible() {
        // Paris to Berlin is about 878 km on the sphere.
        let p = Laea::new(15.0, 52.0);
        let (x1, y1) = p.forward(2.3522, 48.8566);
        let (x2, y2) = p.forward(13.4050, 52.5200);
        let d = ((x1 - x2).powi(2) + (y1 - y2).powi(2)).sqrt();
        assert!((d - 878.0).abs() < 15.0, "{d}");
    }
}
