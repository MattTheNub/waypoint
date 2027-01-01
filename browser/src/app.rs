use crate::{
	bridge,
	calculator::{battle_target, CalcDrafts, Calculator, LevelOverride},
	view,
};
use nuzlocke_core::sync::Change;
use nuzlocke_core::{
	import_save, species_key, Action, CalcSet, Detail, Encounter, EncounterState, Game, LockStatus,
	Method, Pokemon, Run, SaveChoice, SaveSnapshot, Summary, ViewOption,
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::{
	cell::RefCell,
	collections::{BTreeMap, VecDeque},
};

thread_local! {
	static APP: RefCell<App> = RefCell::new(App::default());
}

pub fn with_app(action: impl FnOnce(&mut App)) {
	APP.with(|app| action(&mut app.borrow_mut()));
}

#[derive(Deserialize)]
pub struct Event {
	command: String,
	pub value: String,
	fields: BTreeMap<String, String>,
}

impl Event {
	fn quick_action(&self) -> Option<Action> {
		let id = self.value.clone();
		Some(match self.command.as_str() {
			"restore_encounter" => Action::RestoreEncounter { id },
			"undo_evolution" => Action::UndoEvolution { id },
			"record_win" => Action::Defeat { id },
			"reopen_battle" => Action::ReopenBattle { id },
			"enter_league" => Action::StartLeague,
			"reopen_league" => Action::ReopenLeague,
			"toggle_kanto_sequence" => Action::ToggleKantoSequence,
			"choose_opponent" => Action::ChooseOpponent { name: id },
			"lock_start" => Action::SetLock {
				id,
				status: LockStatus::Active,
			},
			"lock_clear" => Action::SetLock {
				id,
				status: LockStatus::Cleared,
			},
			"reopen_lock" => Action::ReopenLock { id },
			"toggle_view_option" => Action::ToggleViewOption {
				option: match id.as_str() {
					"area_locks" => ViewOption::AreaLocks,
					"optional_areas" => ViewOption::OptionalAreas,
					"team_caps" => ViewOption::TeamCaps,
					"trainer_teams" => ViewOption::TrainerTeams,
					_ => return None,
				},
			},
			_ => return None,
		})
	}

	pub fn field(&self, name: &str) -> &str {
		self.fields.get(name).map_or("", String::as_str)
	}

	fn pokemon(&self) -> Pokemon {
		Pokemon {
			species: self.field("species").into(),
			nickname: self.field("nickname").into(),
		}
	}

	fn method(&self) -> Method {
		match self.field("method") {
			"starter" => Method::Starter,
			"static" => Method::Static,
			"gift" => Method::Gift,
			"hatched" => Method::Hatched,
			_ => Method::Wild,
		}
	}
}

#[derive(Deserialize)]
pub struct Snapshot {
	pub id: u64,
	pub run: Run,
	pub summary: Summary,
}

#[derive(Deserialize)]
pub struct RunLabel {
	pub id: u64,
	pub game_id: String,
}

#[derive(Deserialize)]
pub struct GameLabel {
	pub id: String,
	pub name: String,
}

#[derive(Deserialize)]
pub struct Overview {
	pub game: String,
	pub summary: Summary,
	pub next_battle_name: Option<String>,
	pub active_lock_name: Option<String>,
}

enum Request {
	SaveImport,
	Runs(Option<u64>),
	Games(Option<u64>),
	Run,
	Game,
	Save,
	QuickAction,
	Edit {
		id: String,
		version: String,
		advance: bool,
	},
	NewRun,
	DeleteRun,
	Refresh,
	Overlay,
}

struct EncounterEdit {
	action: Action,
	version: String,
	advance: bool,
}

#[derive(Default, PartialEq, Eq)]
pub enum View {
	#[default]
	Tracker,
	Box,
	Planner,
	Dex,
}

impl View {
	fn from_name(name: &str) -> Self {
		match name {
			"box" => Self::Box,
			"planner" => Self::Planner,
			"dex" => Self::Dex,
			_ => Self::Tracker,
		}
	}

	fn hash(&self) -> &'static str {
		match self {
			Self::Tracker => "",
			Self::Box => "#box",
			Self::Planner => "#planner",
			Self::Dex => "#dex",
		}
	}
}

pub struct PickerChoice {
	pub name: String,
	pub label: Option<String>,
	pub group: &'static str,
	pub value: String,
	pub fainted: bool,
}

struct Picker {
	entry: String,
	choices: Vec<PickerChoice>,
	active: Option<usize>,
}

impl Picker {
	fn new(game: &Game, id: &str, query: &str) -> Option<Self> {
		let Detail::Encounter { suggestions, .. } = &game.entry(id)?.detail else {
			return None;
		};
		let query = species_key(query);
		let mut choices: Vec<_> = suggestions
			.iter()
			.filter(|name| species_key(name).contains(&query))
			.map(|name| PickerChoice {
				name: name.clone(),
				label: None,
				group: "This location",
				value: name.clone(),
				fainted: false,
			})
			.collect();
		if !query.is_empty() {
			let mut extra: Vec<_> = game
				.pokedex
				.keys()
				.filter_map(|name| {
					let key = species_key(name);
					(key.contains(&query) && !suggestions.contains(name))
						.then(|| (usize::from(!key.starts_with(&query)), name))
				})
				.collect();
			extra.sort_unstable();
			choices.extend(
				extra
					.into_iter()
					.take(18usize.saturating_sub(choices.len()))
					.map(|(_, name)| PickerChoice {
						name: name.clone(),
						label: None,
						group: "Other Pokémon",
						value: name.clone(),
						fainted: false,
					}),
			);
		}
		Some(Self {
			entry: id.into(),
			choices,
			active: None,
		})
	}
}

#[derive(Default)]
pub struct App {
	pub runs: Vec<RunLabel>,
	pub games: Vec<GameLabel>,
	pub game: Option<Game>,
	pub snapshot: Option<Snapshot>,
	pub view: View,
	pub dex_species: String,
	pub dex_move: String,
	pub dex_return_calc: Option<String>,
	picker: Option<Picker>,
	calculator: Option<Calculator>,
	suspended_calc: Option<(String, Calculator)>,
	calc_target: String,
	url_calc: Option<String>,
	calc_drafts: CalcDrafts,
	player_sets: Vec<CalcSet>,
	pending_save: Option<(u64, u64, SaveSnapshot)>,
	save_bytes: Option<Vec<u8>>,
	calc_level_override: LevelOverride,
	queued_edits: BTreeMap<String, EncounterEdit>,
	queued_actions: VecDeque<Action>,
	evolve_entry: Option<(String, String)>,
	jump_requested: bool,
	switch_to: Option<u64>,
	overlay_id: Option<u64>,
	overlay: Option<Overview>,
	pending: Option<(u32, Request)>,
	token: u32,
}

impl App {
	pub fn event(&mut self, event: Event) {
		if self.snapshot.is_some()
			&& let Some(action) = event.quick_action()
		{
			if self.is_switching() {
				bridge::toast("Wait for the run to finish loading.");
				return;
			}
			self.queued_actions.push_back(action);
			self.continue_work();
			return;
		}
		let value = event.value.as_str();
		match event.command.as_str() {
			"location" => self.location(value),
			"calc_drafts_load" => {
				if self
					.snapshot
					.as_ref()
					.is_some_and(|snapshot| value.parse::<u64>().ok() == Some(snapshot.id))
					&& self.calculator.is_none()
					&& let Some(drafts) = CalcDrafts::decode(event.field("toml"))
				{
					self.calc_drafts = drafts;
				}
			}
			"poll" => self.poll(),
			"sync_refresh"
				if self.overlay_id.is_none()
					&& self.pending.is_none()
					&& self.queued_actions.is_empty()
					&& self.queued_edits.is_empty() =>
			{
				let selected = self.snapshot.as_ref().map(|snapshot| snapshot.id);
				self.request(Request::Runs(selected), "/api/runs", None);
			}
			"copied" => bridge::toast("Team copied in Showdown import format."),
			"copy_failed" => bridge::toast("Clipboard access is unavailable in this browser."),
			"close" => {
				self.pending_save = None;
				self.save_bytes = None;
				let closing_calc = self.calculator.is_some();
				if let Some(calc) = self.calculator.take() {
					self.calc_drafts = calc.into_drafts();
				}
				self.persist_calc_drafts();
				self.picker = None;
				self.dex_return_calc = None;
				if closing_calc {
					self.url_calc = None;
					if let Some(snapshot) = &self.snapshot {
						bridge::close_calc_history(&format!(
							"/?run={}{}",
							snapshot.id,
							self.view.hash()
						));
					}
				}
				bridge::show_modal("");
			}
			"new" if !self.games.is_empty() => {
				let preferred = self.game.as_ref().map(|game| game.id.as_str());
				bridge::show_modal(&view::new_run_dialog(&self.games, preferred));
			}
			"submit_new" => {
				if self.pending.is_some() {
					bridge::show_form_error("Wait for the current request to finish.");
				} else {
					let data = json!({"game_id": event.field("game_id"), "view_options": {
						"show_area_locks": event.field("show_area_locks") == "on",
						"show_optional_areas": event.field("show_optional_areas") == "on",
						"show_team_caps": event.field("show_team_caps") == "on",
						"show_trainer_teams": event.field("show_trainer_teams") == "on"
					}});
					self.request(Request::NewRun, "/api/runs", Some(&data.to_string()));
				}
			}
			_ if self.snapshot.is_none() || self.game.is_none() => {}
			"calc" => self.open_calc(value, true),
			"calc_data" => {
				if self.calculator.is_some()
					&& self
						.game
						.as_ref()
						.is_some_and(|game| game.pokemon(value).is_some())
				{
					if let Some(calc) = self.calculator.take() {
						self.calc_drafts = calc.drafts_snapshot();
						self.suspended_calc = Some((self.calc_target.clone(), calc));
					}
					self.persist_calc_drafts();
					self.dex_species = value.into();
					self.dex_return_calc = Some(self.calc_target.clone());
					self.url_calc = None;
					self.view = View::Dex;
					self.update_url(false);
					bridge::show_modal("");
					self.render();
				}
			}
			"dex_return_calc" if self.dex_return_calc.is_some() => bridge::history_back(),
			"calc_reset" => {
				if let (Some(calc), Some(game)) = (&mut self.calculator, &self.game) {
					calc.reset_sets(game, &self.player_sets);
					bridge::show_modal(&calc.html(game, &self.player_sets));
				}
				self.persist_calc_drafts();
			}
			"save_review_open" => {
				if let Some(calc) = self.calculator.take() {
					self.calc_drafts = calc.into_drafts();
				}
				self.persist_calc_drafts();
				bridge::show_modal(&view::save_import_dialog());
			}
			"submit_save_import" | "save_sets_only" => self.confirm_save(&event),
			"stop_save_sync" => {
				self.queued_actions.push_back(Action::StopSaveSync);
				self.continue_work();
			}
			"resume_save_sync" => {
				if self
					.snapshot
					.as_ref()
					.is_some_and(|snapshot| snapshot.run.imported_sync_paused(value))
				{
					self.queued_actions
						.push_back(Action::ResumeSaveSync { id: value.into() });
					self.continue_work();
				}
			}
			"calc_update" => self.update_calc(&event),
			"picker_filter" => {
				self.start_picker(value, event.field("query"));
				self.show_picker();
			}
			"picker_prev" | "picker_next" => {
				if self
					.picker
					.as_ref()
					.is_none_or(|picker| picker.entry != value)
				{
					self.start_picker(value, event.field("query"));
				}
				if let Some(picker) = &mut self.picker
					&& !picker.choices.is_empty()
				{
					let last = picker.choices.len() - 1;
					picker.active = Some(if event.command == "picker_prev" {
						picker.active.map_or(last, |index| index.saturating_sub(1))
					} else {
						picker.active.map_or(0, |index| (index + 1).min(last))
					});
				}
				self.show_picker();
			}
			"picker_choose" => self.choose_picker_option(value, event.field("index").parse().ok()),
			"picker_close" => self.close_picker(value),
			"mode" => {
				let view = View::from_name(value);
				if self.view != view {
					self.dex_return_calc = None;
					self.url_calc = None;
					self.view = view;
					self.update_url(false);
					self.render();
					bridge::focus_on("page-title");
				}
			}
			"dex_species" => {
				if self
					.game
					.as_ref()
					.is_some_and(|game| game.pokemon(value).is_some())
				{
					self.dex_species = value.into();
					if self.view != View::Dex {
						self.view = View::Dex;
						self.update_url(false);
					}
					self.render();
					bridge::focus_on("dex-profile");
				}
			}
			"dex_move" => {
				let resolved = self.game.as_ref().and_then(|game| {
					game.moves
						.keys()
						.find(|name| name.eq_ignore_ascii_case(value))
				});
				if value.is_empty() || resolved.is_some() {
					self.dex_move = resolved.cloned().unwrap_or_default();
					self.render();
				}
			}
			"edit_box" if self.view == View::Box => {
				if self
					.snapshot
					.as_ref()
					.is_some_and(|snapshot| snapshot.run.encounters.contains_key(value))
				{
					self.view = View::Tracker;
					self.update_url(false);
					self.render();
					bridge::focus_on(&format!("encounter-{value}"));
				}
			}
			"edit_encounter" => self.queue_edit(event),
			"evolve" if !self.is_switching() => {
				if let Some(snapshot) = &self.snapshot
					&& let Some(Encounter::Caught { caught }) = snapshot.run.encounters.get(value)
				{
					self.evolve_entry = Some((event.value, caught.current().species.clone()));
					self.continue_work();
				}
			}
			"jump_stage" => {
				if let Ok(index) = value.parse::<usize>() {
					bridge::focus_on(&format!("stage-{index}"));
				}
			}
			"jump_next" if !self.is_switching() => {
				if matches!(self.view, View::Box | View::Dex) {
					self.view = View::Tracker;
					self.update_url(false);
					self.render();
				}
				self.jump_requested = true;
				self.continue_work();
			}
			"copy" => {
				if let (Some(game), Some(snapshot)) = (&self.game, &self.snapshot)
					&& let Some(battle) = game.entry(value).and_then(|entry| {
						entry.battle_with_opponent(
							snapshot.run.starter(game),
							snapshot.run.opponent_choice.as_deref(),
						)
					}) {
					bridge::copy(&view::calc_team(battle.team));
				}
			}
			"choose_run" => {
				if let Ok(id) = value.parse() {
					self.switch_to = Some(id);
					self.continue_work();
				}
			}
			_ if self.pending.is_some() => {
				bridge::show_form_error("Wait for the current request to finish.");
			}
			"submit_delete_run" => {
				if let Some(snapshot) = &self.snapshot
					&& value.parse::<u64>().ok() == Some(snapshot.id)
					&& let Ok(revision) = event.field("revision").parse::<u64>()
				{
					let body = json!({"revision": revision});
					self.request(
						Request::DeleteRun,
						&format!("/api/runs/{}/delete", snapshot.id),
						Some(&body.to_string()),
					);
				} else {
					bridge::show_form_error(
						"Open the confirmation again from the run you want to delete.",
					);
				}
			}
			command if command.starts_with("submit_") => self.submit(command, &event),
			command => {
				if let (Some(snapshot), Some(game)) = (&self.snapshot, &self.game)
					&& let Some(html) = view::dialog(command, value, snapshot, game)
				{
					bridge::show_modal(&html);
				}
			}
		}
	}

	fn open_calc(&mut self, value: &str, push_history: bool) {
		if let (Some(snapshot), Some(game)) = (&self.snapshot, &self.game) {
			self.player_sets = snapshot.run.calculator_sets(game);
		}
		let (Some(game), Some(snapshot)) = (&self.game, &self.snapshot) else {
			return;
		};
		let starter = snapshot.run.starter(game);
		let (name, opponents, doubles) = if value.is_empty() {
			(game.name.as_str(), &[][..], false)
		} else if let Some(plan) = battle_target(
			game,
			value,
			starter,
			snapshot.run.opponent_choice.as_deref(),
		) {
			plan
		} else {
			return;
		};
		let imported = self.player_sets.as_slice();
		self.picker = None;
		self.calc_target = value.into();
		self.url_calc = Some(value.into());
		if let Some(calc) = self.calculator.take() {
			self.calc_drafts = calc.into_drafts();
		}
		let resumed = self.suspended_calc.take().and_then(|(target, calc)| {
			(target == value && calc.game_id == game.id).then_some(calc)
		});
		self.calculator = resumed.or_else(|| {
			Calculator::new(
				game,
				name,
				opponents,
				starter,
				doubles,
				snapshot.summary.level_cap.unwrap_or(50),
				self.calc_level_override,
				imported,
				std::mem::take(&mut self.calc_drafts),
			)
		});
		if let Some(calc) = &self.calculator {
			bridge::show_modal(&calc.html(game, imported));
		}
		if push_history {
			self.update_url(false);
		}
	}

	fn update_calc(&mut self, event: &Event) {
		let (Some(game), Some(calc)) = (&self.game, &mut self.calculator) else {
			return;
		};
		if calc.game_id != game.id {
			return;
		}
		let imported = self.player_sets.as_slice();
		let rerender = calc.update(game, imported, event);
		self.calc_level_override = calc.level_override;
		if rerender {
			self.picker = None;
			bridge::show_modal(&calc.html(game, imported));
		} else {
			bridge::show_calc_output(&calc.result(game), false);
		}
		self.persist_calc_drafts();
	}

	fn persist_calc_drafts(&self) {
		if let Some(snapshot) = &self.snapshot {
			let drafts = self
				.calculator
				.as_ref()
				.map_or_else(|| self.calc_drafts.clone(), Calculator::drafts_snapshot);
			bridge::store_calc_drafts(snapshot.id, &drafts.encode());
		}
	}

	pub fn import_save(&mut self, bytes: &[u8]) {
		if bytes.len() > nuzlocke_core::MAX_SAVE_BYTES {
			bridge::show_calc_output("Choose a battery save (.sav or .dsv).", true);
			return;
		}
		self.save_bytes = Some(bytes.to_vec());
		self.continue_work();
	}

	fn review_import(&mut self, bytes: &[u8]) {
		let (Some(game), Some(snapshot)) = (&self.game, &self.snapshot) else {
			return;
		};
		match import_save(game, bytes) {
			Ok(save) => match snapshot.run.review_save(game, &save) {
				Ok(review) => {
					if review.proposals.is_empty() {
						let sync_tracker = self.calculator.is_none()
							|| snapshot
								.run
								.save_import
								.as_ref()
								.is_some_and(|old| old.enabled);
						let action = Action::ReviewSave {
							snapshot: save,
							choices: Vec::new(),
							sync_tracker,
						};
						let data = update_data(action, &snapshot.run);
						self.request(
							Request::SaveImport,
							&format!("/api/runs/{}", snapshot.id),
							Some(&data.to_string()),
						);
						return;
					}
					self.picker = None;
					bridge::show_modal(&view::save_review_dialog(
						game,
						&snapshot.run,
						&save,
						&review,
					));
					self.pending_save = Some((snapshot.id, snapshot.run.revision, save));
				}
				Err(error) => bridge::show_calc_output(&error.to_string(), true),
			},
			Err(error) => bridge::show_calc_output(&error.to_string(), true),
		}
	}

	fn confirm_save(&mut self, event: &Event) {
		if self.pending.is_some()
			|| !self.queued_edits.is_empty()
			|| !self.queued_actions.is_empty()
		{
			bridge::show_form_error("Wait for your pending edits to finish, then review again.");
			return;
		}
		let (Some((run_id, revision, save)), Some(snapshot)) = (&self.pending_save, &self.snapshot)
		else {
			return;
		};
		if *run_id != snapshot.id || *revision != snapshot.run.revision {
			bridge::show_form_error("The run changed. Close this review and check the save again.");
			return;
		}
		let choices = event
			.fields
			.iter()
			.filter_map(|(key, value)| {
				let key = key.strip_prefix("save:")?;
				(value == "on").then(|| SaveChoice {
					key: key.into(),
					entry: event
						.fields
						.get(&format!("entry:{key}"))
						.filter(|s| !s.is_empty())
						.cloned(),
				})
			})
			.collect();
		let action = Action::ReviewSave {
			snapshot: save.clone(),
			choices,
			sync_tracker: event.field("mode") != "sets_only",
		};
		let data = update_data(action, &snapshot.run);
		self.request(
			Request::SaveImport,
			&format!("/api/runs/{}", snapshot.id),
			Some(&data.to_string()),
		);
	}

	fn queue_edit(&mut self, event: Event) {
		if self.is_switching() {
			let data = json!({
				"id": event.value, "version": event.field("version"),
				"message": "Wait for the run to finish loading.",
			});
			bridge::encounter_error(&data.to_string());
			return;
		}
		let id = event.value.clone();
		let pokemon = event.pokemon();
		let state = match event.field("state") {
			"missed" => EncounterState::Missed,
			"fainted" => EncounterState::Fainted,
			"open" => EncounterState::Open,
			_ => EncounterState::Alive,
		};
		let edit = EncounterEdit {
			action: Action::EditEncounter {
				id: id.clone(),
				pokemon: (!pokemon.species.trim().is_empty()).then_some(pokemon),
				method: event.method(),
				state,
			},
			version: event.field("version").into(),
			advance: event.field("advance") == "true",
		};
		self.queued_edits.insert(id, edit);
		self.continue_work();
	}

	fn is_switching(&self) -> bool {
		self.pending.as_ref().is_some_and(|(_, request)| {
			matches!(
				request,
				Request::Run | Request::NewRun | Request::Game | Request::DeleteRun
			)
		})
	}

	fn continue_work(&mut self) {
		if self.pending.is_some() {
			return;
		}
		if let Some(snapshot) = &self.snapshot
			&& let Some((id, edit)) = self.queued_edits.pop_first()
		{
			let data = update_data(edit.action, &snapshot.run);
			self.request(
				Request::Edit {
					id,
					version: edit.version,
					advance: edit.advance,
				},
				&format!("/api/runs/{}", snapshot.id),
				Some(&data.to_string()),
			);
		} else if let Some(snapshot) = &self.snapshot
			&& let Some(action) = self.queued_actions.pop_front()
		{
			let data = update_data(action, &snapshot.run);
			self.request(
				Request::QuickAction,
				&format!("/api/runs/{}", snapshot.id),
				Some(&data.to_string()),
			);
		} else if let Some(bytes) = self.save_bytes.take() {
			self.review_import(&bytes);
		} else if let Some(id) = self.switch_to.take() {
			self.evolve_entry = None;
			self.jump_requested = false;
			self.fetch_run(id);
		} else if let Some((id, species)) = self.evolve_entry.take() {
			self.start_evolution(id, &species);
		} else if std::mem::take(&mut self.jump_requested) {
			self.jump_to_next();
		}
	}

	fn jump_to_next(&self) {
		let (Some(snapshot), Some(game)) = (&self.snapshot, &self.game) else {
			return;
		};
		let prefix = match self.view {
			View::Tracker => "inline",
			View::Planner => "plan",
			View::Box | View::Dex => return,
		};
		let Some(entry) = snapshot.run.next_milestone(game) else {
			bridge::toast("No upcoming battles or area locks.");
			return;
		};
		bridge::focus_on(&format!("{prefix}-{}", entry.id));
	}

	fn start_evolution(&mut self, id: String, from: &str) {
		if let (Some(snapshot), Some(game)) = (&self.snapshot, &self.game)
			&& let Some(Encounter::Caught { caught }) = snapshot.run.encounters.get(&id)
			&& caught.current().species == from
		{
			match caught.evolution_options(game) {
				[species] => {
					self.queued_actions.push_back(Action::Evolve {
						id,
						species: species.clone(),
					});
					self.continue_work();
				}
				[] => {}
				options => {
					bridge::show_modal(&view::evolution_dialog(
						&id,
						caught.current(),
						options,
						game,
					));
				}
			}
		}
	}

	fn start_picker(&mut self, id: &str, query: &str) {
		self.picker = self.game.as_ref().and_then(|game| {
			if let Some(side) = id.strip_prefix("calc:") {
				let calc = self
					.calculator
					.as_ref()
					.filter(|calc| calc.game_id == game.id)?;
				let imported = self.player_sets.as_slice();
				Some(Picker {
					entry: id.into(),
					choices: calc.set_choices(game, side, imported, query),
					active: None,
				})
			} else {
				Picker::new(game, id, query)
			}
		});
	}

	fn show_picker(&self) {
		if let (Some(game), Some(picker)) = (&self.game, &self.picker) {
			let options = if picker.entry.starts_with("calc:") && picker.choices.is_empty() {
				r#"<li class="picker-heading" role="presentation">No matching sets</li>"#.into()
			} else {
				let duplicates = self
					.snapshot
					.as_ref()
					.filter(|_| !picker.entry.starts_with("calc:"))
					.map(|snapshot| snapshot.run.duplicate_species(game, &picker.entry))
					.unwrap_or_default();
				view::picker_options(
					&picker.entry,
					&picker.choices,
					picker.active,
					game,
					&duplicates,
				)
			};
			bridge::show_picker(&picker.entry, &options, picker.active);
		}
	}

	fn close_picker(&mut self, id: &str) {
		if self
			.picker
			.as_ref()
			.is_some_and(|picker| picker.entry == id)
		{
			self.picker = None;
			bridge::show_picker(id, "", None);
		}
	}

	fn choose_picker_option(&mut self, id: &str, index: Option<usize>) {
		let choice = self
			.picker
			.as_ref()
			.filter(|picker| picker.entry == id)
			.and_then(|picker| {
				index
					.or(picker.active)
					.and_then(|index| picker.choices.get(index))
			});
		if let Some(choice) = choice {
			bridge::choose_species(id, &choice.value);
			self.close_picker(id);
		}
	}

	fn location(&mut self, url: &str) {
		if let Some(id) = url
			.strip_prefix("/overlay/")
			.and_then(|value| value.split(['?', '#']).next())
		{
			unsafe { bridge::overlay_style() };
			self.overlay_id = id.parse().ok();
			if self.overlay_id.is_some() {
				self.poll();
			} else {
				self.render_overlay(Some("Run not found"));
			}
			return;
		}
		self.view = View::from_name(url.split_once('#').map_or("", |(_, hash)| hash));
		let requested_calc = query_value(url, "calc");
		if self.url_calc != requested_calc {
			if let Some(calc) = self.calculator.take() {
				self.calc_drafts = calc.drafts_snapshot();
				self.suspended_calc = Some((self.calc_target.clone(), calc));
				self.persist_calc_drafts();
				bridge::show_modal("");
			}
		}
		self.url_calc = requested_calc;
		self.dex_return_calc = query_value(url, "from_calc");
		let run_id = url
			.split('#')
			.next()
			.and_then(|path| path.split_once('?'))
			.and_then(|(_, query)| query.split('&').find_map(|pair| pair.strip_prefix("run=")))
			.and_then(|id| id.parse().ok());

		if self.pending.is_some() {
			if run_id.is_some_and(|id| {
				self.snapshot
					.as_ref()
					.is_some_and(|snapshot| snapshot.id != id)
			}) {
				self.switch_to = run_id;
			}
			return;
		}
		if self.snapshot.is_none() {
			self.request(Request::Runs(run_id), "/api/runs", None);
		} else if let Some(id) = run_id.filter(|id| {
			self.snapshot
				.as_ref()
				.is_some_and(|snapshot| snapshot.id != *id)
		}) {
			self.fetch_run(id);
		} else {
			self.render();
		}
	}

	fn submit(&mut self, command: &str, event: &Event) {
		let id = event.value.clone();
		let action = match command {
			"submit_trade" => Action::Trade {
				id,
				pokemon: event.pokemon(),
			},
			"submit_evolution" => Action::Evolve {
				id,
				species: event.field("species").into(),
			},
			"submit_death" => Action::Death {
				id,
				cause: event.field("cause").into(),
			},
			_ => return,
		};
		let Some(snapshot) = &self.snapshot else {
			return;
		};
		let data = update_data(action, &snapshot.run);
		self.request(
			Request::Save,
			&format!("/api/runs/{}", snapshot.id),
			Some(&data.to_string()),
		);
	}

	fn request(&mut self, kind: Request, url: &str, body: Option<&str>) {
		self.token = self.token.wrapping_add(1);
		self.pending = Some((self.token, kind));
		bridge::send(self.token, url, body);
	}

	fn fetch_run(&mut self, id: u64) {
		self.request(Request::Run, &format!("/api/runs/{id}"), None);
	}

	fn poll(&mut self) {
		if let Some(id) = self.overlay_id
			&& self.pending.is_none()
		{
			self.request(Request::Overlay, &format!("/api/runs/{id}/overview"), None);
		}
	}

	pub fn receive(&mut self, token: u32, status: u16, bytes: &[u8]) {
		if self
			.pending
			.as_ref()
			.is_none_or(|(expected, _)| *expected != token)
		{
			return;
		}
		let Some((_, kind)) = self.pending.take() else {
			return;
		};
		if !(200..300).contains(&status) {
			self.request_failed(&kind, status, bytes);
			self.continue_work();
			return;
		}
		match kind {
			Request::Runs(id) => {
				if let Some(runs) = self.parse(&kind, bytes) {
					self.runs = runs;
					self.request(Request::Games(id), "/api/games", None);
				}
			}
			Request::Games(id) => {
				if let Some(games) = self.parse(&kind, bytes) {
					self.games = games;
					self.open_available_run(id);
				}
			}
			Request::DeleteRun => {
				if let Some(runs) = self.parse(&kind, bytes) {
					self.runs = runs;
					self.clear_current_run();
					bridge::show_modal("");
					bridge::toast("Run deleted.");
					self.open_available_run(None);
				}
			}
			Request::Edit {
				ref id,
				ref version,
				advance,
			} => {
				if let Some(snapshot) = self.parse::<Snapshot>(&kind, bytes) {
					let starter_changed = self.game.as_ref().is_some_and(|game| {
						snapshot.run.starter(game)
							!= self
								.snapshot
								.as_ref()
								.and_then(|previous| previous.run.starter(game))
					});
					self.snapshot = Some(snapshot);
					if let (Some(snapshot), Some(game)) = (&self.snapshot, &self.game) {
						let mut data =
							view::encounter_patch(id, version, snapshot, game, false, advance);
						if starter_changed && self.view == View::Tracker {
							data["milestones"] =
								json!(view::starter_previews(snapshot, game, false));
						}
						if bridge::update_encounter(&data.to_string()) {
							self.focus_next_encounter(id);
						}
					}
					if self.view != View::Tracker {
						self.render();
					} else if self
						.picker
						.as_ref()
						.is_some_and(|picker| !picker.entry.starts_with("calc:"))
					{
						self.show_picker();
					}
				}
			}
			Request::SaveImport
			| Request::Run
			| Request::NewRun
			| Request::Save
			| Request::Refresh
			| Request::QuickAction => {
				if let Some(snapshot) = self.parse::<Snapshot>(&kind, bytes) {
					if !self.runs.iter().any(|label| label.id == snapshot.id) {
						self.runs.push(RunLabel {
							id: snapshot.id,
							game_id: snapshot.run.game_id.clone(),
						});
					}
					let different_run = self
						.snapshot
						.as_ref()
						.is_none_or(|previous| previous.id != snapshot.id);
					let catalog = snapshot.run.game_id.clone();
					self.snapshot = Some(snapshot);
					if matches!(kind, Request::SaveImport) {
						self.pending_save = None;
						self.player_sets = self
							.snapshot
							.as_ref()
							.zip(self.game.as_ref())
							.map_or_else(Vec::new, |(snapshot, game)| {
								snapshot.run.calculator_sets(game)
							});
						if let (Some(calc), Some(game)) = (&mut self.calculator, &self.game) {
							if let Some(set) = self.player_sets.first() {
								calc.select_import(game, set);
							}
							bridge::show_modal(&calc.html(game, &self.player_sets));
						} else {
							bridge::show_modal("");
						}
						bridge::toast("Save import applied.");
					}

					if matches!(kind, Request::Save | Request::NewRun) {
						bridge::show_modal("");
						bridge::toast(if matches!(kind, Request::NewRun) {
							"Run created."
						} else {
							"Progress saved."
						});
					}
					if different_run {
						self.update_url(true);
					}
					if self.game.as_ref().is_some_and(|game| game.id == catalog) {
						self.render();
					} else {
						self.game = None;
						self.request(
							Request::Game,
							&format!("/api/games/{}", url_component(&catalog)),
							None,
						);
					}
				}
			}
			Request::Game => {
				if let Some(game) = self.parse(&kind, bytes) {
					self.game = Some(game);
					self.render();
				}
			}
			Request::Overlay => {
				if let Some(overview) = self.parse(&kind, bytes) {
					self.overlay = Some(overview);
					self.render_overlay(None);
					unsafe { bridge::poll_after(2500) };
				}
			}
		}
		self.continue_work();
	}

	fn parse<T: DeserializeOwned>(&mut self, kind: &Request, bytes: &[u8]) -> Option<T> {
		match serde_json::from_slice(bytes) {
			Ok(value) => Some(value),
			Err(_) => {
				self.request_failed(kind, 502, &[]);
				None
			}
		}
	}

	fn request_failed(&mut self, kind: &Request, status: u16, body: &[u8]) {
		let response = serde_json::from_slice::<Value>(body).ok();
		let message = response
			.as_ref()
			.and_then(|data| data.get("error"))
			.and_then(Value::as_str)
			.unwrap_or(if status == 0 {
				"Connection to Waypoint lost."
			} else {
				"Waypoint could not load the requested data."
			});
		match kind {
			Request::Overlay => {
				self.render_overlay(Some(message));
				if status != 404 {
					unsafe { bridge::poll_after(2500) };
				}
			}
			Request::Edit { id, version, .. } => {
				let data = json!({"id": id, "version": version, "message": message});
				bridge::encounter_error(&data.to_string());
				if status == 409
					&& let Some(snapshot) = &self.snapshot
				{
					if let Some(queued) = self.queued_edits.remove(id) {
						let data = json!({"id": id, "version": queued.version, "message": message});
						bridge::encounter_error(&data.to_string());
					}
					bridge::toast(message);
					self.request(
						Request::Refresh,
						&format!("/api/runs/{}", snapshot.id),
						None,
					);
				}
			}
			Request::Run | Request::Refresh | Request::DeleteRun if status == 404 => {
				self.clear_current_run();
				bridge::show_modal("");
				self.request(Request::Runs(None), "/api/runs", None);
			}
			Request::SaveImport | Request::Save | Request::NewRun | Request::DeleteRun => {
				bridge::show_form_error(message);
				if status == 409
					&& let Some(snapshot) = &self.snapshot
				{
					bridge::toast(message);
					self.request(
						Request::Refresh,
						&format!("/api/runs/{}", snapshot.id),
						None,
					);
				}
			}
			Request::QuickAction => {
				bridge::toast(message);
				if status == 409
					&& let Some(snapshot) = &self.snapshot
				{
					self.request(
						Request::Refresh,
						&format!("/api/runs/{}", snapshot.id),
						None,
					);
				}
			}
			Request::Run | Request::Refresh if self.snapshot.is_some() => {
				bridge::toast(message);
				self.render();
			}
			_ => bridge::show(&view::loading_error(message)),
		}
	}

	fn focus_next_encounter(&self, id: &str) {
		if self.view != View::Tracker {
			return;
		}
		let (Some(game), Some(snapshot)) = (&self.game, &self.snapshot) else {
			return;
		};
		if let Some(entry) = game
			.entries()
			.skip_while(|entry| entry.id != id)
			.skip(1)
			.find(|entry| {
				matches!(entry.detail, Detail::Encounter { .. })
					&& !snapshot.run.encounters.contains_key(&entry.id)
			}) {
			bridge::focus_on(&format!("encounter-{}", entry.id));
		}
	}

	fn update_url(&self, replace: bool) {
		if let Some(snapshot) = &self.snapshot {
			let calc = self.url_calc.as_ref().map_or_else(String::new, |target| {
				format!("&calc={}", url_component(target))
			});
			let from_calc = self
				.dex_return_calc
				.as_ref()
				.filter(|_| self.view == View::Dex)
				.map_or_else(String::new, |target| {
					format!("&from_calc={}", url_component(target))
				});
			bridge::set_location(
				&format!("/?run={}{calc}{from_calc}{}", snapshot.id, self.view.hash()),
				replace,
			);
		}
	}

	fn clear_current_run(&mut self) {
		self.pending_save = None;
		self.save_bytes = None;
		self.player_sets.clear();
		self.snapshot = None;
		self.picker = None;
		self.calculator = None;
		self.suspended_calc = None;
		self.calc_drafts = CalcDrafts::default();
		self.dex_species.clear();
		self.dex_move.clear();
		self.dex_return_calc = None;
		self.calc_target.clear();
		self.url_calc = None;
		self.queued_edits.clear();
		self.queued_actions.clear();
		self.evolve_entry = None;
		self.jump_requested = false;
		self.switch_to = None;
	}

	fn open_available_run(&mut self, preferred: Option<u64>) {
		if let Some(id) = preferred
			.filter(|id| self.runs.iter().any(|run| run.id == *id))
			.or_else(|| self.runs.last().map(|run| run.id))
		{
			self.fetch_run(id);
		} else {
			self.view = View::Tracker;
			bridge::set_location("/", true);
			bridge::show(&view::empty_runs());
		}
	}

	fn render(&mut self) {
		if let (Some(snapshot), Some(game)) = (&self.snapshot, &self.game) {
			self.picker = None;
			bridge::show(&view::page(self, snapshot, game));
		}
		if let Some(target) = self.url_calc.clone()
			&& self.calculator.is_none()
		{
			self.open_calc(&target, false);
		}
	}

	fn render_overlay(&self, error: Option<&str>) {
		bridge::show(&view::overlay(self.overlay.as_ref(), error));
	}
}

fn update_data(action: Action, run: &Run) -> Value {
	let mut data = json!(action);
	data["revision"] = json!(run.revision);
	data["base_value"] = Change::Update { action }.value(Some(run));
	data
}

pub fn url_component(value: &str) -> String {
	use std::fmt::Write;
	let mut escaped = String::new();
	for byte in value.bytes() {
		if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
			escaped.push(byte as char);
		} else {
			let _ = write!(escaped, "%{byte:02X}");
		}
	}
	escaped
}

fn query_value(url: &str, key: &str) -> Option<String> {
	let query = url.split('#').next()?.split_once('?')?.1;
	let encoded = query
		.split('&')
		.filter_map(|pair| pair.split_once('='))
		.find_map(|(name, value)| (name == key).then_some(value))?;
	let bytes = encoded.as_bytes();
	let mut decoded = Vec::with_capacity(bytes.len());
	let mut index = 0;
	while index < bytes.len() {
		if bytes[index] == b'%'
			&& let Some(hex) = bytes.get(index + 1..index + 3)
			&& let Ok(hex) = std::str::from_utf8(hex)
			&& let Ok(byte) = u8::from_str_radix(hex, 16)
		{
			decoded.push(byte);
			index += 3;
		} else {
			decoded.push(bytes[index]);
			index += 1;
		}
	}
	String::from_utf8(decoded).ok()
}

pub fn caught_name(encounter: &Encounter) -> Option<&Pokemon> {
	match encounter {
		Encounter::Caught { caught } | Encounter::Dead { caught, .. } => Some(caught.current()),
		Encounter::Missed => None,
	}
}
