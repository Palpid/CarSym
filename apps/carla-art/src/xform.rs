//! Affine transforms in the editor's frame and their conversion to the project
//! frame (see `docs/ART_PACKAGE.md`, "Placements").
//!
//! The editor uses centimetres, Z up, a **left-handed** frame and *row
//! vectors*: a point `p` is moved by `p * m + t`, a rotation is given as a
//! `FRotator` (pitch about Y, yaw about Z, roll about X, in degrees), and the
//! transform of a component is `Scale`, then `Rotation`, then `Translation`,
//! composed child first: `world = relative * parent`. The project frame is
//! metres, Z up, right-handed, reached with the same Y negation as the mesh
//! blobs: `(x, y, z) -> (x / 100, -y / 100, z / 100)`. A transform is converted
//! by conjugating it with that mirror, which keeps its meaning for the vertices
//! of a mesh that was converted the same way.

/// A 3-vector.
pub type V3 = [f64; 3];

/// An affine transform with row-vector convention: `p' = p * m + t`. The rows of
/// `m` are the images of the three axes (scaled), as in the editor's matrices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xf {
    pub m: [V3; 3],
    pub t: V3,
}

/// A transform in the project frame: `p' = R * (scale * p) + position`, with the
/// rotation as a unit quaternion `[x, y, z, w]`. A negative scale component is
/// a mirror.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projected {
    /// Metres.
    pub position: V3,
    pub rotation: [f64; 4],
    pub scale: V3,
    /// Largest absolute dot product between two axes of the matrix after
    /// normalising them: zero for a rotation with scale, above zero when the
    /// matrix shears (a non-uniform scale under a rotation).
    pub shear: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum XfError {
    #[error("a number of the transform is not finite")]
    NotFinite,
    #[error("an axis of the transform has no length")]
    Degenerate,
    #[error("the last column of an instance matrix is not (0, 0, 0, 1)")]
    NotAffine,
}

impl Xf {
    pub const IDENTITY: Xf = Xf {
        m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        t: [0.0; 3],
    };

    /// `location` in centimetres, `rotation` as pitch, yaw, roll in degrees, and
    /// the per-axis `scale`, as a component stores them.
    pub fn from_trs(location: V3, rotation: V3, scale: V3) -> Xf {
        let [pitch, yaw, roll] = rotation.map(f64::to_radians);
        let (sp, cp) = pitch.sin_cos();
        let (sy, cy) = yaw.sin_cos();
        let (sr, cr) = roll.sin_cos();
        let r = [
            [cp * cy, cp * sy, sp],
            [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp],
            [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp],
        ];
        let mut m = r;
        for (row, factor) in m.iter_mut().zip(scale) {
            for value in row.iter_mut() {
                *value *= factor;
            }
        }
        Xf { m, t: location }
    }

    /// An editor matrix of 16 floats in row-major order (`FMatrix`): three axis
    /// rows with a zero last column and a translation row ending in 1.
    pub fn from_matrix(rows: &[f32; 16]) -> Result<Xf, XfError> {
        let v: Vec<f64> = rows.iter().map(|&f| f64::from(f)).collect();
        if v.iter().any(|f| !f.is_finite()) {
            return Err(XfError::NotFinite);
        }
        let affine = v[3] == 0.0 && v[7] == 0.0 && v[11] == 0.0 && (v[15] - 1.0).abs() < 1e-4;
        if !affine {
            return Err(XfError::NotAffine);
        }
        Ok(Xf {
            m: [[v[0], v[1], v[2]], [v[4], v[5], v[6]], [v[8], v[9], v[10]]],
            t: [v[12], v[13], v[14]],
        })
    }

    /// The transform that applies `self` first and then `parent`
    /// (`self.then(parent)` is the editor's `self * parent`).
    pub fn then(&self, parent: &Xf) -> Xf {
        let mut m = [[0.0; 3]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                *value = (0..3).map(|k| self.m[i][k] * parent.m[k][j]).sum();
            }
        }
        Xf {
            m,
            t: parent.apply_point(self.t),
        }
    }

    /// `p * m + t`.
    pub fn apply_point(&self, p: V3) -> V3 {
        let mut out = self.t;
        for (j, value) in out.iter_mut().enumerate() {
            *value += (0..3).map(|k| p[k] * self.m[k][j]).sum::<f64>();
        }
        out
    }

    fn determinant(&self) -> f64 {
        let m = &self.m;
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }

    /// Converts to the project frame: centimetres to metres, and the Y mirror.
    pub fn project(&self) -> Result<Projected, XfError> {
        let numbers = self.m.iter().flatten().chain(self.t.iter());
        if numbers.clone().any(|f| !f.is_finite()) {
            return Err(XfError::NotFinite);
        }
        const MIRROR: [f64; 3] = [1.0, -1.0, 1.0];
        let mut m = self.m;
        for (i, row) in m.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                *value *= MIRROR[i] * MIRROR[j];
            }
        }
        let position = [self.t[0] / 100.0, -self.t[1] / 100.0, self.t[2] / 100.0];
        let mut scale = [0.0; 3];
        for (s, row) in scale.iter_mut().zip(&m) {
            *s = (row[0] * row[0] + row[1] * row[1] + row[2] * row[2]).sqrt();
            if *s < 1e-9 {
                return Err(XfError::Degenerate);
            }
        }
        if self.determinant() < 0.0 {
            scale[0] = -scale[0];
        }
        // Column `c` of the rotation is axis row `c` divided by its scale.
        let mut axes = [[0.0; 3]; 3];
        for c in 0..3 {
            for r in 0..3 {
                axes[c][r] = m[c][r] / scale[c];
            }
        }
        let dot = |a: &V3, b: &V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let shear = dot(&axes[0], &axes[1])
            .abs()
            .max(dot(&axes[0], &axes[2]).abs())
            .max(dot(&axes[1], &axes[2]).abs());
        // R[r][c] = axes[c][r].
        let r = |row: usize, col: usize| axes[col][row];
        let trace = r(0, 0) + r(1, 1) + r(2, 2);
        let q = if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            [
                (r(2, 1) - r(1, 2)) / s,
                (r(0, 2) - r(2, 0)) / s,
                (r(1, 0) - r(0, 1)) / s,
                0.25 * s,
            ]
        } else if r(0, 0) > r(1, 1) && r(0, 0) > r(2, 2) {
            let s = (1.0 + r(0, 0) - r(1, 1) - r(2, 2)).sqrt() * 2.0;
            [
                0.25 * s,
                (r(0, 1) + r(1, 0)) / s,
                (r(0, 2) + r(2, 0)) / s,
                (r(2, 1) - r(1, 2)) / s,
            ]
        } else if r(1, 1) > r(2, 2) {
            let s = (1.0 + r(1, 1) - r(0, 0) - r(2, 2)).sqrt() * 2.0;
            [
                (r(0, 1) + r(1, 0)) / s,
                0.25 * s,
                (r(1, 2) + r(2, 1)) / s,
                (r(0, 2) - r(2, 0)) / s,
            ]
        } else {
            let s = (1.0 + r(2, 2) - r(0, 0) - r(1, 1)).sqrt() * 2.0;
            [
                (r(0, 2) + r(2, 0)) / s,
                (r(1, 2) + r(2, 1)) / s,
                0.25 * s,
                (r(1, 0) - r(0, 1)) / s,
            ]
        };
        let length = q.iter().map(|v| v * v).sum::<f64>().sqrt();
        let mut rotation = q.map(|v| v / length);
        // One canonical sign, so equal rotations give equal bytes.
        if rotation[3] < 0.0 || (rotation[3] == 0.0 && rotation[0] < 0.0) {
            rotation = rotation.map(|v| -v);
        }
        Ok(Projected {
            position,
            rotation,
            scale,
            shear,
        })
    }
}

impl Projected {
    /// Applies the transform to a point of a project-frame mesh:
    /// `R * (scale * p) + position`.
    pub fn apply(&self, p: V3) -> V3 {
        let [x, y, z, w] = self.rotation;
        let v = [
            p[0] * self.scale[0],
            p[1] * self.scale[1],
            p[2] * self.scale[2],
        ];
        // v' = v + 2w (q x v) + 2 q x (q x v)
        let cross = |a: V3, b: V3| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let u = [x, y, z];
        let c1 = cross(u, v);
        let c2 = cross(u, c1);
        [
            v[0] + 2.0 * (w * c1[0] + c2[0]) + self.position[0],
            v[1] + 2.0 * (w * c1[1] + c2[1]) + self.position[1],
            v[2] + 2.0 * (w * c1[2] + c2[2]) + self.position[2],
        ]
    }
}
