//! A car that grazes a barrier must slide along it, whether the barrier is one
//! long box or the chain of short boxes that map packages produce.

use sim_core::{Command, CommandOutcome, InputCommand, Pose, WorldConfig};
use sim_physics::{BoxObstacle, Scene, Simulation, VehicleSpec};

/// Length and overlap of the pieces of a barrier, as built by `sim-assets`.
const PIECE: f64 = 3.0;
const OVERLAP: f64 = 0.05;
const RAIL_LENGTH: f64 = 600.0;
const HALF_WIDTH: f64 = 0.15;
const HALF_HEIGHT: f64 = 0.6;

fn rail(pieces: bool) -> Vec<BoxObstacle> {
    let boxed = |x0: f64, x1: f64| BoxObstacle {
        center: [(x0 + x1) / 2.0, HALF_WIDTH, HALF_HEIGHT],
        half_extents: [(x1 - x0) / 2.0, HALF_WIDTH, HALF_HEIGHT],
        yaw: 0.0,
        pitch: 0.0,
        joined: false,
    };
    if !pieces {
        return vec![boxed(0.0, RAIL_LENGTH)];
    }
    let count = (RAIL_LENGTH / PIECE) as usize;
    (0..count)
        .map(|i| {
            let (a, b) = (i as f64 * PIECE, (i + 1) as f64 * PIECE);
            let mut piece = boxed(a, b);
            piece.half_extents[0] += OVERLAP;
            piece.joined = i > 0;
            piece
        })
        .collect()
}

/// What a run along the rail looked like after first contact.
struct Slide {
    /// Worst loss of speed in one tick, m/s.
    worst_tick_loss: f64,
    /// Speed at contact minus the lowest speed afterwards, m/s.
    total_loss: f64,
    /// Largest heading change from the first tick of contact, degrees.
    yaw_change: f64,
}

fn slide(spec: VehicleSpec, pieces: bool, degrees: f64, speed: f64) -> Slide {
    let scene = Scene {
        obstacles: rail(pieces),
        surface: None,
    };
    let mut sim = Simulation::new(WorldConfig::new(1), spec, &scene).unwrap();
    let angle = degrees.to_radians();
    // The car heads towards the rail (which lies at y >= 0) and meets it about
    // 40 m after the rail starts, once it has reached the target speed.
    let run = 320.0;
    let gap = spec.chassis_half_extents[1] + 0.05 + angle.tan() * (run + 40.0);
    let pose = Pose {
        x: -run,
        y: -gap,
        z: spec.rest_height(),
        yaw: angle,
    };
    let Ok(CommandOutcome::Spawned { actor_id }) = sim.apply(Command::Spawn { pose }) else {
        panic!("spawn rejected");
    };
    let mut touched = false;
    let (mut at_contact, mut lowest, mut previous) = (0.0_f64, f64::INFINITY, 0.0_f64);
    let (mut yaw0, mut yaw_change, mut worst_tick_loss) = (0.0_f64, 0.0_f64, 0.0_f64);
    for _ in 0..(60 * 60) {
        let entity = sim.snapshot().entities[0];
        let [vx, vy, _] = entity.velocity.linear;
        let now = vx.hypot(vy);
        // Hold the target speed on the approach; no steering ever.
        let throttle = if touched {
            1.0
        } else {
            ((speed - now) * 0.5).clamp(0.0, 1.0)
        };
        sim.apply(Command::Input(InputCommand {
            tick: sim.tick(),
            actor_id,
            throttle,
            brake: 0.0,
            steer: 0.0,
            gear: 1,
        }))
        .unwrap();
        let events = sim.step();
        let hit = events
            .iter()
            .any(|event| matches!(event, sim_core::Event::Collision { .. }));
        let entity = sim.snapshot().entities[0];
        let [vx, vy, _] = entity.velocity.linear;
        let speed_now = vx.hypot(vy);
        if hit && !touched {
            touched = true;
            at_contact = previous.max(speed_now);
            yaw0 = entity.pose.yaw;
            lowest = at_contact;
        } else if touched {
            worst_tick_loss = worst_tick_loss.max(previous - speed_now);
            lowest = lowest.min(speed_now);
            yaw_change = yaw_change.max((entity.pose.yaw - yaw0).abs());
            // 5 s of sliding is plenty.
            if entity.pose.x > 400.0 {
                break;
            }
        }
        previous = speed_now;
    }
    assert!(
        touched,
        "{degrees} deg at {speed} m/s never touched the rail"
    );
    Slide {
        worst_tick_loss,
        total_loss: at_contact - lowest,
        yaw_change: yaw_change.to_degrees(),
    }
}

/// Speed lost in one tick that only a hard hit explains; sliding costs the
/// friction of the contact, a few centimetres per second per tick at most.
const MAX_TICK_LOSS: f64 = 0.5;

#[test]
fn a_car_slides_along_a_chain_of_boxes_as_along_one_box() {
    let mut failures = Vec::new();
    for (name, spec) in VehicleSpec::catalog() {
        for degrees in [1.0, 2.0, 4.0, 6.0] {
            for speed in [14.0, 22.0] {
                let one = slide(spec, false, degrees, speed);
                let chain = slide(spec, true, degrees, speed);
                let case = format!("{name} {degrees} deg {speed} m/s");
                if chain.worst_tick_loss > MAX_TICK_LOSS.max(one.worst_tick_loss + 0.1)
                    || chain.total_loss > one.total_loss + 0.5
                    || chain.yaw_change > degrees + 1.5
                {
                    failures.push(format!(
                        "{case}: chain loses {:.2} m/s in a tick, {:.2} in all, turns {:.1} deg; \
                         one box {:.2}, {:.2}, {:.1}",
                        chain.worst_tick_loss,
                        chain.total_loss,
                        chain.yaw_change,
                        one.worst_tick_loss,
                        one.total_loss,
                        one.yaw_change
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "snagged on the seams: {failures:#?}");
}

#[test]
fn the_open_end_of_a_chain_still_stops_a_car() {
    for (name, spec) in VehicleSpec::catalog() {
        let scene = Scene {
            obstacles: rail(true),
            surface: None,
        };
        let mut sim = Simulation::new(WorldConfig::new(1), spec, &scene).unwrap();
        // Head-on into the first end face, at the middle of its width.
        let pose = Pose {
            x: -60.0,
            y: HALF_WIDTH,
            z: spec.rest_height(),
            yaw: 0.0,
        };
        let Ok(CommandOutcome::Spawned { actor_id }) = sim.apply(Command::Spawn { pose }) else {
            panic!("spawn rejected");
        };
        for _ in 0..(60 * 20) {
            sim.apply(Command::Input(InputCommand {
                tick: sim.tick(),
                actor_id,
                throttle: 1.0,
                brake: 0.0,
                steer: 0.0,
                gear: 1,
            }))
            .unwrap();
            sim.step();
            let x = sim.snapshot().entities[0].pose.x;
            // The chassis reaches the face with its nose, half its length ahead.
            assert!(
                x < spec.chassis_half_extents[0],
                "{name} went through the end at x = {x}"
            );
        }
    }
}
