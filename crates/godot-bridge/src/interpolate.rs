//! Visual interpolation between two authoritative snapshots. It only reads them.

use sim_api::{EntitySnapshot, Orientation};

/// Where to draw an actor, still in the simulation frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisualPose {
    pub position: [f64; 3],
    pub orientation: Orientation,
}

/// The pose a fraction `alpha` of the way from `previous` to `current`.
pub fn blend(previous: &EntitySnapshot, current: &EntitySnapshot, alpha: f64) -> VisualPose {
    let mix = |a: f64, b: f64| a + (b - a) * alpha;
    let (a, b) = (previous.pose, current.pose);
    VisualPose {
        position: [mix(a.x, b.x), mix(a.y, b.y), mix(a.z, b.z)],
        orientation: nlerp(previous.orientation, current.orientation, alpha),
    }
}

/// Normalized linear interpolation along the shorter arc. Between two ticks the
/// rotation is small, where it is indistinguishable from a spherical one.
fn nlerp(a: Orientation, b: Orientation, alpha: f64) -> Orientation {
    let dot = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    let mix = |a: f64, b: f64| a + (sign * b - a) * alpha;
    let [x, y, z, w] = [mix(a.x, b.x), mix(a.y, b.y), mix(a.z, b.z), mix(a.w, b.w)];
    let norm = (x * x + y * y + z * z + w * w).sqrt();
    Orientation {
        x: x / norm,
        y: y / norm,
        z: z / norm,
        w: w / norm,
    }
}

#[cfg(test)]
mod tests {
    use sim_api::{Control, EntityId, Pose, Velocity};

    use super::*;

    fn actor(x: f64, orientation: Orientation) -> EntitySnapshot {
        EntitySnapshot {
            id: EntityId(1),
            pose: Pose {
                x,
                y: -x,
                z: 1.0,
                yaw: orientation.yaw(),
            },
            orientation,
            velocity: Velocity::default(),
            control: Control::default(),
        }
    }

    #[test]
    fn positions_and_headings_are_blended() {
        let (a, b) = (
            actor(0.0, Orientation::from_yaw(0.0)),
            actor(4.0, Orientation::from_yaw(1.0)),
        );
        let half = blend(&a, &b, 0.5);
        assert_eq!(half.position, [2.0, -2.0, 1.0]);
        assert!((half.orientation.yaw() - 0.5).abs() < 1e-12, "{half:?}");
        assert_eq!(blend(&a, &b, 0.0).position, [0.0, 0.0, 1.0]);
        assert_eq!(blend(&a, &b, 1.0).position, [4.0, -4.0, 1.0]);
    }

    #[test]
    fn rotation_takes_the_short_way_between_opposite_signed_quaternions() {
        let start = Orientation::from_yaw(0.2);
        let q = Orientation::from_yaw(0.4);
        let negated = Orientation {
            x: -q.x,
            y: -q.y,
            z: -q.z,
            w: -q.w,
        };
        let half = blend(&actor(0.0, start), &actor(0.0, negated), 0.5);
        assert!((half.orientation.yaw() - 0.3).abs() < 1e-12, "{half:?}");
    }
}
