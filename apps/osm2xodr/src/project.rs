//! Local tangent plane: metres east (+X) and north (+Y) of an origin, Z up.
//!
//! The scales are the WGS84 radii of curvature at the origin, so the plane is
//! the first-order approximation of the ellipsoid there. Within 1 km of the
//! origin the position differs from a true geodesic projection by well under
//! 0.1 m; the importer refuses nothing for being farther, but accuracy degrades.

const A: f64 = 6_378_137.0;
const E2: f64 = 0.006_694_379_990_14;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    lat0: f64,
    lon0: f64,
    metres_per_degree_lat: f64,
    metres_per_degree_lon: f64,
}

impl Projection {
    /// `lat0`, `lon0` in degrees.
    pub fn new(lat0: f64, lon0: f64) -> Self {
        let s = lat0.to_radians().sin();
        let w = 1.0 - E2 * s * s;
        let meridional = A * (1.0 - E2) / (w * w.sqrt());
        let prime_vertical = A / w.sqrt();
        Self {
            lat0,
            lon0,
            metres_per_degree_lat: meridional.to_radians(),
            metres_per_degree_lon: (prime_vertical * lat0.to_radians().cos()).to_radians(),
        }
    }

    pub fn origin(&self) -> (f64, f64) {
        (self.lat0, self.lon0)
    }

    /// `(x east, y north)` in metres.
    pub fn forward(&self, lat: f64, lon: f64) -> (f64, f64) {
        (
            (lon - self.lon0) * self.metres_per_degree_lon,
            (lat - self.lat0) * self.metres_per_degree_lat,
        )
    }

    /// `(lat, lon)` in degrees.
    pub fn inverse(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.lat0 + y / self.metres_per_degree_lat,
            self.lon0 + x / self.metres_per_degree_lon,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Projection;

    #[test]
    fn the_origin_maps_to_zero_and_the_round_trip_is_exact() {
        let p = Projection::new(41.3917, 2.1650);
        assert_eq!(p.forward(41.3917, 2.1650), (0.0, 0.0));
        for (lat, lon) in [(41.3865, 2.158), (41.3955, 2.177), (41.3917, 2.1650)] {
            let (x, y) = p.forward(lat, lon);
            let (la, lo) = p.inverse(x, y);
            assert!((la - lat).abs() < 1e-12 && (lo - lon).abs() < 1e-12);
        }
    }

    /// Axes: east is +X, north is +Y (right-handed with Z up); scales match the
    /// known length of a degree at Barcelona's latitude.
    #[test]
    fn axes_and_scales() {
        let p = Projection::new(41.39, 2.17);
        let (x, y) = p.forward(41.39, 2.18);
        assert!(x > 0.0 && y == 0.0);
        // 0.01 degree of longitude at 41.39 N is about 835.6 m.
        assert!((x - 835.6).abs() < 1.0, "{x}");
        let (x, y) = p.forward(41.40, 2.17);
        assert!(y > 0.0 && x == 0.0);
        // 0.01 degree of latitude is about 1 110.6 m.
        assert!((y - 1110.6).abs() < 1.0, "{y}");
    }

    #[test]
    fn within_a_kilometre_it_agrees_with_haversine() {
        let p = Projection::new(41.3917, 2.1650);
        let (lat, lon) = (41.3957_f64, 2.1750_f64);
        let (x, y) = p.forward(lat, lon);
        let (la0, la1) = (41.3917_f64.to_radians(), lat.to_radians());
        let (dla, dlo) = ((lat - 41.3917).to_radians(), (lon - 2.1650).to_radians());
        let a = (dla / 2.0).sin().powi(2) + la0.cos() * la1.cos() * (dlo / 2.0).sin().powi(2);
        let haversine = 2.0 * 6_371_008.8 * a.sqrt().asin();
        // Haversine assumes a sphere: allow its own 0.3 % error.
        assert!(
            (x.hypot(y) - haversine).abs() < 0.003 * haversine,
            "{} {haversine}",
            x.hypot(y)
        );
    }
}
