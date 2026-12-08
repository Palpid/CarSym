use sim_core::{Command, InputCommand, Pose, WorldConfig};
use sim_map::LaneGraph;
use sim_physics::{Scene, Simulation, VehicleSpec};

use crate::{API_VERSION, Check, Diagnostics};

const MAP: &str = r#"<OpenDRIVE>
  <header revMajor="1" revMinor="6"/>
  <road id="1" length="10" junction="-1">
    <planView><geometry s="0" x="0" y="0" hdg="0" length="10"><line/></geometry></planView>
    <lanes><laneSection s="0"><right>
      <lane id="-1" type="driving"><width sOffset="0" a="3" b="0" c="0" d="0"/></lane>
    </right></laneSection></lanes>
  </road>
</OpenDRIVE>"#;

pub(crate) fn run() -> Diagnostics {
    let checks = vec![opendrive_import(), physics_repeatability(), included_maps()];
    Diagnostics {
        healthy: checks.iter().all(|check| check.ok),
        version: env!("CARGO_PKG_VERSION"),
        api_version: API_VERSION,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        checks,
    }
}

fn opendrive_import() -> Check {
    let (ok, detail) = match LaneGraph::from_xodr(MAP) {
        Ok(graph) => (
            graph.lanes().count() == 1,
            format!("{} driving lane imported", graph.lanes().count()),
        ),
        Err(error) => (false, error.to_string()),
    };
    Check {
        name: "opendrive_import",
        ok,
        detail,
    }
}

fn included_maps() -> Check {
    let (ok, detail) = match sim_assets::included(&sim_assets::PackageLimits::default()) {
        Ok(maps) => (
            !maps.is_empty(),
            format!("{} map package(s) valid", maps.len()),
        ),
        Err(error) => (false, error.to_string()),
    };
    Check {
        name: "included_maps",
        ok,
        detail,
    }
}

/// One second of driving, twice, must end in the same state.
fn physics_repeatability() -> Check {
    let run = || -> Option<_> {
        let spec = VehicleSpec::default();
        let mut sim = Simulation::new(WorldConfig::new(1), spec, &Scene::default()).ok()?;
        let pose = Pose {
            z: spec.rest_height(),
            ..Pose::default()
        };
        sim.apply(Command::Spawn { pose }).ok()?;
        let actor_id = sim.snapshot().entities.first()?.id;
        let input = InputCommand {
            tick: 0,
            actor_id,
            throttle: 1.0,
            brake: 0.0,
            steer: 0.2,
            gear: 1,
        };
        sim.apply(Command::Input(input)).ok()?;
        for _ in 0..60 {
            sim.step();
        }
        Some(sim.snapshot())
    };
    let (first, second) = (run(), run());
    let ok = first.is_some() && first == second;
    let detail = if ok {
        "two runs of 60 ticks ended in the same state"
    } else {
        "two identical runs did not end in the same state"
    };
    Check {
        name: "physics_repeatability",
        ok,
        detail: detail.to_string(),
    }
}
