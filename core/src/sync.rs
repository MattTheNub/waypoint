use crate::{Action, Game, Run, ViewOption, ViewOptions};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Edit {
	pub id: String,
	pub run_id: u64,
	pub before: Value,
	pub after: Value,
	pub change: Change,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
	Create {
		game_id: String,
		#[serde(default)]
		view_options: ViewOptions,
	},
	Update {
		action: Action,
	},
	Delete,
}

impl Change {
	pub fn target(&self) -> String {
		match self {
			Self::Update { action } => action.target(),
			Self::Delete | Self::Create { .. } => String::new(),
		}
	}

	/// Compare only the value the command would replace. A death's display order
	/// is assigned by each replica and does not change the encounter itself.
	pub fn value(&self, run: Option<&Run>) -> Value {
		let Some(run) = run else {
			return Value::Null;
		};
		match self {
			Self::Create { .. } => json!(run.game_id),
			Self::Delete => json!(run.revision),
			Self::Update { action } => match action {
				Action::ReviewSave { .. } | Action::StopSaveSync => {
					json!({"save_import": run.save_import.as_ref().map(|import| (&import.trainer_id, import.generation, import.enabled)), "encounters": run.encounters, "defeated": run.defeated})
				}
				Action::ResumeSaveSync { id } => json!(run.save_import.as_ref().map(|import| (
					import.enabled,
					import
						.tracked
						.values()
						.find(|record| record.entry.as_deref() == Some(id))
				))),
				Action::EditEncounter { id, .. }
				| Action::Catch { id, .. }
				| Action::Miss { id }
				| Action::Trade { id, .. }
				| Action::Evolve { id, .. }
				| Action::UndoEvolution { id }
				| Action::Death { id, .. }
				| Action::RestoreEncounter { id } => {
					let mut value = json!(run.encounters.get(id));
					if let Some(value) = value.as_object_mut() {
						value.remove("sequence");
					}
					json!({ "encounter": value })
				}
				Action::Defeat { id } | Action::ReopenBattle { id } => {
					json!(run.recorded_battle_win(id))
				}
				Action::StartLeague | Action::ReopenLeague => json!(run.league_started),
				Action::ToggleKantoSequence => json!(run.include_kanto_sequence),
				Action::ChooseOpponent { .. } => json!(run.opponent_choice),
				Action::SetLock { id, .. } | Action::ReopenLock { id } => {
					json!(run.lock_status(id))
				}
				Action::ToggleViewOption { option } => json!(match option {
					ViewOption::AreaLocks => run.view_options.show_area_locks,
					ViewOption::OptionalAreas => run.view_options.show_optional_areas,
					ViewOption::TeamCaps => run.view_options.show_team_caps,
					ViewOption::TrainerTeams => run.view_options.show_trainer_teams,
				}),
			},
		}
	}

	pub fn apply(&self, game: &Game, run: Option<Run>) -> Result<Option<Run>, String> {
		match self {
			Self::Create {
				game_id,
				view_options,
			} if game.id == *game_id && run.is_none() => {
				let mut created = Run::new(game);
				created.view_options = *view_options;
				Ok(Some(created))
			}
			Self::Create { .. } => Err("A run with this ID already exists.".into()),
			Self::Delete => Ok(None),
			Self::Update { action } => {
				let mut run = run.ok_or("This run was deleted.")?;
				run.apply(game, action.clone())
					.map_err(|error| error.to_string())?;
				Ok(Some(run))
			}
		}
	}
}

impl Action {
	fn target(&self) -> String {
		match self {
			Self::ReviewSave { .. } | Self::StopSaveSync | Self::ResumeSaveSync { .. } => {
				"save_import".into()
			}
			Self::EditEncounter { id, .. }
			| Self::Catch { id, .. }
			| Self::Miss { id }
			| Self::Trade { id, .. }
			| Self::Evolve { id, .. }
			| Self::UndoEvolution { id }
			| Self::Death { id, .. }
			| Self::RestoreEncounter { id } => format!("encounter:{id}"),
			Self::Defeat { id } | Self::ReopenBattle { id } => format!("battle:{id}"),
			Self::StartLeague | Self::ReopenLeague => "league".into(),
			Self::ToggleKantoSequence => "kanto_sequence".into(),
			Self::ChooseOpponent { .. } => "opponent_choice".into(),
			Self::SetLock { id, .. } | Self::ReopenLock { id } => format!("lock:{id}"),
			Self::ToggleViewOption { option } => format!("view:{option:?}"),
		}
	}
}

#[derive(Deserialize, Serialize)]
pub struct SyncRequest {
	pub cursor: Option<u64>,
	pub edits: Vec<Edit>,
}

#[derive(Deserialize, Serialize)]
pub struct SyncReply {
	pub cursor: u64,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub runs: Option<BTreeMap<u64, Run>>,
	pub applied: Vec<String>,
	pub conflicts: Vec<Conflict>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Conflict {
	pub id: String,
	pub target: String,
	pub remote: Value,
	pub description: String,
	pub can_replace: bool,
}
