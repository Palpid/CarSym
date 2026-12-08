use std::collections::{BTreeMap, BTreeSet};

use sim_assets::MapStore;
use sim_core::InputCommand;

use crate::session::{EventLog, Session, Stop, Watch};
use crate::{API_VERSION, ApiError, ErrorCode, FileAccess, Limits, Scenario};
use crate::{DEFAULT_VEHICLE, ScenarioResult, ScenarioSource, map, vehicle};

pub(crate) fn run(
    source: ScenarioSource,
    events_from: u32,
    files: &FileAccess,
    maps: &MapStore,
    limits: &Limits,
    cancel: &dyn Fn() -> bool,
) -> Result<ScenarioResult, ApiError> {
    let (scenario, path) = match source {
        ScenarioSource::Inline(scenario) => (*scenario, None),
        ScenarioSource::Path(path) => (read(&path, files, limits)?, Some(path)),
    };
    validate(&scenario, limits)?;
    let watch = Watch::start(cancel, limits);

    let loaded = scenario
        .map
        .as_ref()
        .map(|source| map::load(source, files, maps, path.as_deref(), limits))
        .transpose()?;
    let spec = vehicle(scenario.vehicle.as_deref().unwrap_or(DEFAULT_VEHICLE))?;
    let mut session = Session::new(
        scenario.seed,
        scenario.timestep_seconds,
        loaded,
        spec,
        scenario.obstacles,
        limits,
    )?;
    let mut actors = BTreeMap::new();
    for spawn in &scenario.spawns {
        let (actor_id, _) = session.spawn(&spawn.at, limits)?;
        actors.insert(spawn.name.clone(), actor_id);
    }

    // Stable, so that a later declaration for the same tick still wins.
    let mut inputs = scenario.inputs;
    inputs.sort_by_key(|input| input.tick);
    let mut pending = inputs.into_iter().peekable();
    let mut log = EventLog {
        skip: events_from as usize,
        ..EventLog::default()
    };
    let (mut completed, mut cancelled) = (0, false);
    while completed < scenario.ticks && !cancelled {
        let tick = session.tick();
        while let Some(input) = pending.next_if(|input| input.tick == tick) {
            let command = InputCommand {
                tick,
                actor_id: actors[&input.actor],
                throttle: input.throttle,
                brake: input.brake,
                steer: input.steer,
                gear: input.gear,
            };
            session.control(command, limits)?;
        }
        // Run up to the next input in one go.
        let next = pending.peek().map_or(u64::from(scenario.ticks), |i| i.tick);
        let advance = session.advance((next - tick) as u32, &watch, &mut log, limits);
        completed += advance.completed;
        if advance.stopped == Some(Stop::Deadline) {
            return Err(ApiError::deadline(limits.max_request_millis, completed));
        }
        cancelled = advance.stopped == Some(Stop::Cancelled);
    }

    let mut snapshot = session.snapshot();
    snapshot.events.truncate(limits.max_events_per_response);
    Ok(ScenarioResult {
        completed_ticks: completed,
        cancelled,
        actors,
        events: log.events,
        events_total: log.total,
        snapshot,
    })
}

fn read(path: &str, files: &FileAccess, limits: &Limits) -> Result<Scenario, ApiError> {
    let text = files.read(path, None, limits.max_request_bytes)?;
    serde_json::from_str(&text)
        .map_err(|error| invalid(format!("`{path}` is not a scenario: {error}")))
}

fn invalid(message: String) -> ApiError {
    ApiError::new(ErrorCode::InvalidScenario, message)
}

fn validate(scenario: &Scenario, limits: &Limits) -> Result<(), ApiError> {
    if scenario.version != API_VERSION {
        return Err(ApiError::new(
            ErrorCode::UnsupportedVersion,
            format!("scenario version {} is not {API_VERSION}", scenario.version),
        ));
    }
    if scenario.ticks == 0 {
        return Err(invalid("ticks must be at least 1".into()));
    }
    if scenario.ticks > limits.max_ticks_per_request {
        return Err(ApiError::limit(
            "ticks",
            limits.max_ticks_per_request as usize,
        ));
    }
    if scenario.inputs.len() > limits.max_scenario_inputs {
        return Err(ApiError::limit(
            "scenario inputs",
            limits.max_scenario_inputs,
        ));
    }
    let mut names = BTreeSet::new();
    for spawn in &scenario.spawns {
        if !names.insert(spawn.name.as_str()) {
            return Err(invalid(format!("two spawns are named `{}`", spawn.name)));
        }
    }
    for input in &scenario.inputs {
        if !names.contains(input.actor.as_str()) {
            return Err(invalid(format!("no spawn is named `{}`", input.actor)));
        }
        if input.tick >= u64::from(scenario.ticks) {
            return Err(invalid(format!(
                "input at tick {} never applies in {} ticks",
                input.tick, scenario.ticks
            )));
        }
    }
    Ok(())
}
