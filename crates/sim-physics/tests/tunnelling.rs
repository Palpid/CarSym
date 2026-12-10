//! Vehicles must not pass through each other. With the default spec each car tops
//! out at 50 m/s; a second spec goes up to the largest `max_speed` accepted, so
//! the tested bound is 300 m/s of closing speed.

use std::f64::consts::{FRAC_PI_2, PI};

use sim_core::{
    CollisionTarget, Command, CommandOutcome, EntityId, EntitySnapshot, Event, InputCommand, Pose,
    Timestep, WorldConfig,
};
use sim_physics::{BoxObstacle, Scene, Simulation, VehicleSpec};

/// Deepest overlap of the two chassis boxes still accepted, in metres. Contacts
/// are soft, so a hard impact sinks in briefly; passing through needs the full
/// 0.8 m height or 1.8 m width of the chassis.
const MAX_PENETRATION: f64 = 0.45;

#[derive(Clone, Copy)]
struct Car {
    x: f64,
    y: f64,
    yaw: f64,
}

fn axes(e: &EntitySnapshot) -> [[f64; 3]; 3] {
    let q = e.orientation;
    let (x, y, z, w) = (q.x, q.y, q.z, q.w);
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
        ],
        [
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
        ],
        [
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// How far two chassis boxes at the given centres overlap (separating axis
/// test); zero or negative when they are apart.
fn penetration(half: [f64; 3], offset: [f64; 3], a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> f64 {
    let mut candidates: Vec<[f64; 3]> = a.iter().chain(&b).copied().collect();
    for i in a {
        for j in b {
            candidates.push(cross(i, j));
        }
    }
    candidates
        .into_iter()
        .filter_map(|axis| {
            let length = dot(axis, axis).sqrt();
            if length < 1e-6 {
                return None;
            }
            let n = axis.map(|v| v / length);
            let radius = |frame: [[f64; 3]; 3]| -> f64 {
                (0..3).map(|i| half[i] * dot(frame[i], n).abs()).sum()
            };
            Some(radius(a) + radius(b) - dot(offset, n).abs())
        })
        .fold(f64::INFINITY, f64::min)
}

/// Drives both cars at full throttle and returns the deepest overlap seen,
/// sampled between ticks too, so that jumping over the other car in one step is
/// caught, along with the highest closing speed before first contact.
fn collide(
    name: &str,
    spec: VehicleSpec,
    first: Car,
    second: Car,
    seconds: f64,
    dt: f64,
) -> (f64, f64) {
    let config = WorldConfig {
        seed: 1,
        timestep: Timestep::from_seconds(dt).unwrap(),
    };
    let mut sim = Simulation::new(config, spec, &Scene::default()).unwrap();
    for car in [first, second] {
        let pose = Pose {
            x: car.x,
            y: car.y,
            z: spec.rest_height(),
            yaw: car.yaw,
        };
        let Ok(CommandOutcome::Spawned { actor_id }) = sim.apply(Command::Spawn { pose }) else {
            panic!("spawn rejected");
        };
        drive(&mut sim, actor_id);
    }

    let mut worst: f64 = 0.0;
    let mut closing: f64 = 0.0;
    let mut previous = sim.snapshot().entities;
    let mut reported = false;
    for _ in 0..(seconds / dt) as u32 {
        reported |= sim.step().iter().any(|event| {
            matches!(
                event,
                Event::Collision {
                    other: CollisionTarget::Actor { .. },
                    ..
                }
            )
        });
        let now = sim.snapshot().entities;
        let offset = |cars: &[EntitySnapshot]| {
            [
                cars[1].pose.x - cars[0].pose.x,
                cars[1].pose.y - cars[0].pose.y,
                cars[1].pose.z - cars[0].pose.z,
            ]
        };
        let (from, to) = (offset(&previous), offset(&now));
        for step in 1..=8 {
            let f = f64::from(step) / 8.0;
            let between = [0, 1, 2].map(|i| from[i] + f * (to[i] - from[i]));
            let depth = penetration(
                spec.chassis_half_extents,
                between,
                axes(&now[0]),
                axes(&now[1]),
            );
            worst = worst.max(depth);
        }
        if !reported {
            let [vx, vy, vz] = [0, 1, 2].map(|i| (to[i] - from[i]) / dt);
            closing = closing.max((vx * vx + vy * vy + vz * vz).sqrt());
        }
        previous = now;
        // The rest of the run only repeats the aftermath.
        if worst > MAX_PENETRATION {
            break;
        }
    }
    // Without a reported hit the case proves nothing, or a hit went unnoticed.
    assert!(reported, "{name}: no collision between the cars");
    (worst, closing)
}

fn drive(sim: &mut Simulation, actor_id: EntityId) {
    sim.apply(Command::Input(InputCommand {
        tick: sim.tick(),
        actor_id,
        throttle: 1.0,
        brake: 0.0,
        steer: 0.0,
        gear: 1,
    }))
    .unwrap();
}

fn assert_solid(cases: impl IntoIterator<Item = (String, Car, Car, f64)>, dt: f64) {
    assert_solid_for(VehicleSpec::default(), cases, dt);
}

fn assert_solid_for(
    spec: VehicleSpec,
    cases: impl IntoIterator<Item = (String, Car, Car, f64)>,
    dt: f64,
) {
    let mut failures = Vec::new();
    let mut fastest: f64 = 0.0;
    for (name, first, second, seconds) in cases {
        let (depth, closing) = collide(&name, spec, first, second, seconds, dt);
        fastest = fastest.max(closing);
        if depth > MAX_PENETRATION {
            failures.push(format!("{name}: {depth:.2} m at {closing:.0} m/s"));
        }
    }
    println!("fastest closing speed tested: {fastest:.1} m/s");
    assert!(failures.is_empty(), "passed into each other: {failures:#?}");
}

fn head_on(gap: f64, offset: f64) -> (String, Car, Car, f64) {
    (
        format!("head-on gap {gap} offset {offset}"),
        Car {
            x: 0.0,
            y: 0.0,
            yaw: 0.0,
        },
        Car {
            x: gap,
            y: offset,
            yaw: PI,
        },
        // Enough to meet: 4 m/s² at most, fading towards 50 m/s each.
        10.0 + gap / 40.0,
    )
}

/// The Critic's reproduction.
#[test]
fn cars_800_m_apart_do_not_pass_through_each_other() {
    assert_solid([head_on(800.0, 0.0)], 1.0 / 60.0);
}

#[test]
fn head_on_impacts_from_many_gaps_are_solid() {
    let gaps = (0..50).map(|i| 6.0 + f64::from(i * i) * 0.35 + f64::from(i) * 0.137);
    assert_solid(gaps.map(|gap| head_on(gap, 0.0)), 1.0 / 60.0);
}

/// Long runs, where both cars are close to their top speed.
#[test]
fn head_on_impacts_near_top_speed_are_solid() {
    let gaps = [1500.0, 2200.0, 3100.7, 4000.0, 5000.0];
    for dt in [1.0 / 60.0, 1.0 / 30.0] {
        assert_solid(gaps.map(|gap| head_on(gap, 0.0)), dt);
    }
}

#[test]
fn off_centre_head_on_impacts_are_solid() {
    let cases = [40.0, 150.0, 401.3, 800.0]
        .into_iter()
        .flat_map(|gap| [0.4, 0.9, 1.4, 1.7].map(|offset| head_on(gap, offset)));
    assert_solid(cases, 1.0 / 60.0);
}

fn side(run: f64, miss: f64) -> (String, Car, Car, f64) {
    (
        format!("side run {run} miss {miss}"),
        Car {
            x: -run,
            y: 0.0,
            yaw: 0.0,
        },
        Car {
            x: miss,
            y: -run,
            yaw: FRAC_PI_2,
        },
        10.0 + run / 20.0,
    )
}

/// One car drives into the side of the other, both moving. The long runs are the
/// ones that passed through with speculative contacts alone.
#[test]
fn side_impacts_are_solid() {
    let runs = [
        20.0, 55.0, 130.0, 201.29, 260.0, 280.88, 400.0, 519.65, 758.42, 997.19,
    ];
    let cases = runs
        .into_iter()
        .flat_map(|run| [-1.5, 0.0, 1.5].map(|miss| side(run, miss)));
    for dt in [1.0 / 60.0, 1.0 / 30.0] {
        assert_solid(cases.clone(), dt);
    }
}

/// The largest speed a spec may ask for, at which each car covers up to 5 m per
/// step.
#[test]
fn impacts_at_the_largest_top_speed_are_solid() {
    let spec = VehicleSpec {
        max_speed: 150.0,
        max_engine_force: 12_000.0,
        ..VehicleSpec::default()
    };
    for dt in [1.0 / 60.0, 1.0 / 30.0] {
        let cases = [201.0, 905.3, 2600.0, 5000.0]
            .into_iter()
            .flat_map(|gap| [head_on(gap, 0.0), head_on(gap, 1.3), side(gap / 5.0, 0.5)]);
        assert_solid_for(spec, cases, dt);
    }
}

#[test]
fn a_thin_wall_stops_a_car_at_speed() {
    let spec = VehicleSpec::default();
    for distance in [100.0, 457.3, 1500.0] {
        let wall = BoxObstacle {
            center: [distance, 0.0, 1.0],
            half_extents: [0.05, 5.0, 1.0],
            yaw: 0.0,
            pitch: 0.0,
            joined: false,
        };
        let scene = Scene {
            obstacles: vec![wall],
            ..Scene::default()
        };
        let mut sim = Simulation::new(WorldConfig::new(1), spec, &scene).unwrap();
        let pose = Pose {
            x: 0.0,
            y: 0.0,
            z: spec.rest_height(),
            yaw: 0.0,
        };
        let Ok(CommandOutcome::Spawned { actor_id }) = sim.apply(Command::Spawn { pose }) else {
            panic!("spawn rejected");
        };
        drive(&mut sim, actor_id);
        let mut hit = false;
        for _ in 0..3000 {
            hit |= sim
                .step()
                .iter()
                .any(|event| matches!(event, Event::Collision { .. }));
            let x = sim.snapshot().entities[0].pose.x;
            assert!(x < distance, "passed the wall at {distance} m");
        }
        assert!(hit, "never reached the wall at {distance} m");
    }
}

/// The longest timestep the default suspension accepts moves a car furthest per
/// step.
#[test]
fn head_on_impacts_at_a_long_timestep_are_solid() {
    let gaps = [30.0, 90.0, 170.0, 333.0, 500.0, 800.0];
    assert_solid(gaps.map(|gap| head_on(gap, 0.0)), 1.0 / 30.0);
}
