//! Local probe of an OpenDRIVE map: builds its surface, checks that the lanes
//! and their seams lie on it, drives every driving lane and every junction
//! connection with a simple steering controller, and times it all.
//!
//! `cargo run --release -p sim-physics --example drive_map -- <map.xodr>`

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use sim_core::{
    Command, CommandOutcome, EntityId, Event, InputCommand, Pose, SurfaceMesh, WorldConfig,
};
use sim_map::{LaneGraph, LaneId, SurfaceLimits};
use sim_physics::{Scene, Simulation, VehicleSpec};

const SPACING: f64 = 0.25;
const SPEED: f64 = 7.0;
/// Length of route behind which no more lanes are appended, in metres.
const ROUTE: f64 = 120.0;

/// Triangles bucketed by 10 m squares, to ask for the height at a point.
struct Heights<'a> {
    mesh: &'a SurfaceMesh,
    cells: BTreeMap<(i64, i64), Vec<(usize, usize)>>,
}

impl<'a> Heights<'a> {
    fn new(mesh: &'a SurfaceMesh) -> Self {
        let mut cells: BTreeMap<(i64, i64), Vec<(usize, usize)>> = BTreeMap::new();
        for (patch, data) in mesh.patches.iter().enumerate() {
            for (triangle, indices) in data.triangles.iter().enumerate() {
                let corners = indices.map(|i| data.vertices[i as usize]);
                let range = |axis: usize| {
                    let low = corners.iter().map(|c| c[axis]).fold(f64::MAX, f64::min);
                    let high = corners.iter().map(|c| c[axis]).fold(f64::MIN, f64::max);
                    cell(low)..=cell(high)
                };
                for x in range(0) {
                    for y in range(1) {
                        cells.entry((x, y)).or_default().push((patch, triangle));
                    }
                }
            }
        }
        Self { mesh, cells }
    }

    fn top(&self, x: f64, y: f64) -> Option<f64> {
        let near = self.cells.get(&(cell(x), cell(y)))?;
        near.iter()
            .filter_map(|&(patch, triangle)| {
                let data = &self.mesh.patches[patch];
                let [a, b, c] = data.triangles[triangle].map(|i| data.vertices[i as usize]);
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
                let v = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / area;
                let w = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / area;
                (v >= -1e-6 && w >= -1e-6 && v + w <= 1.0 + 1e-6)
                    .then(|| a[2] + v * (b[2] - a[2]) + w * (c[2] - a[2]))
            })
            .reduce(f64::max)
    }
}

fn cell(v: f64) -> i64 {
    (v / 10.0).floor() as i64
}

/// A route starting with `lanes`, extended along the first successors.
fn route(graph: &LaneGraph, mut lanes: Vec<LaneId>) -> (Vec<LaneId>, Vec<Pose>) {
    let mut points: Vec<Pose> = Vec::new();
    let mut length = 0.0;
    let mut used = 0;
    loop {
        while used < lanes.len() {
            let lane = graph.lane(&lanes[used]).unwrap();
            length += lane.s_end - lane.s_start;
            let samples = graph.centerline(&lane.id, SPACING).unwrap();
            points.extend(samples.into_iter().map(|s| s.pose));
            used += 1;
        }
        let next = graph.successors(lanes.last().unwrap()).unwrap().first();
        match next {
            Some(next) if length < ROUTE && !lanes.contains(next) => lanes.push(next.clone()),
            _ => break,
        }
    }
    (lanes, points)
}

fn control(sim: &mut Simulation, actor_id: EntityId, throttle: f64, brake: f64, steer: f64) {
    let input = InputCommand {
        tick: sim.tick(),
        actor_id,
        throttle,
        brake,
        steer,
        gear: 1,
    };
    sim.apply(Command::Input(input)).unwrap();
}

struct Outcome {
    height: f64,
    lateral: f64,
    metres: f64,
}

fn drive(surface: &Arc<SurfaceMesh>, points: &[Pose]) -> Result<Outcome, String> {
    let spec = VehicleSpec::default();
    let scene = Scene {
        surface: Some(surface.clone()),
        ..Scene::default()
    };
    let mut sim = Simulation::new(WorldConfig::new(1), spec, &scene).unwrap();
    // Half a car inside the start, and short of the very end.
    let first = (spec.chassis_half_extents[0] / SPACING).ceil() as usize + 1;
    let margin = (8.0 / SPACING) as usize;
    if points.len() <= first + margin + 4 {
        return Ok(Outcome {
            height: 0.0,
            lateral: 0.0,
            metres: 0.0,
        });
    }
    let start = points[first];
    let pose = sim.resting_pose(start.x, start.y, start.yaw, Some(start.z));
    let id = match sim.apply(Command::Spawn { pose }) {
        Ok(CommandOutcome::Spawned { actor_id }) => actor_id,
        other => return Err(format!("spawn: {other:?}")),
    };
    let distance = |a: &Pose, b: &Pose| (a.x - b.x).hypot(a.y - b.y);
    let mut nearest = first;
    let mut outcome = Outcome {
        height: 0.0,
        lateral: 0.0,
        metres: 0.0,
    };
    for _ in 0..60 * 120 {
        let car = sim.snapshot().entities[0];
        // The closest of the next few points: where two lanes meet, the points
        // may step back by a fraction of a millimetre.
        nearest = (nearest..points.len().min(nearest + 20))
            .min_by(|&a, &b| {
                distance(&points[a], &car.pose).total_cmp(&distance(&points[b], &car.pose))
            })
            .unwrap_or(nearest);
        if nearest + margin >= points.len() {
            outcome.metres = (nearest - first) as f64 * SPACING;
            return Ok(outcome);
        }
        let at = points[nearest];
        let across = (car.pose.y - at.y) * at.yaw.cos() - (car.pose.x - at.x) * at.yaw.sin();
        outcome.lateral = outcome.lateral.max(across.abs());
        outcome.height = outcome
            .height
            .max((car.pose.z - at.z - spec.rest_height()).abs());
        let now = car.velocity.linear[0].hypot(car.velocity.linear[1]);
        // Slower where the next ten metres turn.
        let ahead = points[(nearest + 40).min(points.len() - 1)];
        let turn = (ahead.yaw - at.yaw).sin().atan2((ahead.yaw - at.yaw).cos());
        let wanted = SPEED.min(4.0 / turn.abs().max(0.1));
        let reach = 3.0 + 0.2 * now;
        let target = points[(nearest + (reach / SPACING) as usize).min(points.len() - 1)];
        let bearing = (target.y - car.pose.y).atan2(target.x - car.pose.x) - car.pose.yaw;
        let reach = distance(&target, &car.pose).max(1.0);
        let angle = (2.0 * spec.wheelbase * bearing.sin() / reach).atan();
        control(
            &mut sim,
            id,
            (0.5 * (wanted - now)).clamp(0.0, 1.0),
            (0.2 * (now - wanted - 0.5)).clamp(0.0, 1.0),
            (angle / spec.max_steer_angle).clamp(-1.0, 1.0),
        );
        let events = sim.step();
        if let Some(event) = events.iter().find(|e| matches!(e, Event::Collision { .. })) {
            return Err(format!(
                "{event:?} at ({:.1}, {:.1})",
                car.pose.x, car.pose.y
            ));
        }
    }
    Err("did not arrive".to_string())
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: drive_map <map.xodr>");
    let xml = std::fs::read_to_string(path).unwrap();

    let started = Instant::now();
    let graph = LaneGraph::from_xodr(&xml).unwrap();
    graph.validate().unwrap();
    println!("import and validation: {:?}", started.elapsed());
    let started = Instant::now();
    let built = graph.surface(SurfaceLimits::default()).unwrap();
    println!("surface generation: {:?}", started.elapsed());
    let mesh = &built.mesh;
    println!(
        "roads {}, junctions {}, driving lanes {}",
        graph.roads().count(),
        graph.junctions().count(),
        graph.lanes().count()
    );
    println!(
        "patches {}, vertices {}, triangles {}, unpaved junctions {:?}",
        mesh.patches.len(),
        mesh.vertex_count(),
        mesh.triangle_count(),
        built.unfilled_junctions
    );

    // Lanes and wheel tracks against the mesh.
    let heights = Heights::new(mesh);
    let (mut points, mut missing, mut off) = (0usize, 0usize, 0.0_f64);
    let mut missing_lanes = BTreeSet::new();
    for lane in graph.lanes() {
        for sample in graph.centerline(&lane.id, 0.5).unwrap() {
            if sample.s < lane.s_start + 0.05 || sample.s > lane.s_end - 0.05 {
                continue;
            }
            let side = 0.8_f64.min(sample.width / 2.0 - 0.02).max(0.0);
            for across in [-side, 0.0, side] {
                let x = sample.pose.x - across * sample.pose.yaw.sin();
                let y = sample.pose.y + across * sample.pose.yaw.cos();
                points += 1;
                match heights.top(x, y) {
                    Some(z) => off = off.max((z - sample.pose.z).abs()),
                    None => {
                        missing += 1;
                        missing_lanes.insert(lane.id.to_string());
                    }
                }
            }
        }
    }
    println!("lane points {points}: {missing} without surface, height off by at most {off:.4} m");
    if missing > 0 {
        println!("  lanes with holes: {missing_lanes:?}");
    }

    // Jumps between the end of a lane and the start of each successor.
    let (mut seams, mut gap, mut wide) = (0, 0.0_f64, 0);
    for lane in graph.lanes() {
        let end = *graph.centerline(&lane.id, 1000.0).unwrap().last().unwrap();
        for next in graph.successors(&lane.id).unwrap() {
            let start = graph.centerline(next, 1000.0).unwrap()[0];
            let (a, b) = (end.pose, start.pose);
            let jump = (a.x - b.x).hypot(a.y - b.y).hypot(a.z - b.z);
            seams += 1;
            gap = gap.max(jump);
            if jump > 0.05 {
                wide += 1;
            }
        }
    }
    println!("lane seams {seams}: largest jump {gap:.4} m, {wide} over 0.05 m");

    // Every driving lane outside junctions, and every junction lane from the
    // lane before it.
    let surface = Arc::new(built.mesh.clone());
    let mut routes: Vec<(String, Vec<LaneId>)> = Vec::new();
    for lane in graph.lanes() {
        let junction = graph.road(&lane.id.road).unwrap().junction.is_some();
        if !junction {
            routes.push((format!("lane {}", lane.id), vec![lane.id.clone()]));
            continue;
        }
        let mut lanes = vec![lane.id.clone()];
        if let Some(before) = graph.predecessors(&lane.id).unwrap().first() {
            lanes.insert(0, before.clone());
        }
        routes.push((format!("junction lane {}", lane.id), lanes));
    }
    let started = Instant::now();
    let (mut ran, mut short, mut metres) = (0, 0, 0.0);
    let (mut height, mut lateral) = (0.0_f64, 0.0_f64);
    let mut failures = Vec::new();
    for (name, lanes) in &routes {
        let (_, points) = route(&graph, lanes.clone());
        match drive(&surface, &points) {
            Ok(outcome) if outcome.metres == 0.0 => short += 1,
            Ok(outcome) => {
                ran += 1;
                metres += outcome.metres;
                height = height.max(outcome.height);
                lateral = lateral.max(outcome.lateral);
                if outcome.height > 0.05 || outcome.lateral > 1.0 {
                    failures.push(format!(
                        "{name}: height {:.3} lateral {:.3}",
                        outcome.height, outcome.lateral
                    ));
                }
            }
            Err(error) => failures.push(format!("{name}: {error}")),
        }
    }
    let on_junctions = routes.iter().filter(|(n, _)| n.starts_with('j')).count();
    println!(
        "routes {} ({on_junctions} through junctions): {ran} driven, {short} too short, \
         {metres:.0} m, worst height {height:.3} m, worst lateral {lateral:.3} m, {:?}",
        routes.len(),
        started.elapsed()
    );
    println!("failures {}", failures.len());
    for failure in &failures {
        println!("  {failure}");
    }

    // Stepping.
    for count in [1, 100] {
        let scene = Scene {
            surface: Some(surface.clone()),
            ..Scene::default()
        };
        let started = Instant::now();
        let spec = VehicleSpec::default();
        let mut sim = Simulation::new(WorldConfig::new(1), spec, &scene).unwrap();
        let built_in = started.elapsed();
        let mut placed = 0;
        'lanes: for lane in graph.lanes() {
            for sample in graph.centerline(&lane.id, 12.0).unwrap() {
                let at = sample.pose;
                let pose = sim.resting_pose(at.x, at.y, at.yaw, Some(at.z));
                if let Ok(CommandOutcome::Spawned { actor_id }) = sim.apply(Command::Spawn { pose })
                {
                    control(&mut sim, actor_id, 0.2, 0.0, 0.0);
                    placed += 1;
                    if placed == count {
                        break 'lanes;
                    }
                }
            }
        }
        let ticks = 600;
        let started = Instant::now();
        for _ in 0..ticks {
            sim.step();
        }
        let rate = f64::from(ticks) / started.elapsed().as_secs_f64();
        println!("{placed} vehicles: world built in {built_in:?}, {rate:.0} ticks/s");
    }
}
