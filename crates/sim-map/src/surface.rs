//! Triangulates the road surface from the same records that place the lanes.
//!
//! A lane section becomes a strip: at a sequence of stations along `s`, one
//! vertex on every lane border, joined into two triangles per lane. Stations are
//! placed where any record changes and then bisected until every border stays
//! within [`TOLERANCE`] of the straight edge that replaces it.
//!
//! The surface is level across the road: superelevation and raised lanes
//! (`<height>` of sidewalks) are not applied, so kerbs are flush.

use sim_core::{MAX_COORDINATE, SurfaceKind, SurfaceMesh, SurfacePatch};

use crate::geometry::{Shape, active, evaluate, within};
use crate::parse::{ParsedMap, RoadData, Section};
use crate::{LaneGraph, MapError};

/// Largest distance between a lane border and the edge drawn for it, in metres.
const TOLERANCE: f64 = 0.008;
/// Longest and shortest step along `s`, in metres.
const MAX_STEP: f64 = 2.0;
const MIN_STEP: f64 = 0.05;
/// Records closer than this share a station.
const MIN_BREAK: f64 = 0.01;
/// Steepest road accepted, as rise over run: 45 degrees.
const MAX_GRADE: f64 = 1.0;
/// Largest jump in height between two elevation records, in metres.
const MAX_ELEVATION_STEP: f64 = 0.02;
/// Most vertices of one patch.
const MAX_PATCH_VERTICES: usize = 4_096;
/// Triangles smaller than this, seen from above, in m², are left out.
const MIN_AREA: f64 = 1.0e-6;
/// Points this close, in metres, are one vertex.
const SAME_POINT: f64 = 1.0e-6;
/// Largest spread of heights around a plane for which a junction is paved.
const JUNCTION_FLATNESS: f64 = 0.1;
/// How far under its lanes the paving of a junction lies, in metres.
const JUNCTION_DEPTH: f64 = 0.01;

/// Bounds on what generating the surface of an untrusted map may cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceLimits {
    pub max_triangles: usize,
    /// Border points evaluated, counting each quadrature step of a spiral.
    pub max_work: u64,
}

impl Default for SurfaceLimits {
    fn default() -> Self {
        Self {
            max_triangles: 1_000_000,
            max_work: 20_000_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoadSurface {
    pub mesh: SurfaceMesh,
    /// Junctions whose lanes are at too different heights to be paved.
    pub unfilled_junctions: Vec<String>,
}

impl LaneGraph {
    /// The surface of every lane of every road, with width, and the paving of
    /// the junctions. The same map always gives the same mesh.
    pub fn surface(&self, limits: SurfaceLimits) -> Result<RoadSurface, MapError> {
        build(self.parsed(), limits)
    }
}

/// The border points of one lane section at one `s`, from right to left.
struct Row {
    s: f64,
    points: Vec<[f64; 3]>,
}

struct Builder {
    limits: SurfaceLimits,
    work: u64,
    triangles: usize,
    mesh: SurfaceMesh,
}

fn build(map: &ParsedMap, limits: SurfaceLimits) -> Result<RoadSurface, MapError> {
    let mut builder = Builder {
        limits,
        work: 0,
        triangles: 0,
        mesh: SurfaceMesh::default(),
    };
    // Edge points of the roads of each junction, to pave it.
    let mut junctions: std::collections::BTreeMap<&str, Vec<[f64; 3]>> = Default::default();
    for road in map.roads.values() {
        let ends = road.sections.iter().skip(1).map(|s| s.s);
        let ends = ends.chain([road.road.length]);
        for (index, (section, end)) in road.sections.iter().zip(ends).enumerate() {
            let strip = Strip::new(road, section, end);
            if strip.kinds.is_empty() {
                continue;
            }
            let rows = builder.rows(&strip)?;
            if let Some(junction) = &road.road.junction {
                let edges = junctions.entry(junction).or_default();
                for row in &rows {
                    edges.extend(row.points.first().into_iter().chain(row.points.last()));
                }
            }
            builder.strip(&strip, &rows, index)?;
        }
    }
    let mut unfilled = Vec::new();
    for (id, points) in junctions {
        match paving(id, &points) {
            Some(patch) => builder.push(patch)?,
            None => unfilled.push(id.to_string()),
        }
    }
    Ok(RoadSurface {
        mesh: builder.mesh,
        unfilled_junctions: unfilled,
    })
}

/// One lane section, seen as borders and the lanes between them.
struct Strip<'a> {
    road: &'a RoadData,
    section: &'a Section,
    end: f64,
    /// Lane ids, right to left.
    lanes: Vec<i32>,
    kinds: Vec<SurfaceKind>,
}

impl<'a> Strip<'a> {
    fn new(road: &'a RoadData, section: &'a Section, end: f64) -> Self {
        // Map order is by id: -n .. -1, then 1 .. m, which is right to left.
        let (lanes, kinds) = section
            .lanes
            .iter()
            .map(|(&id, lane)| (id, lane.surface))
            .unzip();
        Self {
            road,
            section,
            end,
            lanes,
            kinds,
        }
    }

    /// Number of lanes right of the reference line.
    fn right(&self) -> usize {
        self.lanes.iter().filter(|&&id| id < 0).count()
    }

    fn invalid(&self, s: f64, reason: &str) -> MapError {
        MapError::Invalid {
            context: format!("road {} at s = {s}", self.road.road.id),
            reason: reason.to_string(),
        }
    }

    /// Where any record changes, from the start of the section to its end.
    fn breaks(&self) -> Vec<f64> {
        let (start, end) = (self.section.s, self.end);
        let road = self.road;
        let mut breaks: Vec<f64> = within(&road.geometry, |g| g.s, start, end)
            .iter()
            .map(|g| g.s)
            .chain(
                within(&road.elevation, |r| r.s, start, end)
                    .iter()
                    .map(|r| r.s),
            )
            .chain(
                within(&road.lane_offset, |r| r.s, start, end)
                    .iter()
                    .map(|r| r.s),
            )
            .chain(
                self.section
                    .lanes
                    .values()
                    .flat_map(|lane| lane.width.iter().map(|r| start + r.s)),
            )
            .filter(|&s| s > start + MIN_BREAK && s < end - MIN_BREAK)
            .collect();
        breaks.sort_by(f64::total_cmp);
        breaks.dedup_by(|next, kept| *next - *kept < MIN_BREAK);
        breaks.insert(0, start);
        breaks.push(end);
        breaks
    }
}

impl Builder {
    fn charge(&mut self, cost: u64) -> Result<(), MapError> {
        self.work = self.work.saturating_add(cost);
        if self.work > self.limits.max_work {
            return Err(MapError::TooLarge {
                what: "unit of surface generation work",
                limit: self.limits.max_work as usize,
            });
        }
        Ok(())
    }

    /// `from_below` takes the records in force up to `s`, for the end of an
    /// interval.
    fn row(&mut self, strip: &Strip, s: f64, from_below: bool) -> Result<Row, MapError> {
        let road = strip.road;
        let piece = active(&road.geometry, |g| g.s, s, from_below)
            .or(road.geometry.first())
            .ok_or_else(|| strip.invalid(s, "no reference line"))?;
        let ds = s - piece.s;
        let quadrature = match piece.shape {
            Shape::Spiral { .. } => (piece.max_curvature() * ds.abs() * 20.0) as u64,
            Shape::Line | Shape::Arc { .. } => 0,
        };
        self.charge(strip.lanes.len() as u64 + 1 + quadrature)?;
        let reference = piece.at(ds);

        let right = strip.right();
        let offset = evaluate(&road.lane_offset, s, from_below).0;
        let mut borders = vec![offset; strip.lanes.len() + 1];
        let width = |lane: i32| {
            let records = &strip.section.lanes[&lane].width;
            evaluate(records, s - strip.section.s, from_below)
                .0
                .max(0.0)
        };
        // Outwards from the reference line on both sides.
        for index in (0..right).rev() {
            borders[index] = borders[index + 1] - width(strip.lanes[index]);
        }
        for index in right..strip.lanes.len() {
            borders[index + 1] = borders[index] + width(strip.lanes[index]);
        }

        let z = evaluate(&road.elevation, s, from_below).0;
        let (sin, cos) = reference.heading.sin_cos();
        let mut points = Vec::with_capacity(borders.len());
        for mut t in borders {
            // Beyond the centre of curvature the strip would fold over itself.
            if reference.curvature > 0.0 {
                t = t.min(1.0 / reference.curvature);
            } else if reference.curvature < 0.0 {
                t = t.max(1.0 / reference.curvature);
            }
            let point = [reference.x - t * sin, reference.y + t * cos, z];
            if !point.iter().all(|v| v.abs() <= MAX_COORDINATE) {
                return Err(strip.invalid(s, "surface lies out of range"));
            }
            points.push(point);
        }
        Ok(Row { s, points })
    }

    /// The stations of a strip, in order.
    fn rows(&mut self, strip: &Strip) -> Result<Vec<Row>, MapError> {
        let mut rows: Vec<Row> = Vec::new();
        let breaks = strip.breaks();
        // Gathering and sorting them is work too.
        self.charge(breaks.len() as u64)?;
        for pair in breaks.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let first = self.row(strip, from, false)?;
            match rows.last() {
                // Records that change without a jump share the station.
                Some(last) if same_points(&last.points, &first.points) => {}
                Some(last) => {
                    let rise = (first.points[0][2] - last.points[0][2]).abs();
                    if rise > MAX_ELEVATION_STEP {
                        return Err(strip.invalid(from, "the elevation profile has a step"));
                    }
                    rows.push(first);
                }
                None => rows.push(first),
            }
            let steps = ((to - from) / MAX_STEP).ceil().max(1.0) as u64;
            for step in 1..=steps {
                let at = from + (to - from) * step as f64 / steps as f64;
                let s = if step == steps { to } else { at };
                let end = self.row(strip, s, true)?;
                self.refine(strip, &mut rows, end)?;
                // Enough rows already to exceed the triangle budget.
                if rows.len() > self.limits.max_triangles {
                    return Err(self.too_many_triangles());
                }
            }
        }
        Ok(rows)
    }

    /// Appends the stations that reach `end` from the last row.
    fn refine(&mut self, strip: &Strip, rows: &mut Vec<Row>, end: Row) -> Result<(), MapError> {
        let mut targets = vec![end];
        while let Some(target) = targets.pop() {
            let last = rows.last().expect("a strip starts with a row");
            let (from, length) = (last.s, target.s - last.s);
            let mut middle = None;
            if length > 2.0 * MIN_STEP {
                // Three points, so that an S shape cannot hide between them.
                for fraction in [0.25, 0.75, 0.5] {
                    let row = self.row(strip, from + fraction * length, false)?;
                    let last = rows.last().expect("a strip starts with a row");
                    let off = row
                        .points
                        .iter()
                        .zip(last.points.iter().zip(&target.points))
                        .any(|(point, (a, b))| from_chord(point, a, b, fraction) > TOLERANCE);
                    if off {
                        middle = Some(if fraction == 0.5 {
                            row
                        } else {
                            self.row(strip, from + 0.5 * length, false)?
                        });
                        break;
                    }
                }
            }
            if let Some(middle) = middle {
                targets.push(target);
                targets.push(middle);
                continue;
            }
            let last = rows.last().expect("a strip starts with a row");
            let rise = (target.points[0][2] - last.points[0][2]).abs();
            if rise > MAX_GRADE * length + MAX_ELEVATION_STEP {
                return Err(strip.invalid(from, "the road is steeper than 45 degrees"));
            }
            rows.push(target);
            if rows.len() > self.limits.max_triangles {
                return Err(self.too_many_triangles());
            }
        }
        Ok(())
    }

    fn too_many_triangles(&self) -> MapError {
        MapError::TooLarge {
            what: "surface triangle",
            limit: self.limits.max_triangles,
        }
    }

    fn push(&mut self, patch: SurfacePatch) -> Result<(), MapError> {
        if patch.triangles.is_empty() {
            return Ok(());
        }
        self.triangles += patch.triangles.len();
        if self.triangles > self.limits.max_triangles {
            return Err(self.too_many_triangles());
        }
        self.mesh.patches.push(patch);
        Ok(())
    }

    /// Splits a strip into patches that share their end rows.
    fn strip(&mut self, strip: &Strip, rows: &[Row], section: usize) -> Result<(), MapError> {
        let borders = strip.lanes.len() + 1;
        let per_patch = (MAX_PATCH_VERTICES / borders).max(2);
        let mut start = 0;
        while start + 1 < rows.len() {
            let end = (start + per_patch).min(rows.len());
            let source = format!("road {} section {section}", strip.road.road.id);
            self.push(patch(source, &rows[start..end], &strip.kinds))?;
            start = end - 1;
        }
        Ok(())
    }
}

fn patch(source: String, rows: &[Row], kinds: &[SurfaceKind]) -> SurfacePatch {
    let mut patch = SurfacePatch {
        source,
        vertices: Vec::new(),
        triangles: Vec::new(),
        kinds: Vec::new(),
    };
    let mut previous: Vec<u32> = Vec::new();
    for row in rows {
        let mut indices: Vec<u32> = Vec::with_capacity(row.points.len());
        for (border, &point) in row.points.iter().enumerate() {
            // Lanes of no width share their border vertex.
            let index = match indices.last() {
                Some(&index) if same_point(&row.points[border - 1], &point) => index,
                _ => {
                    patch.vertices.push(point);
                    patch.vertices.len() as u32 - 1
                }
            };
            indices.push(index);
        }
        if !previous.is_empty() {
            for (lane, &kind) in kinds.iter().enumerate() {
                let (a, b) = (previous[lane], indices[lane]);
                let (c, d) = (indices[lane + 1], previous[lane + 1]);
                for triangle in [[a, b, c], [a, c, d]] {
                    if area(&patch.vertices, triangle) > MIN_AREA {
                        patch.triangles.push(triangle);
                        patch.kinds.push(kind);
                    }
                }
            }
        }
        previous = indices;
    }
    patch
}

/// Twice the area seen from above; positive when counter-clockwise.
fn area(vertices: &[[f64; 3]], triangle: [u32; 3]) -> f64 {
    let [a, b, c] = triangle.map(|i| vertices[i as usize]);
    cross(&a, &b, &c)
}

fn cross(a: &[f64; 3], b: &[f64; 3], c: &[f64; 3]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
}

fn same_point(a: &[f64; 3], b: &[f64; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= SAME_POINT)
}

fn same_points(a: &[[f64; 3]], b: &[[f64; 3]]) -> bool {
    a.iter().zip(b).all(|(a, b)| same_point(a, b))
}

/// Distance from `point` to the point at `fraction` of the edge from `a` to `b`.
fn from_chord(point: &[f64; 3], a: &[f64; 3], b: &[f64; 3], fraction: f64) -> f64 {
    let squared: f64 = (0..3)
        .map(|i| {
            let chord = a[i] + fraction * (b[i] - a[i]);
            (point[i] - chord) * (point[i] - chord)
        })
        .sum();
    squared.sqrt()
}

/// A flat polygon under the convex hull of the edges of a junction, or `None`
/// when they are not close to one plane.
fn paving(junction: &str, points: &[[f64; 3]]) -> Option<SurfacePatch> {
    let origin = *points.first()?;
    // Least squares of `z = c + a x + b y`, about the first point.
    let relative = |p: &[f64; 3]| [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
    let count = points.len() as f64;
    let mut mean = [0.0; 3];
    for point in points.iter().map(relative) {
        for i in 0..3 {
            mean[i] += point[i] / count;
        }
    }
    let (mut xx, mut xy, mut yy, mut xz, mut yz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for point in points.iter().map(relative) {
        let [x, y, z] = [point[0] - mean[0], point[1] - mean[1], point[2] - mean[2]];
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xz += x * z;
        yz += y * z;
    }
    let determinant = xx * yy - xy * xy;
    // Points on a line cover no area.
    let spread = determinant > 1.0e-9 * (xx + yy) * (xx + yy);
    if !spread {
        return None;
    }
    let a = (xz * yy - yz * xy) / determinant;
    let b = (yz * xx - xz * xy) / determinant;
    let plane = |p: &[f64; 3]| {
        let [x, y, _] = relative(p);
        origin[2] + mean[2] + a * (x - mean[0]) + b * (y - mean[1])
    };
    let (low, high) = points
        .iter()
        .map(|p| p[2] - plane(p))
        .fold((0.0_f64, 0.0_f64), |(low, high), d| {
            (low.min(d), high.max(d))
        });
    if high - low > JUNCTION_FLATNESS {
        return None;
    }
    let vertices: Vec<[f64; 3]> = hull(points)
        .into_iter()
        .take(MAX_PATCH_VERTICES)
        .map(|p| [p[0], p[1], plane(&p) + low - JUNCTION_DEPTH])
        .collect();
    let triangles: Vec<[u32; 3]> = (1..vertices.len().saturating_sub(1) as u32)
        .map(|i| [0, i, i + 1])
        .filter(|&triangle| area(&vertices, triangle) > MIN_AREA)
        .collect();
    Some(SurfacePatch {
        source: format!("junction {junction}"),
        kinds: vec![SurfaceKind::Junction; triangles.len()],
        vertices,
        triangles,
    })
}

/// Convex hull seen from above, counter-clockwise (monotone chain).
fn hull(points: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    sorted.dedup_by(|a, b| (a[0] - b[0]).abs() <= SAME_POINT && (a[1] - b[1]).abs() <= SAME_POINT);
    let half = |points: &mut dyn Iterator<Item = &[f64; 3]>| {
        let mut chain: Vec<[f64; 3]> = Vec::new();
        for point in points {
            while chain.len() >= 2
                && cross(&chain[chain.len() - 2], &chain[chain.len() - 1], point) <= MIN_AREA
            {
                chain.pop();
            }
            chain.push(*point);
        }
        // The last point starts the other half.
        chain.pop();
        chain
    };
    let mut lower = half(&mut sorted.iter());
    lower.extend(half(&mut sorted.iter().rev()));
    lower
}
