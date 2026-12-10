//! Reference line shapes and the cubic records OpenDRIVE attaches to them.

/// Shape of one `planView/geometry` element.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Shape {
    Line,
    Arc { curvature: f64 },
    Spiral { start: f64, end: f64 },
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Geometry {
    pub s: f64,
    pub x: f64,
    pub y: f64,
    pub heading: f64,
    pub length: f64,
    pub shape: Shape,
}

/// The reference line at one `s`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ReferencePoint {
    pub x: f64,
    pub y: f64,
    pub heading: f64,
    pub curvature: f64,
}

/// Largest heading change one geometry element may accumulate, in radians. It
/// bounds the work needed to integrate a spiral from untrusted input.
pub(crate) const MAX_TURN: f64 = 1000.0;

/// Heading change covered by one quadrature interval of a spiral.
const STEP_TURN: f64 = 0.25;

/// Five-point Gauss-Legendre rule on `[-1, 1]`: `(node, weight)`.
const GAUSS: [(f64, f64); 5] = [
    (-0.906_179_845_938_664, 0.236_926_885_056_189_08),
    (-0.538_469_310_105_683_1, 0.478_628_670_499_366_47),
    (0.0, 0.568_888_888_888_888_9),
    (0.538_469_310_105_683_1, 0.478_628_670_499_366_47),
    (0.906_179_845_938_664, 0.236_926_885_056_189_08),
];

impl Geometry {
    /// Largest absolute curvature along the whole element.
    pub fn max_curvature(&self) -> f64 {
        match self.shape {
            Shape::Line => 0.0,
            Shape::Arc { curvature } => curvature.abs(),
            Shape::Spiral { start, end } => start.abs().max(end.abs()),
        }
    }

    /// Evaluates `ds` metres from the start of the element.
    pub fn at(&self, ds: f64) -> ReferencePoint {
        match self.shape {
            Shape::Line => self.circular(ds, 0.0),
            Shape::Arc { curvature } => self.circular(ds, curvature),
            Shape::Spiral { start, end } => self.spiral(ds, start, (end - start) / self.length),
        }
    }

    /// Line and arc in closed form, through the chord so that a tiny curvature
    /// does not cancel.
    fn circular(&self, ds: f64, curvature: f64) -> ReferencePoint {
        let half_turn = 0.5 * curvature * ds;
        let chord = if half_turn == 0.0 {
            ds
        } else {
            ds * half_turn.sin() / half_turn
        };
        let direction = self.heading + half_turn;
        ReferencePoint {
            x: self.x + chord * direction.cos(),
            y: self.y + chord * direction.sin(),
            heading: self.heading + curvature * ds,
            curvature,
        }
    }

    /// Clothoid: curvature varies linearly, so the position is a Fresnel integral.
    /// Composite Gauss-Legendre over intervals turning at most [`STEP_TURN`] keeps
    /// the quadrature error at rounding level.
    fn spiral(&self, ds: f64, start: f64, rate: f64) -> ReferencePoint {
        let heading = |u: f64| self.heading + u * (start + 0.5 * rate * u);
        let curvature = start + rate * ds;
        let turn = start.abs().max(curvature.abs()) * ds.abs();
        let intervals = (turn / STEP_TURN).ceil().clamp(1.0, MAX_TURN / STEP_TURN) as u32;
        let half = 0.5 * ds / f64::from(intervals);
        let (mut x, mut y) = (self.x, self.y);
        for i in 0..intervals {
            let middle = half * f64::from(2 * i + 1);
            for (node, weight) in GAUSS {
                let (sin, cos) = heading(middle + half * node).sin_cos();
                x += half * weight * cos;
                y += half * weight * sin;
            }
        }
        ReferencePoint {
            x,
            y,
            heading: heading(ds),
            curvature,
        }
    }
}

/// `a + b ds + c ds^2 + d ds^3`, valid from `s` until the next record.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cubic {
    pub s: f64,
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
}

/// Index of the record in force at `s` among records ordered by their start.
/// With `from_below`, a record starting exactly at `s` is not yet in force: this
/// is how the end of a lane section is evaluated.
pub(crate) fn active<T>(
    records: &[T],
    start: impl Fn(&T) -> f64,
    s: f64,
    from_below: bool,
) -> Option<&T> {
    let count = records.partition_point(|r| start(r) < s || (!from_below && start(r) == s));
    count.checked_sub(1).map(|index| &records[index])
}

/// The records, ordered by their start, that start inside `(from, to)`. Found
/// by bisection: looking through all of them for every lane section of a road
/// would cost the product of both counts.
pub(crate) fn within<T>(records: &[T], start: impl Fn(&T) -> f64, from: f64, to: f64) -> &[T] {
    let first = records.partition_point(|r| start(r) <= from);
    let end = records.partition_point(|r| start(r) < to);
    &records[first..end.max(first)]
}

/// Value and derivative at `s`; zero before the first record.
pub(crate) fn evaluate(records: &[Cubic], s: f64, from_below: bool) -> (f64, f64) {
    active(records, |r| r.s, s, from_below).map_or((0.0, 0.0), |r| {
        let ds = s - r.s;
        (
            r.a + ds * (r.b + ds * (r.c + ds * r.d)),
            r.b + ds * (2.0 * r.c + ds * 3.0 * r.d),
        )
    })
}
