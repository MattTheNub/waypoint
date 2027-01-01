use crate::{species_key, BattleKind, Detail, Entry, Game};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RunError {
	#[error("The run and catalog are for different games")]
	WrongGame,
	#[error("That entry does not exist in this game")]
	UnknownEntry,
	#[error("That action does not apply to this entry")]
	WrongEntry,
	#[error("{0}")]
	Invalid(&'static str),
}

type Result<T> = std::result::Result<T, RunError>;

const AZALEA_RIVAL: &str = "silver-2";
const ROUTE_34_LOCK: &str = "ilex-route34-lock";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewOptions {
	#[serde(alias = "area_locks")]
	pub show_area_locks: bool,
	pub show_optional_areas: bool,
	#[serde(alias = "team_size")]
	pub show_team_caps: bool,
	pub show_trainer_teams: bool,
}

impl Default for ViewOptions {
	fn default() -> Self {
		Self {
			show_area_locks: true,
			show_optional_areas: true,
			show_team_caps: false,
			show_trainer_teams: false,
		}
	}
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewOption {
	AreaLocks,
	OptionalAreas,
	TeamCaps,
	TrainerTeams,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
	Starter,
	Wild,
	Static,
	Gift,
	Hatched,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pokemon {
	pub species: String,
	#[serde(default)]
	pub nickname: String,
}

impl Pokemon {
	fn validated(mut self) -> Result<Self> {
		self.species = required(&self.species, 60)?;
		self.nickname = limited(&self.nickname, 60)?;
		Ok(self)
	}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catch {
	pub original: Pokemon,
	pub method: Method,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub trades: Vec<Pokemon>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	evolutions: Vec<Pokemon>,
}

impl Catch {
	pub fn current(&self) -> &Pokemon {
		self.evolutions
			.last()
			.or_else(|| self.trades.last())
			.unwrap_or(&self.original)
	}

	fn current_mut(&mut self) -> &mut Pokemon {
		self.evolutions
			.last_mut()
			.or_else(|| self.trades.last_mut())
			.unwrap_or(&mut self.original)
	}

	pub fn evolution_options<'a>(&self, game: &'a Game) -> &'a [String] {
		if self.method == Method::Starter
			&& self.trades.is_empty()
			&& (game.id == "yellow" || game.id.starts_with("lets-go-"))
		{
			return &[];
		}
		game.evolution_options(&self.current().species)
	}

	pub fn can_undo_evolution(&self) -> bool {
		!self.evolutions.is_empty()
	}

	fn correct_current(&mut self, pokemon: Pokemon, method: Method) {
		*self.current_mut() = pokemon;
		self.method = method;
	}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Encounter {
	Missed,
	Caught {
		caught: Catch,
	},
	Dead {
		caught: Catch,
		cause: String,
		sequence: u64,
	},
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EncounterState {
	Open,
	Missed,
	Alive,
	Fainted,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockStatus {
	#[default]
	#[serde(alias = "waiting_for_story")]
	Pending,
	Active,
	Cleared,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub save_import: Option<crate::SaveImport>,
	pub game_id: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub opponent_choice: Option<String>,
	pub revision: u64,
	#[serde(default, alias = "rules")]
	pub view_options: ViewOptions,
	pub encounters: BTreeMap<String, Encounter>,
	#[serde(deserialize_with = "deserialize_defeated")]
	pub defeated: BTreeSet<String>,
	pub league_started: bool,
	#[serde(default = "default_include_kanto")]
	pub include_kanto_sequence: bool,
	#[serde(deserialize_with = "deserialize_locks")]
	pub locks: BTreeMap<String, LockStatus>,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	route_34_lock_separated: bool,
}

fn deserialize_locks<'de, D>(
	deserializer: D,
) -> std::result::Result<BTreeMap<String, LockStatus>, D::Error>
where
	D: Deserializer<'de>,
{
	let mut locks = BTreeMap::<String, LockStatus>::deserialize(deserializer)?;
	locks.retain(|_, status| *status != LockStatus::Pending);
	Ok(locks)
}

fn deserialize_defeated<'de, D>(deserializer: D) -> std::result::Result<BTreeSet<String>, D::Error>
where
	D: Deserializer<'de>,
{
	let mut defeated = BTreeSet::<String>::deserialize(deserializer)?;
	// The old catalog recorded all five consecutive battles as one win.
	if defeated.remove("kimono-girls") {
		for name in ["zuki", "naoko", "miki", "sayo", "kuni"] {
			defeated.insert(format!("kimono-girls-{name}"));
		}
	}
	Ok(defeated)
}

#[cfg(test)]
mod legacy_battle_tests {
	use super::{Action, LockStatus, Run, deserialize_defeated};
	use crate::Game;
	use serde::Deserialize;
	use std::collections::BTreeSet;

	#[derive(Deserialize)]
	struct SavedWins {
		#[serde(deserialize_with = "deserialize_defeated")]
		defeated: BTreeSet<String>,
	}

	#[test]
	fn old_kimono_win_preserves_all_five_battles() {
		let saved: SavedWins = serde_json::from_str(r#"{"defeated":["kimono-girls"]}"#).unwrap();
		assert_eq!(saved.defeated.len(), 5);
		assert!(!saved.defeated.contains("kimono-girls"));
		for name in ["zuki", "naoko", "miki", "sayo", "kuni"] {
			assert!(saved.defeated.contains(&format!("kimono-girls-{name}")));
		}
	}

	#[test]
	fn restored_emerald_story_locks_preserve_separate_battle_progress() {
		let game = Game::from_toml(include_str!("../../data/games/emerald.toml")).unwrap();
		for (id, first) in [
			("oceanic-museum", "oceanic-museum-grunt-1"),
			("mossdeep-space-center", "mossdeep-space-center-grunt-1"),
		] {
			let mut run = Run::new(&game);
			run.defeated.insert(first.into());
			assert_eq!(run.lock_status(id), LockStatus::Active);
			run.defeated.insert(id.into());
			assert_eq!(run.lock_status(id), LockStatus::Cleared);
			run.apply(&game, Action::ReopenLock { id: id.into() }).unwrap();
			assert_eq!(run.lock_status(id), LockStatus::Pending);
			assert!(!run.defeated.contains(first));
			assert!(!run.defeated.contains(id));
		}
	}
}

fn default_include_kanto() -> bool {
	true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
	ReviewSave {
		snapshot: crate::SaveSnapshot,
		choices: Vec<crate::SaveChoice>,
		sync_tracker: bool,
	},
	StopSaveSync,
	ResumeSaveSync {
		id: String,
	},
	EditEncounter {
		id: String,
		pokemon: Option<Pokemon>,
		method: Method,
		state: EncounterState,
	},
	Catch {
		id: String,
		pokemon: Pokemon,
		method: Method,
	},
	Miss {
		id: String,
	},
	Trade {
		id: String,
		pokemon: Pokemon,
	},
	Evolve {
		id: String,
		species: String,
	},
	UndoEvolution {
		id: String,
	},
	Death {
		id: String,
		#[serde(default)]
		cause: String,
	},
	RestoreEncounter {
		id: String,
	},
	Defeat {
		id: String,
	},
	ReopenBattle {
		id: String,
	},
	StartLeague,
	ReopenLeague,
	ToggleKantoSequence,
	ChooseOpponent {
		name: String,
	},
	SetLock {
		id: String,
		status: LockStatus,
	},
	ReopenLock {
		id: String,
	},
	ToggleViewOption {
		option: ViewOption,
	},
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Death {
	pub pokemon: Pokemon,
	pub area: String,
	pub cause: String,
	#[serde(skip)]
	sequence: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Summary {
	pub level_cap: Option<u8>,
	pub cap_source: Option<String>,
	pub next_battle: Option<String>,
	pub next_lock: Option<String>,
	pub captured: usize,
	pub living: usize,
	pub missed: usize,
	pub death_count: usize,
	pub recent_deaths: Vec<Death>,
	pub badges: usize,
	pub total_badges: usize,
}

impl Run {
	pub fn new(game: &Game) -> Self {
		Self {
			save_import: None,
			game_id: game.id.clone(),
			opponent_choice: None,
			revision: 0,
			view_options: ViewOptions::default(),
			encounters: BTreeMap::new(),
			defeated: BTreeSet::new(),
			league_started: false,
			include_kanto_sequence: true,
			locks: BTreeMap::new(),
			route_34_lock_separated: false,
		}
	}

	pub fn lock_status(&self, id: &str) -> LockStatus {
		self.locks.get(id).copied().unwrap_or_else(|| {
			// The briefly separated Emerald story battles used the final battle's
			// ID for the original lock. Preserve progress from those saves.
			if let Some(battles) = self.emerald_story_battles(id) {
				if self.defeated.contains(id) {
					return LockStatus::Cleared;
				}
				if battles.iter().any(|battle| self.defeated.contains(*battle)) {
					return LockStatus::Active;
				}
			}
			LockStatus::Pending
		})
	}

	pub fn apply(&mut self, game: &Game, action: Action) -> Result<()> {
		self.check_game(game)?;
		let manual_edit = !matches!(&action, Action::ReviewSave { .. });
		match action {
			Action::ReviewSave {
				snapshot,
				choices,
				sync_tracker,
			} => self.apply_save(game, snapshot, choices, sync_tracker)?,
			Action::StopSaveSync => {
				if let Some(import) = &mut self.save_import {
					import.enabled = false;
				}
			}
			Action::ResumeSaveSync { id } => self.resume_save_sync(&id)?,
			Action::EditEncounter {
				id,
				pokemon,
				method,
				state,
			} => {
				self.edit_encounter(game, id, pokemon, method, state)?;
			}
			Action::Catch {
				id,
				pokemon,
				method,
			} => {
				let Detail::Encounter { starter, .. } = Self::entry(game, &id)? else {
					return Err(RunError::WrongEntry);
				};
				if *starter != (method == Method::Starter) {
					return Err(RunError::Invalid("The starter uses its own encounter slot"));
				}
				self.check_open(&id)?;
				let caught = Catch {
					original: pokemon.validated()?,
					method,
					trades: Vec::new(),
					evolutions: Vec::new(),
				};
				self.encounters.insert(id, Encounter::Caught { caught });
			}
			Action::Miss { id } => {
				if !matches!(
					Self::entry(game, &id)?,
					Detail::Encounter { starter: false, .. }
				) {
					return Err(RunError::WrongEntry);
				}
				self.check_open(&id)?;
				self.encounters.insert(id, Encounter::Missed);
			}
			Action::Trade { id, pokemon } => {
				let Some(Encounter::Caught { caught }) = self.encounters.get_mut(&id) else {
					return Err(RunError::Invalid("Only a living Pokémon can be traded"));
				};
				caught.trades.push(pokemon.validated()?);
				caught.evolutions.clear();
			}
			Action::Evolve { id, species } => {
				let Some(Encounter::Caught { caught }) = self.encounters.get_mut(&id) else {
					return Err(RunError::Invalid("Only a living Pokémon can evolve"));
				};
				if !caught.evolution_options(game).contains(&species) {
					return Err(RunError::Invalid(
						"Choose an evolution of the current Pokémon",
					));
				}
				caught.evolutions.push(Pokemon {
					species,
					nickname: caught.current().nickname.clone(),
				});
			}
			Action::UndoEvolution { id } => {
				let Some(Encounter::Caught { caught }) = self.encounters.get_mut(&id) else {
					return Err(RunError::Invalid(
						"Only a living Pokémon can undo an evolution",
					));
				};
				let Some(previous) = caught.evolutions.pop() else {
					return Err(RunError::Invalid("There is no evolution to undo"));
				};
				caught.current_mut().nickname = previous.nickname;
			}
			Action::Death { id, cause } => {
				let (caught, sequence) = match self.encounters.get(&id) {
					Some(Encounter::Caught { caught }) => (caught, self.revision + 1),
					Some(Encounter::Dead {
						caught, sequence, ..
					}) => (caught, *sequence),
					_ => {
						return Err(RunError::Invalid(
							"Record a Pokémon before marking it as fainted",
						))
					}
				};
				let dead = Encounter::Dead {
					caught: caught.clone(),
					cause: limited(&cause, 140)?,
					sequence,
				};
				self.encounters.insert(id, dead);
			}
			Action::RestoreEncounter { id } => match self.encounters.get(&id) {
				Some(Encounter::Dead { caught, .. }) => {
					self.encounters.insert(
						id,
						Encounter::Caught {
							caught: caught.clone(),
						},
					);
				}
				Some(Encounter::Missed) => {
					self.encounters.remove(&id);
				}
				_ => return Err(RunError::Invalid("This encounter has no status to restore")),
			},
			Action::Defeat { id } => {
				let Detail::Battle { kind, .. } = Self::entry(game, &id)? else {
					return Err(RunError::WrongEntry);
				};
				if game.containing_lock(&id).is_some() {
					return Err(RunError::Invalid(
						"Record this win by clearing its area lock",
					));
				}
				self.defeated.insert(id);
				if *kind == BattleKind::EliteFour {
					self.league_started = true;
				}
			}
			Action::ReopenBattle { id } => {
				if !matches!(Self::entry(game, &id)?, Detail::Battle { .. }) {
					return Err(RunError::WrongEntry);
				}
				if id == AZALEA_RIVAL {
					self.separate_azalea_rival_win(game);
				}
				self.defeated.remove(&id);
			}
			Action::StartLeague => {
				if !game.entries().any(|entry| {
					matches!(
						entry.detail,
						Detail::Battle {
							kind: BattleKind::EliteFour,
							..
						}
					)
				}) {
					return Err(RunError::Invalid("This game has no Elite Four"));
				}
				self.league_started = true;
			}
			Action::ReopenLeague => {
				if game.entries().any(|entry| {
					self.defeated.contains(&entry.id)
						&& matches!(
							entry.detail,
							Detail::Battle {
								kind: BattleKind::EliteFour,
								..
							}
						)
				}) {
					return Err(RunError::Invalid(
						"Undo recorded Elite Four wins before reopening the challenge",
					));
				}
				self.league_started = false;
			}
			Action::ToggleKantoSequence => {
				if !matches!(game.id.as_str(), "heartgold" | "soulsilver") {
					return Err(RunError::WrongEntry);
				}
				self.include_kanto_sequence = !self.include_kanto_sequence;
			}
			Action::ChooseOpponent { name } => {
				if !game.entries().any(|entry| match &entry.detail {
					Detail::Battle { opponent_teams, .. } => opponent_teams.contains_key(&name),
					Detail::AreaLock { route, .. } | Detail::SideArea { route } => route
						.entries()
						.any(|(trainer, _)| trainer.opponent_teams.contains_key(&name)),
					_ => false,
				}) {
					return Err(RunError::Invalid("Unknown opponent choice"));
				}
				self.opponent_choice = Some(name);
			}
			Action::SetLock { id, status } => {
				if !matches!(Self::entry(game, &id)?, Detail::AreaLock { .. }) {
					return Err(RunError::WrongEntry);
				}
				if self.lock_status(&id) == LockStatus::Cleared {
					return Err(RunError::Invalid("A cleared area cannot lock again"));
				}
				if id == ROUTE_34_LOCK {
					self.separate_azalea_rival_win(game);
				}
				self.clear_emerald_story_battle_wins(&id);
				if status == LockStatus::Pending {
					self.locks.remove(&id);
				} else {
					self.locks.insert(id, status);
				}
			}
			Action::ReopenLock { id } => {
				if !matches!(Self::entry(game, &id)?, Detail::AreaLock { .. }) {
					return Err(RunError::WrongEntry);
				}
				if id == ROUTE_34_LOCK {
					self.separate_azalea_rival_win(game);
				}
				self.clear_emerald_story_battle_wins(&id);
				self.locks.remove(&id);
			}
			Action::ToggleViewOption { option } => match option {
				ViewOption::AreaLocks => {
					self.view_options.show_area_locks = !self.view_options.show_area_locks
				}
				ViewOption::OptionalAreas => {
					self.view_options.show_optional_areas = !self.view_options.show_optional_areas
				}
				ViewOption::TeamCaps => {
					self.view_options.show_team_caps = !self.view_options.show_team_caps
				}
				ViewOption::TrainerTeams => {
					self.view_options.show_trainer_teams = !self.view_options.show_trainer_teams
				}
			},
		}
		if manual_edit {
			self.protect_imported_changes();
		}
		self.revision += 1;
		Ok(())
	}

	pub(crate) fn import_pokemon_field(
		&mut self,
		id: &str,
		species: Option<&String>,
		nickname: Option<&String>,
	) -> Result<()> {
		let caught = match self.encounters.get_mut(id) {
			Some(Encounter::Caught { caught } | Encounter::Dead { caught, .. }) => caught,
			_ => {
				return Err(RunError::Invalid(
					"This imported encounter was changed. Review it again.",
				))
			}
		};
		if let Some(species) = species {
			caught.evolutions.push(Pokemon {
				species: species.clone(),
				nickname: caught.current().nickname.clone(),
			});
		}
		if let Some(nickname) = nickname {
			caught.current_mut().nickname = nickname.clone();
		}
		Ok(())
	}

	fn edit_encounter(
		&mut self,
		game: &Game,
		id: String,
		pokemon: Option<Pokemon>,
		method: Method,
		state: EncounterState,
	) -> Result<()> {
		let Detail::Encounter { starter, .. } = Self::entry(game, &id)? else {
			return Err(RunError::WrongEntry);
		};
		if state == EncounterState::Missed {
			if *starter {
				return Err(RunError::Invalid("The starter cannot be marked as missed"));
			}
			self.encounters.insert(id, Encounter::Missed);
			return Ok(());
		}
		let Some(pokemon) = pokemon else {
			self.encounters.remove(&id);
			return Ok(());
		};
		if *starter != (method == Method::Starter) {
			return Err(RunError::Invalid("The starter uses its own encounter slot"));
		}
		let pokemon = pokemon.validated()?;
		let (caught, cause, sequence) = match self.encounters.remove(&id) {
			Some(Encounter::Caught { mut caught }) => {
				caught.correct_current(pokemon, method);
				(caught, String::new(), self.revision + 1)
			}
			Some(Encounter::Dead {
				mut caught,
				cause,
				sequence,
			}) => {
				caught.correct_current(pokemon, method);
				(caught, cause, sequence)
			}
			_ => (
				Catch {
					original: pokemon,
					method,
					trades: Vec::new(),
					evolutions: Vec::new(),
				},
				String::new(),
				self.revision + 1,
			),
		};
		let encounter = if state == EncounterState::Fainted {
			Encounter::Dead {
				caught,
				cause,
				sequence,
			}
		} else {
			Encounter::Caught { caught }
		};
		self.encounters.insert(id, encounter);
		Ok(())
	}

	pub fn duplicate_species(&self, game: &Game, editing: &str) -> BTreeSet<u16> {
		let mut duplicates: BTreeSet<_> = self
			.encounters
			.iter()
			.filter(|(id, _)| id.as_str() != editing)
			.filter_map(|(_, encounter)| match encounter {
				Encounter::Caught { caught } | Encounter::Dead { caught, .. } => Some(caught),
				Encounter::Missed => None,
			})
			.flat_map(|caught| {
				std::iter::once(&caught.original)
					.chain(&caught.trades)
					.chain(&caught.evolutions)
			})
			.filter_map(|pokemon| game.pokemon_id(&pokemon.species))
			.collect();
		for family in &game.evolution_families {
			if family.iter().any(|id| duplicates.contains(id)) {
				duplicates.extend(family);
			}
		}
		duplicates
	}

	pub fn starter<'a>(&self, game: &'a Game) -> Option<&'a str> {
		if game.starter_families.is_empty() {
			return None;
		}
		let entry = game
			.entries()
			.find(|entry| matches!(entry.detail, Detail::Encounter { starter: true, .. }))?;
		let caught = match self.encounters.get(&entry.id)? {
			Encounter::Caught { caught } | Encounter::Dead { caught, .. } => caught,
			Encounter::Missed => return None,
		};
		let key = species_key(&caught.original.species);
		game.starter_families
			.iter()
			.find_map(|(starter, evolutions)| {
				(species_key(starter) == key
					|| evolutions.iter().any(|species| species_key(species) == key))
				.then_some(starter.as_str())
			})
	}

	fn azalea_rival_win_is_bundled(&self) -> bool {
		!self.route_34_lock_separated && matches!(self.game_id.as_str(), "heartgold" | "soulsilver")
	}

	fn separate_azalea_rival_win(&mut self, game: &Game) {
		// Older runs recorded Silver's win by clearing the Route 34 lock.
		if self.azalea_rival_win_is_bundled() && game.containing_lock(AZALEA_RIVAL).is_none() {
			if self.lock_status(ROUTE_34_LOCK) == LockStatus::Cleared {
				self.defeated.insert(AZALEA_RIVAL.into());
			}
			self.route_34_lock_separated = true;
		}
	}

	fn emerald_story_battles(&self, id: &str) -> Option<&'static [&'static str]> {
		const MUSEUM: &[&str] = &["oceanic-museum-grunt-1", "oceanic-museum"];
		const SPACE_CENTER: &[&str] = &[
			"mossdeep-space-center-grunt-1",
			"mossdeep-space-center-grunt-2",
			"mossdeep-space-center-grunt-3",
			"mossdeep-space-center-grunt-4",
			"mossdeep-space-center-grunt-5",
			"mossdeep-space-center",
		];
		if self.game_id != "emerald" {
			return None;
		}
		match id {
			"oceanic-museum" => Some(MUSEUM),
			"mossdeep-space-center" => Some(SPACE_CENTER),
			_ => None,
		}
	}

	fn clear_emerald_story_battle_wins(&mut self, id: &str) {
		if let Some(battles) = self.emerald_story_battles(id) {
			for battle in battles {
				self.defeated.remove(*battle);
			}
		}
	}

	pub(crate) fn recorded_battle_win(&self, id: &str) -> bool {
		self.defeated.contains(id)
			|| (id == AZALEA_RIVAL
				&& self.azalea_rival_win_is_bundled()
				&& self.lock_status(ROUTE_34_LOCK) == LockStatus::Cleared)
	}

	pub fn battle_completed(&self, game: &Game, id: &str) -> bool {
		self.recorded_battle_win(id)
			|| game
				.containing_lock(id)
				.is_some_and(|lock| self.lock_status(lock) == LockStatus::Cleared)
	}

	pub fn next_milestone<'a>(&self, game: &'a Game) -> Option<&'a Entry> {
		let show_locks = self.view_options.show_area_locks;
		let mut next = None;
		for stage in &game.stages {
			if stage.kanto && !self.include_kanto_sequence {
				continue;
			}
			for entry in &stage.entries {
				let id = &entry.id;
				let (complete, visible) = match &entry.detail {
					Detail::Encounter { .. } | Detail::SideArea { .. } => continue,
					Detail::Battle { .. } => (
						self.battle_completed(game, id),
						!show_locks || game.containing_lock(id).is_none(),
					),
					Detail::AreaLock { .. } => match self.lock_status(id) {
						LockStatus::Active if show_locks => return Some(entry),
						LockStatus::Cleared => (true, show_locks),
						_ => (false, show_locks),
					},
				};
				if complete {
					next = None;
				} else if visible && next.is_none() {
					next = Some(entry);
				}
			}
		}
		next
	}

	pub fn summary(&self, game: &Game) -> Result<Summary> {
		self.check_game(game)?;
		let mut cap = None;
		let mut league_cap = None;
		let mut next_battle = None;
		let mut next_lock = None;
		let mut active_lock = None;
		let mut living = 0;
		let mut missed = 0;
		let mut recent_deaths = Vec::new();
		let mut badges = 0;
		let mut total_badges = 0;
		let starter = self.starter(game);
		for stage in &game.stages {
			if stage.kanto && !self.include_kanto_sequence {
				continue;
			}
			for entry in &stage.entries {
				match &entry.detail {
					Detail::Encounter { area, .. } => match self.encounters.get(&entry.id) {
						Some(Encounter::Caught { .. }) => living += 1,
						Some(Encounter::Missed) => missed += 1,
						Some(Encounter::Dead {
							caught,
							cause,
							sequence,
						}) => recent_deaths.push(Death {
							pokemon: caught.current().clone(),
							area: area.clone(),
							cause: cause.clone(),
							sequence: *sequence,
						}),
						None => {}
					},
					Detail::SideArea { .. } => {}
					Detail::AreaLock { .. } => match self.lock_status(&entry.id) {
						LockStatus::Pending => {
							next_lock.get_or_insert(entry.id.as_str());
						}
						LockStatus::Active => {
							active_lock.get_or_insert(entry.id.as_str());
						}
						LockStatus::Cleared => {}
					},
					Detail::Battle { .. } => {
						let battle = entry
							.battle_with_opponent(starter, self.opponent_choice.as_deref())
							.expect("battle entry");
						let kind = battle.kind;
						let defeated = self.battle_completed(game, &entry.id);
						let level = battle.team.iter().map(|mon| mon.level).max();
						if kind == BattleKind::Gym {
							total_badges += 1;
							badges += usize::from(defeated);
						}
						if !defeated {
							next_battle.get_or_insert(entry.id.as_str());
							if kind.supplies_cap()
								&& let Some(level) = level
								&& cap.is_none_or(|(lowest, _)| level < lowest)
							{
								cap = Some((level, battle.name));
							}
						}
						if kind == BattleKind::EliteFour
							&& let Some(level) = level
							&& league_cap.is_none_or(|(highest, _)| level > highest)
						{
							league_cap = Some((level, battle.name));
						}
					}
				}
			}
		}
		if !self.league_started
			&& let Some((level, name)) = league_cap
			&& cap.is_none_or(|(lowest, _)| level < lowest)
		{
			cap = Some((level, name));
		}
		recent_deaths.sort_by_key(|death| std::cmp::Reverse(death.sequence));
		let death_count = recent_deaths.len();
		recent_deaths.truncate(3);
		Ok(Summary {
			level_cap: cap.map(|(level, _)| level),
			cap_source: cap.map(|(_, source)| source.to_owned()),
			next_battle: next_battle.map(str::to_owned),
			next_lock: active_lock.or(next_lock).map(str::to_owned),
			captured: living + death_count,
			living,
			missed,
			death_count,
			recent_deaths,
			badges,
			total_badges,
		})
	}

	fn check_game(&self, game: &Game) -> Result<()> {
		if self.game_id == game.id {
			Ok(())
		} else {
			Err(RunError::WrongGame)
		}
	}

	fn entry<'a>(game: &'a Game, id: &str) -> Result<&'a Detail> {
		game.entry(id)
			.map(|entry| &entry.detail)
			.ok_or(RunError::UnknownEntry)
	}

	fn check_open(&self, id: &str) -> Result<()> {
		if self.encounters.contains_key(id) {
			return Err(RunError::Invalid(
				"This encounter has already been recorded",
			));
		}
		Ok(())
	}
}

fn limited(value: &str, max: usize) -> Result<String> {
	let value = value.trim();
	if value.chars().count() > max {
		return Err(RunError::Invalid("An input is longer than its limit"));
	}
	Ok(value.to_owned())
}

fn required(value: &str, max: usize) -> Result<String> {
	if value.trim().is_empty() {
		return Err(RunError::Invalid("A required field is empty"));
	}
	limited(value, max)
}
