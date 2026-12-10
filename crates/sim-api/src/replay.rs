//! Saving and replaying recordings. The format and the comparison are in
//! `sim-replay`; here they meet files, maps and sessions.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use sim_assets::MapStore;

use crate::map::{self, LoadedMap};
use crate::session::{EventLog, Session, Stop, Watch, recording_limits};
use crate::{
    ApiError, ErrorCode, FileAccess, Limits, MapSource, RECORDING_EXTENSION, Recording,
    RecordingSaved, RecordingSource, ReplayOpened, ReplayReport, SaveRecording, vehicle,
};

pub(crate) fn save(
    request: SaveRecording,
    recording: Recording,
    files: &FileAccess,
    limits: &Limits,
) -> Result<RecordingSaved, ApiError> {
    let text = serialize(&recording, limits)?;
    if let Some(path) = &request.path {
        files.create(path, text.as_bytes())?;
    }
    Ok(RecordingSaved {
        session_id: request.session_id,
        ticks: recording.ticks,
        commands: recording.commands.len(),
        checkpoints: recording.checkpoints.len(),
        truncated: recording.truncated,
        end: recording.end.clone(),
        recording: request.path.is_none().then(|| Box::new(recording)),
        path: request.path,
    })
}

/// A new world made as the recording says, driven by it.
pub(crate) fn open(
    source: RecordingSource,
    files: &FileAccess,
    maps: &MapStore,
    limits: &Limits,
) -> Result<(Session, ReplayOpened), ApiError> {
    let bounds = recording_limits(limits);
    let recording = match source {
        RecordingSource::Inline(recording) => {
            recording.check(&bounds)?;
            *recording
        }
        RecordingSource::Path(path) => {
            let text = files.read(&path, None, limits.max_recording_bytes)?;
            Recording::parse(&text, &bounds)?
        }
    };
    let spec = vehicle(&recording.vehicle)?;
    let loaded = load_map(&recording, files, maps, limits)?;
    let mut session = Session::new(
        recording.seed,
        Some(recording.timestep_seconds),
        loaded,
        spec,
        recording.obstacles.clone(),
        limits,
    )?;
    let opened = ReplayOpened {
        session_id: String::new(),
        ticks: recording.ticks,
        seed: recording.seed,
        timestep_seconds: session.timestep_seconds(),
        vehicle: recording.vehicle.clone(),
        map: session.map().map(map::summary),
    };
    session.play(recording, limits);
    Ok((session, opened))
}

/// The installed map of the recording, if it is the very same one.
fn load_map(
    recording: &Recording,
    files: &FileAccess,
    maps: &MapStore,
    limits: &Limits,
) -> Result<Option<LoadedMap>, ApiError> {
    let Some(wanted) = &recording.map else {
        return Ok(None);
    };
    let source = MapSource::Package(wanted.id.clone());
    let loaded = map::load(&source, files, maps, None, limits)?;
    match &loaded.identity {
        Some(found) if found == wanted => Ok(Some(loaded)),
        found => {
            let version = found.as_ref().map_or("none", |found| &found.version);
            Err(ApiError::new(
                ErrorCode::RecordingMismatch,
                format!(
                    "map `{}` here is version {version}, and its content is not that of version {} \
                     that was recorded",
                    wanted.id, wanted.version
                ),
            )
            .with_hint("install the map package the recording was made on"))
        }
    }
}

pub(crate) fn run(
    source: RecordingSource,
    files: &FileAccess,
    maps: &MapStore,
    limits: &Limits,
    cancel: &dyn Fn() -> bool,
) -> Result<ReplayReport, ApiError> {
    let watch = Watch::start(cancel, limits);
    let (mut session, opened) = open(source, files, maps, limits)?;
    // At most `max_recording_ticks`, which `open` has checked.
    let ticks = opened.ticks as u32;
    let mut log = EventLog::default();
    let advance = session.advance(ticks, &watch, &mut log, limits);
    if advance.stopped == Some(Stop::Deadline) {
        return Err(ApiError::deadline(
            limits.max_request_millis,
            advance.completed,
        ));
    }
    let mut snapshot = session.snapshot();
    snapshot.events.truncate(limits.max_events_per_response);
    let (player, simulation) = session
        .player()
        .ok_or_else(|| ApiError::new(ErrorCode::Internal, "a replay without a player"))?;
    // A recording of no steps ends without having run one.
    player.conclude(simulation);
    let cancelled = advance.stopped == Some(Stop::Cancelled);
    Ok(ReplayReport {
        matched: !cancelled && player.divergence().is_none(),
        ticks: opened.ticks,
        completed_ticks: advance.completed,
        cancelled,
        checkpoints_checked: player.checkpoints_checked(),
        divergence: player.divergence().cloned(),
        expected: player.recording().end.clone(),
        actual: player.digest(simulation),
        snapshot,
    })
}

/// Most files looked at when listing recordings.
const MAX_LISTED: usize = 10_000;
const PREFIX: &str = "drive-";

/// The recordings that the game keeps in the data directory of the user. They
/// are files of numbered names, and are as untrusted as any other.
#[derive(Debug, Clone)]
pub struct RecordingStore {
    directory: Option<PathBuf>,
}

impl RecordingStore {
    pub fn new(data_directory: &Path) -> Self {
        Self {
            directory: Some(data_directory.join("recordings")),
        }
    }

    pub fn from_environment() -> Self {
        let data = sim_assets::data_directory(|name| std::env::var_os(name));
        Self {
            directory: data.map(|data| data.join("recordings")),
        }
    }

    /// The file names of the recordings, newest first.
    pub fn list(&self) -> Result<Vec<String>, ApiError> {
        let entries = match std::fs::read_dir(self.directory()?) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(io_error(&error)),
        };
        let mut names: Vec<(u64, String)> = entries
            .take(MAX_LISTED)
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter_map(|name| Some((number(&name)?, name)))
            .collect();
        names.sort_unstable_by(|a, b| b.cmp(a));
        Ok(names.into_iter().map(|(_, name)| name).collect())
    }

    /// Writes a new file and returns its path.
    pub fn save(&self, recording: &Recording, limits: &Limits) -> Result<PathBuf, ApiError> {
        let text = serialize(recording, limits)?;
        let directory = self.directory()?;
        std::fs::create_dir_all(directory).map_err(|error| io_error(&error))?;
        let last = self.list()?.first().and_then(|name| number(name));
        let next = last.unwrap_or(0).saturating_add(1);
        let path = directory.join(format!("{PREFIX}{next:04}.{RECORDING_EXTENSION}"));
        FileAccess::Unrestricted.create(utf8(&path)?, text.as_bytes())?;
        Ok(path)
    }

    /// Reads and checks one of the files that [`Self::list`] names.
    pub fn load(&self, name: &str, limits: &Limits) -> Result<Recording, ApiError> {
        if number(name).is_none() {
            return Err(ApiError::new(
                ErrorCode::InvalidArgument,
                "not the name of a recording",
            ));
        }
        let path = self.directory()?.join(name);
        let text = FileAccess::Unrestricted.read(utf8(&path)?, None, limits.max_recording_bytes)?;
        Ok(Recording::parse(&text, &recording_limits(limits))?)
    }

    fn directory(&self) -> Result<&Path, ApiError> {
        self.directory.as_deref().ok_or_else(|| {
            ApiError::new(
                ErrorCode::IoError,
                "there is no data directory for this user",
            )
        })
    }
}

/// The number in `drive-<number>.carsymrec`, and nothing for any other name.
fn number(name: &str) -> Option<u64> {
    let digits = name
        .strip_prefix(PREFIX)?
        .strip_suffix(RECORDING_EXTENSION)?
        .strip_suffix('.')?;
    digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| digits.parse().ok())?
}

fn utf8(path: &Path) -> Result<&str, ApiError> {
    path.to_str()
        .ok_or_else(|| ApiError::new(ErrorCode::IoError, "the data directory is not UTF-8"))
}

fn io_error(error: &std::io::Error) -> ApiError {
    ApiError::new(ErrorCode::IoError, error.to_string())
}

fn serialize(recording: &Recording, limits: &Limits) -> Result<String, ApiError> {
    let text = serde_json::to_string(recording)
        .map_err(|error| ApiError::new(ErrorCode::Internal, error.to_string()))?;
    // What is saved must be readable back.
    if text.len() > limits.max_recording_bytes {
        return Err(ApiError::limit(
            "bytes in a recording",
            limits.max_recording_bytes,
        ));
    }
    Ok(text)
}
