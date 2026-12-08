//! The one conversion between the simulation frame and Godot's.

/// Converts a vector from the simulation frame (right-handed, Z up) to Godot's
/// (right-handed, Y up).
///
/// It is a -90 degree rotation about X, so it keeps handedness and also converts
/// body-frame offsets and the vector part of a quaternion.
pub fn sim_to_godot(v: [f64; 3]) -> [f64; 3] {
    let [x, y, z] = v;
    [x, z, -y]
}

#[cfg(test)]
mod tests {
    use super::sim_to_godot;

    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    #[test]
    fn up_stays_up_forward_stays_on_x_and_left_becomes_minus_z() {
        assert_eq!(sim_to_godot([0.0, 0.0, 1.0]), [0.0, 1.0, 0.0]);
        assert_eq!(sim_to_godot([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(sim_to_godot([0.0, 1.0, 0.0]), [0.0, 0.0, -1.0]);
        assert_eq!(sim_to_godot([2.0, 3.0, 5.0]), [2.0, 5.0, -3.0]);
    }

    #[test]
    fn handedness_is_preserved() {
        let (a, b) = ([1.0, 2.0, 3.0], [-4.0, 5.0, 0.5]);
        assert_eq!(
            sim_to_godot(cross(a, b)),
            cross(sim_to_godot(a), sim_to_godot(b))
        );
    }
}
