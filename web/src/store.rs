use crate::{sync::SyncState, ApiError};
use nuzlocke_core::Run;
use serde::{Deserialize, Serialize};
use std::{
	collections::BTreeMap,
	fs::{self, File},
	io::{self, Write},
	path::PathBuf,
	sync::Mutex,
	time::{SystemTime, UNIX_EPOCH},
};

type Runs = BTreeMap<u64, Run>;

#[derive(Deserialize)]
struct SavedRuns {
	version: u8,
	#[serde(default)]
	next_id: u64,
	runs: BTreeMap<String, Run>,
	#[serde(default)]
	sync: SyncState,
}

#[derive(Serialize)]
struct RunsToSave<'a> {
	version: u8,
	next_id: u64,
	runs: BTreeMap<String, &'a Run>,
	sync: &'a SyncState,
}

#[derive(Clone)]
pub(crate) struct RunState {
	next_id: u64,
	pub runs: Runs,
	pub sync: SyncState,
}

pub struct Store {
	path: PathBuf,
	state: Mutex<RunState>,
}

impl Store {
	pub fn open(path: PathBuf, initial: Run) -> io::Result<Self> {
		let state = match fs::read_to_string(&path) {
			Ok(source) => {
				let saved: SavedRuns = toml::from_str(&source).map_err(io::Error::other)?;
				if saved.version != 1 {
					return Err(io::Error::new(
						io::ErrorKind::InvalidData,
						"Unsupported run data version",
					));
				}
				let mut runs = BTreeMap::new();
				for (key, run) in saved.runs {
					let id = key.parse::<u64>().map_err(io::Error::other)?;
					if id == 0 || runs.insert(id, run).is_some() {
						return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid run ID"));
					}
				}
				let next_id = runs
					.range(..crate::sync::CLIENT_IDS_START)
					.next_back()
					.map_or(1, |(&id, _)| id.saturating_add(1));
				RunState {
					next_id: saved.next_id.max(next_id),
					runs,
					sync: saved.sync,
				}
			}
			Err(error) if error.kind() == io::ErrorKind::NotFound => {
				let state = RunState {
					next_id: 2,
					runs: BTreeMap::from([(1, initial)]),
					sync: SyncState::default(),
				};
				Self::save(&path, &state)?;
				state
			}
			Err(error) => return Err(error),
		};
		Ok(Self {
			path,
			state: Mutex::new(state),
		})
	}

	pub fn read<T>(&self, read: impl FnOnce(&Runs) -> T) -> io::Result<T> {
		self.read_state(|state| read(&state.runs))
	}

	pub(crate) fn read_state<T>(&self, read: impl FnOnce(&RunState) -> T) -> io::Result<T> {
		let state = self
			.state
			.lock()
			.map_err(|_| io::Error::other("Run storage lock poisoned"))?;
		Ok(read(&state))
	}

	pub fn change<T>(
		&self,
		change: impl FnOnce(&mut Runs, &mut u64) -> Result<T, ApiError>,
	) -> Result<T, ApiError> {
		self.change_state(|state| {
			let result = change(&mut state.runs, &mut state.next_id)?;
			state.sync.cursor += 1;
			Ok((result, true))
		})
	}

	pub(crate) fn change_state<T>(
		&self,
		change: impl FnOnce(&mut RunState) -> Result<(T, bool), ApiError>,
	) -> Result<T, ApiError> {
		let mut state = self
			.state
			.lock()
			.map_err(|_| ApiError::storage(io::Error::other("Run storage lock poisoned")))?;
		let mut updated = state.clone();
		let (result, dirty) = change(&mut updated)?;
		if dirty {
			Self::save(&self.path, &updated).map_err(ApiError::storage)?;
			*state = updated;
		}
		Ok(result)
	}

	fn save(path: &std::path::Path, state: &RunState) -> io::Result<()> {
		let source = toml::to_string_pretty(&RunsToSave {
			version: 1,
			next_id: state.next_id,
			sync: &state.sync,
			runs: state
				.runs
				.iter()
				.map(|(id, run)| (id.to_string(), run))
				.collect(),
		})
		.map_err(io::Error::other)?;
		if let Some(parent) = path
			.parent()
			.filter(|parent| !parent.as_os_str().is_empty())
		{
			fs::create_dir_all(parent)?;
		}
		let stamp = SystemTime::now()
			.duration_since(UNIX_EPOCH)
			.map_err(io::Error::other)?
			.as_nanos();
		let temporary = path.with_extension(format!("{}.{}.tmp", std::process::id(), stamp));
		let mut file = File::create_new(&temporary)?;
		let result = (|| {
			file.write_all(source.as_bytes())?;
			file.sync_all()?;
			drop(file);
			fs::rename(&temporary, path)
		})();
		if result.is_err() {
			let _ = fs::remove_file(temporary);
		}
		result
	}
}
