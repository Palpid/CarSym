//! From OSM ways to roads, junctions and connecting roads.
//!
//! Pipeline: filter ways, project, split them at the nodes where roads meet,
//! merge nearby junction nodes, trim every road end back from its junction,
//! round the corners with arcs (`sim-map` demands a smooth reference line) and
//! join the arms of each junction with connecting roads.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use crate::osm::{Osm, Way};
use crate::project::Projection;
use crate::{ImportError, ImportOptions};

/// Lane count per direction is capped here, whatever the tags say.
pub const MAX_LANES_PER_DIRECTION: u8 = 4;
/// Segments shorter than this, in metres, are dropped.
const MIN_SEGMENT: f64 = 8.0;
/// Distance from the junction node at which a road ends: `base + half width`.
const SETBACK_BASE: f64 = 6.0;
/// The same for a junction of two roads, which is only a join.
const SETBACK_JOIN: f64 = 2.0;
/// Most of a segment that the two junction trims may take, each.
const MAX_TRIM_FRACTION: f64 = 0.4;
/// A turn of the reference line above this angle (rad) becomes a junction.
const SHARP: f64 = 1.2;
/// Room, in metres, between the inside of a corner and the outer lane edge.
const CORNER_MARGIN: f64 = 1.0;
const MIN_CONNECTOR_RADIUS: f64 = 2.5;
/// Below this turn (rad) a connecting road is a straight line.
const STRAIGHT: f64 = 0.14;
/// Movements turning more than this (rad) are not built (U-turns).
const MAX_TURN: f64 = 150.0 * PI / 180.0;
/// A turn counts as left or right beyond this (rad), else as straight.
const TURN_THRESHOLD: f64 = 30.0 * PI / 180.0;
const COLLINEAR: f64 = 1e-6;
const MAX_ITERATIONS: usize = 64;
const PROMOTE_ITERATIONS: usize = 6;
const MAX_EXTENT: f64 = 50_000.0;

/// Lanes of a road: `left` with positive ids, `right` with negative ones.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub left: u8,
    pub right: u8,
    pub width: f64,
}

impl Layout {
    pub fn lanes(&self) -> u32 {
        u32::from(self.left) + u32::from(self.right)
    }

    pub fn half_width(&self) -> f64 {
        0.5 * f64::from(self.lanes()) * self.width
    }

    /// Lateral shift of the lanes from the reference line (OpenDRIVE
    /// `laneOffset`): a one-way carriageway is centred on its axis.
    pub fn offset(&self) -> f64 {
        if self.left == 0 {
            0.5 * f64::from(self.right) * self.width
        } else {
            0.0
        }
    }

    /// Lateral position, left of the reference line, of the centre of a lane.
    pub fn lane_t(&self, lane: i32) -> f64 {
        let n = f64::from(lane.unsigned_abs()) - 0.5;
        if lane > 0 {
            self.offset() + n * self.width
        } else {
            self.offset() - n * self.width
        }
    }
}

/// One element of a reference line: a line or an arc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub x: f64,
    pub y: f64,
    pub heading: f64,
    pub length: f64,
    /// 0 for a line.
    pub curvature: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Start,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contact {
    pub road: u32,
    pub end: End,
    pub lane: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RoadKind {
    Street {
        layout: Layout,
        /// Junction at the start / end of the road, if any.
        start: Option<u32>,
        end: Option<u32>,
    },
    Connector {
        junction: u32,
        width: f64,
        from: Contact,
        to: Contact,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Road {
    pub id: u32,
    pub name: String,
    pub pieces: Vec<Piece>,
    pub kind: RoadKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    pub incoming: u32,
    pub connecting: u32,
    pub from_lane: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Junction {
    pub id: u32,
    pub connections: Vec<Connection>,
}

/// What the import kept and what it left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    pub ways_total: usize,
    pub ways_used: usize,
    pub ways_skipped: usize,
    pub streets: usize,
    pub junctions: usize,
    pub connectors: usize,
    pub segments_dropped: usize,
    pub promoted_corners: usize,
    pub movements_skipped: usize,
    pub lane_km: f64,
}

#[derive(Debug)]
pub struct Network {
    pub projection: Projection,
    pub roads: Vec<Road>,
    pub junctions: Vec<Junction>,
    pub stats: Stats,
}

impl Piece {
    fn line(x: f64, y: f64, heading: f64, length: f64) -> Self {
        Self {
            x,
            y,
            heading,
            length,
            curvature: 0.0,
        }
    }
}

pub fn pieces_length(pieces: &[Piece]) -> f64 {
    pieces.iter().map(|p| p.length).sum()
}

fn wrap(angle: f64) -> f64 {
    (angle + PI).rem_euclid(2.0 * PI) - PI
}

fn sub(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 - b.0, a.1 - b.1)
}

fn norm(v: (f64, f64)) -> f64 {
    v.0.hypot(v.1)
}

fn cross(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

// ---------------------------------------------------------------- ways

/// Lanes per direction by `highway` value, for two-way and one-way roads, and
/// the lane width in metres.
fn defaults(highway: &str) -> (u8, u8, f64) {
    match highway {
        "primary" => (2, 2, 3.5),
        "secondary" => (2, 2, 3.5),
        "tertiary" => (1, 2, 3.25),
        _ => (1, 1, 3.0),
    }
}

/// `(layout, reversed)` of a way that the import keeps.
fn classify(way: &Way, allowed: &[String]) -> Option<(Layout, bool)> {
    let tag = |k: &str| way.tags.get(k).map(String::as_str);
    let highway = tag("highway")?;
    if !allowed.iter().any(|a| a == highway) || way.refs.len() < 2 {
        return None;
    }
    if tag("area") == Some("yes")
        || matches!(tag("access"), Some("no" | "private"))
        || matches!(tag("motor_vehicle"), Some("no" | "private"))
        || matches!(tag("motorcar"), Some("no" | "private"))
        || matches!(
            tag("service"),
            Some("parking_aisle" | "driveway" | "drive-through" | "emergency_access")
        )
    {
        return None;
    }
    let roundabout = matches!(tag("junction"), Some("roundabout" | "circular"));
    let (oneway, reversed) = match tag("oneway") {
        Some("yes" | "true" | "1") => (true, false),
        Some("-1" | "reverse") => (true, true),
        Some(_) => (false, false),
        None => (roundabout, false),
    };
    let (two, one, width) = defaults(highway);
    let lanes: Option<u8> = tag("lanes").and_then(|v| v.trim().parse().ok());
    let per_direction = match (oneway, lanes) {
        (true, Some(n)) if n >= 1 => n,
        (true, _) => one,
        (false, Some(n)) if n >= 2 => n.div_ceil(2),
        (false, _) => two,
    }
    .clamp(1, MAX_LANES_PER_DIRECTION);
    let layout = Layout {
        left: if oneway { 0 } else { per_direction },
        right: per_direction,
        width,
    };
    Some((layout, reversed))
}

/// A run of consecutive nodes of one way that are all usable.
struct Run {
    name: String,
    layout: Layout,
    nodes: Vec<i64>,
}

/// Part of a run between two break nodes.
struct Seg {
    run: usize,
    nodes: Vec<i64>,
}

type SegKey = (usize, i64, i64);

impl Seg {
    fn key(&self) -> SegKey {
        (self.run, self.nodes[0], self.nodes[self.nodes.len() - 1])
    }
    fn first(&self) -> i64 {
        self.nodes[0]
    }
    fn last(&self) -> i64 {
        self.nodes[self.nodes.len() - 1]
    }
}

fn split(runs: &[Run], breaks: &BTreeSet<i64>) -> Vec<Seg> {
    let mut segs = Vec::new();
    for (run, r) in runs.iter().enumerate() {
        let mut current = vec![r.nodes[0]];
        for &node in &r.nodes[1..] {
            current.push(node);
            if breaks.contains(&node) {
                let next = vec![node];
                segs.push(Seg {
                    run,
                    nodes: std::mem::replace(&mut current, next),
                });
            }
        }
    }
    segs
}

// ------------------------------------------------------------- clusters

fn find(parent: &mut BTreeMap<i64, i64>, mut n: i64) -> i64 {
    while parent[&n] != n {
        let up = parent[&parent[&n]];
        parent.insert(n, up);
        n = up;
    }
    n
}

/// Junction nodes closer than `distance` are one junction. The map gives the
/// smallest node id of each group.
fn cluster(
    eligible: &BTreeSet<i64>,
    pos: &BTreeMap<i64, (f64, f64)>,
    distance: f64,
) -> BTreeMap<i64, i64> {
    let mut parent: BTreeMap<i64, i64> = eligible.iter().map(|&n| (n, n)).collect();
    if distance > 0.0 {
        let cell = |n: i64| {
            let (x, y) = pos[&n];
            ((x / distance).floor() as i64, (y / distance).floor() as i64)
        };
        let mut grid: BTreeMap<(i64, i64), Vec<i64>> = BTreeMap::new();
        for &n in eligible {
            grid.entry(cell(n)).or_default().push(n);
        }
        for &n in eligible {
            let (cx, cy) = cell(n);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for &m in grid.get(&(cx + dx, cy + dy)).into_iter().flatten() {
                        if m > n && norm(sub(pos[&n], pos[&m])) <= distance {
                            let (a, b) = (find(&mut parent, n), find(&mut parent, m));
                            parent.insert(a.max(b), a.min(b));
                        }
                    }
                }
            }
        }
    }
    let nodes: Vec<i64> = parent.keys().copied().collect();
    nodes
        .into_iter()
        .map(|n| (n, find(&mut parent, n)))
        .collect()
}

// ------------------------------------------------------------- geometry

/// The polyline with `from_start` metres cut off the start and `from_end` off
/// the end. The second list names the OSM node of each point, `None` for the
/// new end points.
fn trim(
    nodes: &[i64],
    pts: &[(f64, f64)],
    from_start: f64,
    from_end: f64,
) -> (Vec<(f64, f64)>, Vec<Option<i64>>) {
    let mut cum = vec![0.0];
    for pair in pts.windows(2) {
        cum.push(cum[cum.len() - 1] + norm(sub(pair[1], pair[0])));
    }
    let total = cum[cum.len() - 1];
    let (lo, hi) = (from_start, total - from_end);
    let at = |d: f64| {
        let i = cum.partition_point(|&c| c <= d).clamp(1, pts.len() - 1);
        let span = cum[i] - cum[i - 1];
        let t = if span > 0.0 {
            (d - cum[i - 1]) / span
        } else {
            0.0
        };
        (
            pts[i - 1].0 + t * (pts[i].0 - pts[i - 1].0),
            pts[i - 1].1 + t * (pts[i].1 - pts[i - 1].1),
        )
    };
    let mut out = vec![if from_start > 0.0 { at(lo) } else { pts[0] }];
    let mut names = vec![if from_start > 0.0 {
        None
    } else {
        Some(nodes[0])
    }];
    for i in 1..pts.len() - 1 {
        if cum[i] > lo + 1e-6 && cum[i] < hi - 1e-6 {
            out.push(pts[i]);
            names.push(Some(nodes[i]));
        }
    }
    let last = pts.len() - 1;
    out.push(if from_end > 0.0 { at(hi) } else { pts[last] });
    names.push(if from_end > 0.0 {
        None
    } else {
        Some(nodes[last])
    });
    (out, names)
}

/// Lines and arcs through `pts`, rounding each corner with the largest arc
/// that fits. `Err` lists the corners that cannot be rounded safely.
fn pieces(pts: &[(f64, f64)], half_width: f64) -> Result<Vec<Piece>, Vec<usize>> {
    let mut out = Vec::new();
    let mut failing = Vec::new();
    let mut cursor = pts[0];
    let n = pts.len();
    for i in 1..n - 1 {
        let (d1, d2) = (sub(pts[i], pts[i - 1]), sub(pts[i + 1], pts[i]));
        let (l1, l2) = (norm(d1), norm(d2));
        if l1 < 1e-9 || l2 < 1e-9 {
            continue;
        }
        let (h1, h2) = (d1.1.atan2(d1.0), d2.1.atan2(d2.0));
        let theta = wrap(h2 - h1);
        if theta.abs() < COLLINEAR {
            continue;
        }
        let tangent = 0.5 * l1.min(l2);
        let tan_half = (0.5 * theta.abs()).tan();
        let radius = tangent / tan_half;
        if theta.abs() > SHARP || radius < half_width + CORNER_MARGIN {
            failing.push(i);
            continue;
        }
        let a = (
            pts[i].0 - tangent * d1.0 / l1,
            pts[i].1 - tangent * d1.1 / l1,
        );
        let reach = sub(a, cursor);
        let reach_len = norm(reach);
        if reach_len > 1e-6 {
            out.push(Piece::line(
                cursor.0,
                cursor.1,
                reach.1.atan2(reach.0),
                reach_len,
            ));
        }
        out.push(Piece {
            x: a.0,
            y: a.1,
            heading: h1,
            length: radius * theta.abs(),
            curvature: theta.signum() / radius,
        });
        cursor = (
            pts[i].0 + tangent * d2.0 / l2,
            pts[i].1 + tangent * d2.1 / l2,
        );
    }
    if !failing.is_empty() {
        return Err(failing);
    }
    let reach = sub(pts[n - 1], cursor);
    let reach_len = norm(reach);
    if reach_len > 1e-6 {
        out.push(Piece::line(
            cursor.0,
            cursor.1,
            reach.1.atan2(reach.0),
            reach_len,
        ));
    }
    Ok(out)
}

/// A smooth path from `p0` heading `h0` to `p1` heading `h1`: line, arc, line.
/// `None` if there is no sensible one.
fn connector(p0: (f64, f64), h0: f64, p1: (f64, f64), h1: f64) -> Option<Vec<Piece>> {
    let theta = wrap(h1 - h0);
    let v = sub(p1, p0);
    let dist = norm(v);
    let (u0, u1) = ((h0.cos(), h0.sin()), (h1.cos(), h1.sin()));
    if dist < 1.0 || v.0 * u0.0 + v.1 * u0.1 <= 0.0 {
        return None;
    }
    if theta.abs() < STRAIGHT {
        return Some(vec![Piece::line(p0.0, p0.1, v.1.atan2(v.0), dist)]);
    }
    let c = cross(u0, u1);
    let d0 = cross(v, u1) / c;
    let d1 = -cross(v, u0) / c;
    if !(d0 > 0.2 && d1 > 0.2) {
        return None;
    }
    let tangent = d0.min(d1);
    let radius = tangent / (0.5 * theta.abs()).tan();
    if radius < MIN_CONNECTOR_RADIUS {
        return None;
    }
    let x = (p0.0 + d0 * u0.0, p0.1 + d0 * u0.1);
    let a = (x.0 - tangent * u0.0, x.1 - tangent * u0.1);
    let b = (x.0 + tangent * u1.0, x.1 + tangent * u1.1);
    let mut out = Vec::new();
    if d0 - tangent > 1e-6 {
        out.push(Piece::line(p0.0, p0.1, h0, d0 - tangent));
    }
    out.push(Piece {
        x: a.0,
        y: a.1,
        heading: h0,
        length: radius * theta.abs(),
        curvature: theta.signum() / radius,
    });
    if d1 - tangent > 1e-6 {
        out.push(Piece::line(b.0, b.1, h1, d1 - tangent));
    }
    Some(out)
}

// ------------------------------------------------------------ evaluation

/// A road that survived the checks, before ids are given.
struct Geom {
    run: usize,
    pieces: Vec<Piece>,
    start: ((f64, f64), f64),
    end: ((f64, f64), f64),
    /// Junction keys (the smallest node id of each junction).
    start_junction: Option<i64>,
    end_junction: Option<i64>,
}

#[derive(Default)]
struct Failures {
    promote: BTreeSet<i64>,
    segments: BTreeSet<SegKey>,
}

struct Built {
    geoms: Vec<Geom>,
    dropped: usize,
}

fn evaluate(
    runs: &[Run],
    pos: &BTreeMap<i64, (f64, f64)>,
    breaks: &BTreeSet<i64>,
    banned: &BTreeSet<SegKey>,
    merge_distance: f64,
) -> Result<Built, Failures> {
    let segs = split(runs, breaks);
    let mut ends: BTreeMap<i64, u32> = BTreeMap::new();
    for s in &segs {
        *ends.entry(s.first()).or_default() += 1;
        *ends.entry(s.last()).or_default() += 1;
    }
    let eligible: BTreeSet<i64> = ends
        .iter()
        .filter(|(_, c)| **c >= 2)
        .map(|(n, _)| *n)
        .collect();
    let rep = cluster(&eligible, pos, merge_distance);
    let key = |n: i64| rep.get(&n).copied().unwrap_or(n);

    let length = |s: &Seg| -> f64 {
        s.nodes
            .windows(2)
            .map(|w| norm(sub(pos[&w[1]], pos[&w[0]])))
            .sum()
    };
    let mut dropped = 0;
    let kept: Vec<&Seg> = segs
        .iter()
        .filter(|s| {
            let keep = !banned.contains(&s.key())
                && key(s.first()) != key(s.last())
                && length(s) >= MIN_SEGMENT;
            if !keep {
                dropped += 1;
            }
            keep
        })
        .collect();

    // Arms per junction key; a junction needs two.
    let mut arms: BTreeMap<i64, u32> = BTreeMap::new();
    let mut half: BTreeMap<i64, f64> = BTreeMap::new();
    for s in &kept {
        let hw = runs[s.run].layout.half_width();
        for k in [key(s.first()), key(s.last())] {
            *arms.entry(k).or_default() += 1;
            let h = half.entry(k).or_insert(0.0);
            *h = h.max(hw);
        }
    }
    let setback = |k: i64| -> Option<f64> {
        match arms.get(&k) {
            Some(&n) if n >= 3 => Some(SETBACK_BASE + half[&k]),
            Some(2) => Some(SETBACK_JOIN + half[&k]),
            _ => None,
        }
    };

    let mut failures = Failures::default();
    let mut geoms = Vec::new();
    for s in kept {
        let layout = runs[s.run].layout;
        let pts: Vec<(f64, f64)> = s.nodes.iter().map(|n| pos[n]).collect();
        let total = length(s);
        let (ka, kb) = (key(s.first()), key(s.last()));
        let cut = |k: i64| setback(k).map_or(0.0, |d| d.min(MAX_TRIM_FRACTION * total));
        let (tp, names) = trim(&s.nodes, &pts, cut(ka), cut(kb));
        match pieces(&tp, layout.half_width()) {
            Ok(pieces) => {
                let n = tp.len();
                let (d0, d1) = (sub(tp[1], tp[0]), sub(tp[n - 1], tp[n - 2]));
                geoms.push(Geom {
                    run: s.run,
                    pieces,
                    start: (tp[0], d0.1.atan2(d0.0)),
                    end: (tp[n - 1], d1.1.atan2(d1.0)),
                    start_junction: setback(ka).map(|_| ka),
                    end_junction: setback(kb).map(|_| kb),
                });
            }
            Err(bad) => {
                failures.segments.insert(s.key());
                failures
                    .promote
                    .extend(bad.iter().filter_map(|&i| names[i]));
            }
        }
    }
    if failures.segments.is_empty() {
        Ok(Built { geoms, dropped })
    } else {
        Err(failures)
    }
}

// ------------------------------------------------------------- junctions

/// The end of a street where it meets a junction.
struct Arm {
    road: u32,
    at_start: bool,
    layout: Layout,
    point: (f64, f64),
    /// Heading of the reference line there.
    heading: f64,
}

impl Arm {
    /// Heading of traffic entering the junction through this arm.
    fn heading_in(&self) -> f64 {
        if self.at_start {
            self.heading + PI
        } else {
            self.heading
        }
    }

    fn lane_point(&self, lane: i32) -> (f64, f64) {
        let t = self.layout.lane_t(lane);
        (
            self.point.0 - t * self.heading.sin(),
            self.point.1 + t * self.heading.cos(),
        )
    }

    /// Lane ids entering the junction, kerb lane first.
    fn inbound(&self) -> Vec<i32> {
        if self.at_start {
            (1..=i32::from(self.layout.left)).rev().collect()
        } else {
            (1..=i32::from(self.layout.right))
                .rev()
                .map(|k| -k)
                .collect()
        }
    }

    /// Lane ids leaving the junction, kerb lane first.
    fn outbound(&self) -> Vec<i32> {
        if self.at_start {
            (1..=i32::from(self.layout.right))
                .rev()
                .map(|k| -k)
                .collect()
        } else {
            (1..=i32::from(self.layout.left)).rev().collect()
        }
    }

    fn contact_end(&self) -> End {
        if self.at_start { End::Start } else { End::End }
    }
}

/// Lane pairs for a movement from `inbound` lanes to `outbound` lanes that
/// turns by `theta`: indices into the kerb-first lists.
fn lane_pairs(theta: f64, n_in: usize, n_out: usize) -> Vec<(usize, usize)> {
    if theta <= -TURN_THRESHOLD {
        vec![(0, 0)]
    } else if theta >= TURN_THRESHOLD {
        vec![(n_in - 1, n_out - 1)]
    } else {
        (0..n_in).map(|k| (k, k.min(n_out - 1))).collect()
    }
}

// ----------------------------------------------------------------- build

pub fn build(osm: &Osm, options: &ImportOptions) -> Result<Network, ImportError> {
    let mut stats = Stats {
        ways_total: osm.ways.len(),
        ..Stats::default()
    };
    let inside = |lat: f64, lon: f64| {
        options
            .clip
            .is_none_or(|[s, w, n, e]| lat >= s && lat <= n && lon >= w && lon <= e)
    };
    let mut runs: Vec<Run> = Vec::new();
    for way in &osm.ways {
        let Some((layout, reversed)) = classify(way, &options.highways) else {
            stats.ways_skipped += 1;
            continue;
        };
        let mut refs = way.refs.clone();
        if reversed {
            refs.reverse();
        }
        refs.dedup();
        let name = way.tags.get("name").cloned().unwrap_or_default();
        let before = runs.len();
        let mut current: Vec<i64> = Vec::new();
        // A node that is missing or outside the clip box ends the run.
        for node in refs.into_iter().map(Some).chain([None]) {
            let usable =
                node.filter(|n| osm.nodes.get(n).is_some_and(|&(lat, lon)| inside(lat, lon)));
            if let Some(node) = usable {
                current.push(node);
                continue;
            }
            if current.len() >= 2 {
                runs.push(Run {
                    name: name.clone(),
                    layout,
                    nodes: std::mem::take(&mut current),
                });
            }
            current.clear();
        }
        if runs.len() > before {
            stats.ways_used += 1;
        } else {
            stats.ways_skipped += 1;
        }
    }
    if runs.is_empty() {
        return Err(ImportError::NoRoads);
    }

    let used: BTreeSet<i64> = runs.iter().flat_map(|r| r.nodes.iter().copied()).collect();
    let (mut lat_min, mut lat_max, mut lon_min, mut lon_max) =
        (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for n in &used {
        let (lat, lon) = osm.nodes[n];
        lat_min = lat_min.min(lat);
        lat_max = lat_max.max(lat);
        lon_min = lon_min.min(lon);
        lon_max = lon_max.max(lon);
    }
    let round5 = |v: f64| (v * 1e5).round() / 1e5;
    let (lat0, lon0) = options.origin.unwrap_or((
        round5(0.5 * (lat_min + lat_max)),
        round5(0.5 * (lon_min + lon_max)),
    ));
    let projection = Projection::new(lat0, lon0);
    let mut pos = BTreeMap::new();
    for n in &used {
        let (lat, lon) = osm.nodes[n];
        let p = projection.forward(lat, lon);
        if p.0.abs() > MAX_EXTENT || p.1.abs() > MAX_EXTENT {
            return Err(ImportError::TooLarge {
                what: "metre of extent from the origin",
                limit: MAX_EXTENT as usize,
            });
        }
        pos.insert(*n, p);
    }

    // Nodes where roads end, meet or are joined.
    let mut usage: BTreeMap<i64, u32> = BTreeMap::new();
    for r in &runs {
        for n in &r.nodes {
            *usage.entry(*n).or_default() += 1;
        }
    }
    let mut breaks: BTreeSet<i64> = usage
        .iter()
        .filter(|(_, c)| **c >= 2)
        .map(|(n, _)| *n)
        .collect();
    for r in &runs {
        breaks.insert(r.nodes[0]);
        breaks.insert(r.nodes[r.nodes.len() - 1]);
    }
    let mut banned = BTreeSet::new();
    let mut promoted = 0;
    let mut built = None;
    for iteration in 0..MAX_ITERATIONS {
        match evaluate(&runs, &pos, &breaks, &banned, options.merge_distance) {
            Ok(b) => {
                built = Some(b);
                break;
            }
            Err(f) => {
                if iteration < PROMOTE_ITERATIONS {
                    let before = breaks.len();
                    breaks.extend(f.promote);
                    promoted += breaks.len() - before;
                } else {
                    banned.extend(f.segments);
                }
            }
        }
    }
    let built = built.ok_or_else(|| {
        ImportError::Invalid("the sharp corners of the extract could not be resolved".to_string())
    })?;
    stats.promoted_corners = promoted;
    stats.segments_dropped = built.dropped + banned.len();
    if built.geoms.is_empty() {
        return Err(ImportError::NoRoads);
    }

    // Ids: streets 1.., then connecting roads; junctions 1..
    let junction_keys: BTreeSet<i64> = built
        .geoms
        .iter()
        .flat_map(|g| [g.start_junction, g.end_junction])
        .flatten()
        .collect();
    let junction_id: BTreeMap<i64, u32> = junction_keys
        .iter()
        .zip(1u32..)
        .map(|(&k, id)| (k, id))
        .collect();
    let mut roads: Vec<Road> = Vec::new();
    let mut arms: BTreeMap<u32, Vec<Arm>> = BTreeMap::new();
    for (index, g) in built.geoms.iter().enumerate() {
        let id = index as u32 + 1;
        let run = &runs[g.run];
        let (start, end) = (
            g.start_junction.map(|k| junction_id[&k]),
            g.end_junction.map(|k| junction_id[&k]),
        );
        for (junction, at_start, (point, heading)) in [(start, true, g.start), (end, false, g.end)]
        {
            if let Some(j) = junction {
                arms.entry(j).or_default().push(Arm {
                    road: id,
                    at_start,
                    layout: run.layout,
                    point,
                    heading,
                });
            }
        }
        roads.push(Road {
            id,
            name: run.name.clone(),
            pieces: g.pieces.clone(),
            kind: RoadKind::Street {
                layout: run.layout,
                start,
                end,
            },
        });
    }
    stats.streets = roads.len();

    let mut next_road = roads.len() as u32 + 1;
    let mut junctions = Vec::new();
    for (&id, list) in &arms {
        let mut connections = Vec::new();
        let mut seen = BTreeSet::new();
        for a in list {
            for b in list {
                if (a.road, a.at_start) == (b.road, b.at_start) {
                    continue;
                }
                let theta = wrap(b.heading_in() + PI - a.heading_in());
                let (ins, outs) = (a.inbound(), b.outbound());
                if theta.abs() > MAX_TURN || ins.is_empty() || outs.is_empty() {
                    continue;
                }
                for (i, o) in lane_pairs(theta, ins.len(), outs.len()) {
                    let (from, to) = (ins[i], outs[o]);
                    if !seen.insert((a.road, a.at_start, from, b.road, b.at_start, to)) {
                        continue;
                    }
                    let path = connector(
                        a.lane_point(from),
                        a.heading_in(),
                        b.lane_point(to),
                        b.heading_in() + PI,
                    );
                    let Some(path) = path else {
                        stats.movements_skipped += 1;
                        continue;
                    };
                    let road = next_road;
                    next_road += 1;
                    roads.push(Road {
                        id: road,
                        name: format!("j{id}"),
                        pieces: path,
                        kind: RoadKind::Connector {
                            junction: id,
                            width: a.layout.width,
                            from: Contact {
                                road: a.road,
                                end: a.contact_end(),
                                lane: from,
                            },
                            to: Contact {
                                road: b.road,
                                end: b.contact_end(),
                                lane: to,
                            },
                        },
                    });
                    connections.push(Connection {
                        incoming: a.road,
                        connecting: road,
                        from_lane: from,
                    });
                }
            }
        }
        junctions.push(Junction { id, connections });
    }
    stats.junctions = junctions.len();
    stats.connectors = roads.len() - stats.streets;
    stats.lane_km = roads
        .iter()
        .map(|r| {
            let lanes = match &r.kind {
                RoadKind::Street { layout, .. } => f64::from(layout.lanes()),
                RoadKind::Connector { .. } => 1.0,
            };
            pieces_length(&r.pieces) * lanes
        })
        .sum::<f64>()
        / 1000.0;
    Ok(Network {
        projection,
        roads,
        junctions,
        stats,
    })
}
