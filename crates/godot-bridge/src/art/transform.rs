//! Where a placed mesh stands, in Godot's frame.
//!
//! A placement maps a mesh point `p` (project frame) to
//! `position + R(rotation) * (scale * p)`. The mesh vertices are converted to
//! Godot's frame once (`blob::to_godot`, the rotation `C` of `frame.rs`), so
//! the instance matrix must be `C * T * C^-1`: the position and the
//! quaternion's vector part are converted like any vector, and the scale
//! factors of Y and Z swap places. A negative determinant (an odd number of
//! negative scale components) is a mirror.

/// Whether the instance mirrors: the product of the scale components is negative.
pub fn is_mirrored(scale: [f64; 3]) -> bool {
    scale[0] * scale[1] * scale[2] < 0.0
}

/// The 12 floats of a `MultiMesh` 3D transform, row by row (basis row, then
/// the origin component): `[xx xy xz ox  yx yy yz oy  zx zy zz oz]`.
pub fn godot_matrix(position: [f64; 3], rotation: [f64; 4], scale: [f64; 3]) -> [f32; 12] {
    let [qx, qy, qz, qw] = rotation;
    // The quaternion of the same rotation in Godot's frame.
    let (x, y, z, w) = (qx, qz, -qy, qw);
    let n = (x * x + y * y + z * z + w * w).sqrt();
    let (x, y, z, w) = if n > 0.0 {
        (x / n, y / n, z / n, w / n)
    } else {
        (0.0, 0.0, 0.0, 1.0)
    };
    let r = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    // Scale on the columns, in Godot's axes: (sx, sz, sy).
    let s = [scale[0], scale[2], scale[1]];
    let o = [position[0], position[2], -position[1]];
    let mut out = [0.0f32; 12];
    for row in 0..3 {
        for col in 0..3 {
            out[row * 4 + col] = (r[row][col] * s[col]) as f32;
        }
        out[row * 4 + 3] = o[row] as f32;
    }
    out
}

/// Applies a [`godot_matrix`] to a point in Godot's frame.
pub fn apply(matrix: &[f32; 12], p: [f32; 3]) -> [f32; 3] {
    let row = |r: usize| {
        matrix[r * 4] * p[0]
            + matrix[r * 4 + 1] * p[1]
            + matrix[r * 4 + 2] * p[2]
            + matrix[r * 4 + 3]
    };
    [row(0), row(1), row(2)]
}
