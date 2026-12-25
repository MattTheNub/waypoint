use crate::{
	calculate_stats, species_key, Action, BattleKind, CalcSet, Detail, Encounter, EncounterState,
	Game, Method, Pokemon, Run, RunError, SaveSnapshot,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveImport {
	pub trainer_id: String,
	pub trainer_name: String,
	pub enabled: bool,
	#[serde(default)]
	pub generation: u64,
	pub sets: Vec<CalcSet>,
	pub tracked: BTreeMap<String, TrackedPokemon>,
	pub badges: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedPokemon {
	pub observed: Pokemon,
	pub entry: Option<String>,
	pub expected: Option<Pokemon>,
	pub protect_species: bool,
	pub protect_nickname: bool,
	#[serde(default)]
	pub lineage: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveChoice {
	pub key: String,
	#[serde(default)]
	pub entry: Option<String>,
}

pub struct SaveReview {
	pub proposals: Vec<SaveProposal>,
	pub protected: usize,
}

pub struct SaveProposal {
	pub key: String,
	pub label: String,
	pub species: String,
	pub kind: SaveProposalKind,
}

pub enum SaveProposalKind {
	Capture { suggested: Option<String> },
	Species { entry: String, species: String },
	Nickname { entry: String, nickname: String },
	Badge { entry: String },
}

fn pokemon(set: &CalcSet) -> Pokemon {
	Pokemon {
		species: set.species.clone(),
		nickname: set.nickname.clone(),
	}
}

fn save_badge_bit(game_id: &str, badge: &str, index: usize) -> Option<u16> {
	if game_id == "platinum" {
		let position = match badge {
			"Coal Badge" => 0,
			"Forest Badge" => 1,
			"Cobble Badge" => 2,
			"Fen Badge" => 3,
			"Relic Badge" => 4,
			"Mine Badge" => 5,
			"Icicle Badge" => 6,
			"Beacon Badge" => 7,
			_ => return None,
		};
		return Some(1u16 << position);
	}
	if matches!(game_id, "heartgold" | "soulsilver") {
		let position = match badge {
			"Zephyr Badge" => 0,
			"Hive Badge" => 1,
			"Plain Badge" => 2,
			"Fog Badge" => 3,
			"Storm Badge" => 4,
			"Mineral Badge" => 5,
			"Glacier Badge" => 6,
			"Rising Badge" => 7,
			"Boulder Badge" => 8,
			"Cascade Badge" => 9,
			"Thunder Badge" => 10,
			"Rainbow Badge" => 11,
			"Soul Badge" => 12,
			"Marsh Badge" => 13,
			"Volcano Badge" => 14,
			"Earth Badge" => 15,
			_ => return None,
		};
		return Some(1u16 << position);
	}
	(index < 8).then(|| 1u16 << index)
}

fn caught<'a>(run: &'a Run, entry: &str) -> Option<&'a crate::Catch> {
	match run.encounters.get(entry)? {
		Encounter::Caught { caught } | Encounter::Dead { caught, .. } => Some(caught),
		Encounter::Missed => None,
	}
}

pub fn same_family(game: &Game, left: &str, right: &str) -> bool {
	if left == right {
		return true;
	}
	let (Some(left), Some(right)) = (game.pokemon(left), game.pokemon(right)) else {
		return false;
	};
	game.evolution_families
		.iter()
		.any(|family| family.contains(&left.id()) && family.contains(&right.id()))
}

fn lineage(caught: &crate::Catch) -> String {
	serde_json::to_string(&(&caught.original, &caught.trades)).expect("catch lineage")
}

fn located(game: &Game, id: &str, set: &CalcSet) -> bool {
	matches!(game.entry(id).map(|e| &e.detail), Some(Detail::Encounter { area, .. }) if !set.met_location.is_empty() && species_key(area) == species_key(&set.met_location))
}

fn compatible(game: &Game, current: &Pokemon, set: &CalcSet) -> bool {
	same_family(game, &current.species, &set.species)
		&& (current.nickname.is_empty()
			|| current.nickname == set.nickname
			|| set.nickname.eq_ignore_ascii_case(&set.species))
}

fn replaced_trade_link(run: &Run, save: &SaveSnapshot, id: &str, record: &TrackedPokemon) -> bool {
	!save.sets.iter().any(|set| set.save_id == id)
		&& record.entry.as_deref().and_then(|entry| caught(run, entry)).is_some_and(|caught| {
			!caught.trades.is_empty()
				&& !record.lineage.is_empty()
				&& lineage(caught) != record.lineage
		})
}

/// Native save identities include the original trainer's combined public and secret ID.
/// A different original trainer can also indicate a gift, so the player confirms the trade.
pub fn different_original_trainer(save: &SaveSnapshot, set: &CalcSet) -> bool {
	let Some((_, original)) = set.save_id.split_once('-') else {
		return false;
	};
	matches!((u32::from_str_radix(original, 16), u32::from_str_radix(&save.trainer_id, 16)),
		(Ok(original), Ok(current)) if original != current)
}

pub fn save_trade_options(game: &Game, run: &Run, save: &SaveSnapshot, set: &CalcSet) -> Vec<String> {
	if !different_original_trainer(save, set) {
		return Vec::new();
	}
	game.entries()
		.filter(|entry| matches!(run.encounters.get(&entry.id), Some(Encounter::Caught { .. })))
		.filter(|entry| {
			!run.save_import.iter().filter(|import| import.trainer_id == save.trainer_id)
				.flat_map(|import| &import.tracked)
				.any(|(identity, record)| {
					record.entry.as_ref() == Some(&entry.id)
						&& save.sets.iter().any(|set| &set.save_id == identity)
				})
		})
		.map(|entry| entry.id.clone())
		.collect()
}

/// An existing compatible catch can be linked without changing it, and a hatch
/// can replace a missed encounter. Ambiguous matches require a choice.
pub fn save_encounter_options(game: &Game, run: &Run, save: &SaveSnapshot, set: &CalcSet) -> Vec<String> {
	let used: BTreeSet<_> = run
		.save_import
		.iter()
		.flat_map(|import| import.tracked.iter())
		.filter(|(id, record)| !replaced_trade_link(run, save, id, record))
		.map(|(_, record)| record)
		.filter_map(|record| record.entry.as_deref())
		.filter(|id| !(set.hatched && matches!(run.encounters.get(*id), Some(Encounter::Missed))))
		.collect();
	game.entries()
		.filter_map(|entry| {
			if !matches!(entry.detail, Detail::Encounter { .. }) || used.contains(entry.id.as_str())
			{
				return None;
			}
			match run.encounters.get(&entry.id) {
				None if set.hatched
					&& matches!(entry.detail, Detail::Encounter { starter: true, .. }) =>
				{
					None
				}
				None => Some(entry.id.clone()),
				Some(Encounter::Missed) if set.hatched => Some(entry.id.clone()),
				Some(_)
					if caught(run, &entry.id).is_some_and(|c| {
						compatible(game, c.current(), set)
							|| (!c.trades.is_empty()
								&& same_family(game, &c.current().species, &set.species))
							|| (located(game, &entry.id, set)
								&& same_family(game, &c.current().species, &set.species))
					}) =>
				{
					Some(entry.id.clone())
				}
				_ => None,
			}
		})
		.collect()
}

fn suggested_entry(game: &Game, run: &Run, save: &SaveSnapshot, set: &CalcSet) -> Option<String> {
	let options = save_encounter_options(game, run, save, set);
	let existing: Vec<_> = options
		.iter()
		.filter(|id| caught(run, id).is_some())
		.collect();
	let located_existing: Vec<_> = existing
		.iter()
		.filter(|id| located(game, id, set))
		.collect();
	let different_ot = different_original_trainer(save, set);
	if !different_ot && located_existing.len() == 1 {
		return Some((**located_existing[0]).clone());
	}
	let traded_existing: Vec<_> = existing
		.iter()
		.filter(|id| caught(run, id).is_some_and(|c| {
			!c.trades.is_empty() && same_family(game, &c.current().species, &set.species)
		}))
		.collect();
	if traded_existing.len() == 1 {
		return Some((**traded_existing[0]).clone());
	}
	if different_ot {
		return None;
	}
	if existing.len() == 1
		&& caught(run, existing[0]).is_some_and(|c| {
			!c.current().nickname.is_empty()
				&& c.current().nickname == set.nickname
				&& !set.nickname.eq_ignore_ascii_case(&set.species)
		}) {
		return Some(existing[0].clone());
	}
	let candidates: Vec<_> = options.into_iter().filter(|id| {
		let Some(entry) = game.entry(id) else { return false; };
		let Detail::Encounter { area, starter, suggestions, .. } = &entry.detail else { return false; };
		if *starter {
			return !set.hatched && species_key(area) == species_key(&set.met_location)
				&& suggestions.iter().any(|s| same_family(game, s, &set.species));
		}
		species_key(area) == species_key(&set.met_location)
			&& (set.hatched || !game.entries().any(|e| matches!(&e.detail, Detail::Encounter { starter: true, area: a, suggestions, .. }
				if species_key(a) == species_key(&set.met_location) && suggestions.iter().any(|s| same_family(game, s, &set.species)))))
	}).collect();
	(candidates.len() == 1).then(|| candidates[0].clone())
}

impl Run {
	pub fn imported_sync_paused(&self, id: &str) -> bool {
		let Some(import) = self.save_import.as_ref().filter(|import| import.enabled) else {
			return false;
		};
		let Some(record) = import
			.tracked
			.values()
			.find(|record| record.entry.as_deref() == Some(id))
		else {
			return false;
		};
		let Some(expected) = &record.expected else {
			return false;
		};
		let Some(current) = caught(self, id) else {
			return true;
		};
		record.protect_species
			|| record.protect_nickname
			|| current.current().species != expected.species
			|| current.current().nickname != expected.nickname
			|| (!record.lineage.is_empty() && lineage(current) != record.lineage)
	}

	pub(crate) fn resume_save_sync(&mut self, id: &str) -> Result<(), RunError> {
		if !self.imported_sync_paused(id) {
			return Err(RunError::Invalid("This encounter has no paused save sync."));
		}
		let current = caught(self, id).map(|caught| (caught.current().clone(), lineage(caught)));
		let import = self.save_import.as_mut().expect("active save import");
		if let Some((pokemon, history)) = current {
			for record in import
				.tracked
				.values_mut()
				.filter(|record| record.entry.as_deref() == Some(id))
			{
				record.expected = Some(pokemon.clone());
				record.observed = pokemon.clone();
				record.lineage = history.clone();
				record.protect_species = false;
				record.protect_nickname = false;
			}
		} else {
			import
				.tracked
				.retain(|_, record| record.entry.as_deref() != Some(id));
		}
		Ok(())
	}

	pub fn review_save(&self, game: &Game, save: &SaveSnapshot) -> Result<SaveReview, RunError> {
		if self.game_id != game.id {
			return Err(RunError::WrongGame);
		}
		if self
			.save_import
			.as_ref()
			.is_some_and(|old| old.enabled && old.trainer_id != save.trainer_id)
		{
			return Err(RunError::Invalid("This save belongs to a different trainer. Stop save syncing before linking another save."));
		}
		let mut review = SaveReview {
			proposals: Vec::new(),
			protected: 0,
		};
		let mut seen = BTreeSet::new();
		for set in &save.sets {
			if set.save_id.is_empty() || !seen.insert(&set.save_id) {
				continue;
			}
			let old = self
				.save_import
				.as_ref()
				.filter(|import| import.trainer_id == save.trainer_id)
				.and_then(|import| import.tracked.get(&set.save_id));
			if let Some(old) = old {
				let (Some(entry), Some(expected)) = (&old.entry, &old.expected) else {
					continue;
				};
				let Some(current) = caught(self, entry).map(|c| c.current()) else {
					review.protected += 1;
					continue;
				};
				let changed_history = !old.lineage.is_empty()
					&& caught(self, entry).is_some_and(|c| lineage(c) != old.lineage);
				let species_protected =
					old.protect_species || changed_history || current.species != expected.species;
				let nickname_protected = old.protect_nickname
					|| changed_history
					|| current.nickname != expected.nickname;
				if species_protected || nickname_protected {
					review.protected += 1;
				}
				if !species_protected
					&& old.observed.species != set.species
					&& current.species != set.species
				{
					review.proposals.push(SaveProposal {
						key: format!("species:{}", set.save_id),
						label: format!("{} → {}", current.species, set.species),
						species: set.species.clone(),
						kind: SaveProposalKind::Species {
							entry: entry.clone(),
							species: set.species.clone(),
						},
					});
				}
				if !nickname_protected
					&& old.observed.nickname != set.nickname
					&& current.nickname != set.nickname
				{
					review.proposals.push(SaveProposal {
						key: format!("nickname:{}", set.save_id),
						label: format!("Rename {} to {}", current.species, set.nickname),
						species: set.species.clone(),
						kind: SaveProposalKind::Nickname {
							entry: entry.clone(),
							nickname: set.nickname.clone(),
						},
					});
				}
			} else {
				let suggested = suggested_entry(game, self, save, set);
				let existing = suggested
					.as_ref()
					.and_then(|id| caught(self, id).map(|c| (id, c.current())));
				review.proposals.push(SaveProposal {
					key: format!("capture:{}", set.save_id),
					label: if set.nickname.is_empty() {
						set.species.clone()
					} else {
						format!("{} ({})", set.nickname, set.species)
					},
					species: set.species.clone(),
					kind: SaveProposalKind::Capture {
						suggested: suggested.clone(),
					},
				});
				if let Some((entry, current)) = existing {
					if current.species != set.species {
						review.proposals.push(SaveProposal {
							key: format!("species:{}", set.save_id),
							label: format!("{} → {}", current.species, set.species),
							species: set.species.clone(),
							kind: SaveProposalKind::Species {
								entry: entry.clone(),
								species: set.species.clone(),
							},
						});
					}
					if current.nickname != set.nickname {
						review.proposals.push(SaveProposal {
							key: format!("nickname:{}", set.save_id),
							label: format!("Rename {} to {}", current.species, set.nickname),
							species: set.species.clone(),
							kind: SaveProposalKind::Nickname {
								entry: entry.clone(),
								nickname: set.nickname.clone(),
							},
						});
					}
				}
			}
		}
		let old_badges = self
			.save_import
			.as_ref()
			.filter(|old| old.trainer_id == save.trainer_id)
			.map_or(0, |old| old.badges);
		for (index, entry) in game
			.entries()
			.filter(|e| {
				matches!(
					e.detail,
					Detail::Battle {
						kind: BattleKind::Gym,
						..
					}
				)
			})
			.enumerate()
		{
			let badge_name = match &entry.detail {
				Detail::Battle {
					badge: Some(badge), ..
				} => badge.name.as_str(),
				_ => continue,
			};
			let Some(bit) = save_badge_bit(&game.id, badge_name, index) else {
				continue;
			};
			if save.badges & bit != 0 && old_badges & bit == 0 && !self.defeated.contains(&entry.id)
			{
				review.proposals.push(SaveProposal {
					key: format!("badge:{}", entry.id),
					label: format!("{} · Badge earned", entry.name),
					species: String::new(),
					kind: SaveProposalKind::Badge {
						entry: entry.id.clone(),
					},
				});
			}
		}
		Ok(review)
	}

	/// All selected edits and the new comparison baseline commit together. A
	/// cancelled review never advances the baseline or updates calculator sets.
	pub(crate) fn apply_save(
		&mut self,
		game: &Game,
		save: SaveSnapshot,
		choices: Vec<SaveChoice>,
		sync_tracker: bool,
	) -> Result<(), RunError> {
		let review = self.review_save(game, &save)?;
		if save.sets.len() > 800
			|| save.sets.iter().any(|set| {
				set.save_id.is_empty()
					|| set.save_id.len() > 80
					|| set.nickname.chars().count() > 60
					|| !(1..=100).contains(&set.level)
					|| set.nature >= 25
					|| set.stats.contains(&0)
					|| set.current_hp > set.stats[0]
					|| CalcSet::new(game, &set.species, set.level).is_none()
			}) {
			return Err(RunError::Invalid("Invalid imported Pokémon sets"));
		}
		let mut updated = self.clone();
		let mut import = self
			.save_import
			.clone()
			.filter(|old| old.trainer_id == save.trainer_id)
			.unwrap_or_else(|| SaveImport {
				trainer_id: save.trainer_id.clone(),
				trainer_name: save.trainer_name.clone(),
				enabled: sync_tracker,
				generation: 0,
				sets: Vec::new(),
				tracked: BTreeMap::new(),
				badges: 0,
			});
		import.enabled |= sync_tracker;
		import.generation = import.generation.saturating_add(1);
		import.sets = save.sets.clone();
		if sync_tracker {
			let selected: BTreeMap<_, _> = choices
				.iter()
				.map(|choice| (choice.key.as_str(), choice))
				.collect();
			if selected.len() != choices.len()
				|| selected
					.keys()
					.any(|key| !review.proposals.iter().any(|p| p.key == *key))
			{
				return Err(RunError::Invalid(
					"The save review changed. Review the save again.",
				));
			}
			for (identity, old) in &mut import.tracked {
				if replaced_trade_link(self, &save, identity, old) {
					old.entry = None;
					old.expected = None;
					old.protect_species = false;
					old.protect_nickname = false;
					old.lineage.clear();
				}
				if let (Some(entry), Some(expected)) = (&old.entry, &old.expected) {
					if let Some(current) = caught(self, entry).map(|c| c.current()) {
						old.protect_species |= current.species != expected.species;
						old.protect_nickname |= current.nickname != expected.nickname;
					} else {
						old.protect_species = true;
						old.protect_nickname = true;
					}
				}
				if let Some(set) = save.sets.iter().find(|s| s.save_id == *identity) {
					old.observed = pokemon(set);
				}
			}
			let mut used: BTreeSet<String> = import
				.tracked
				.values()
				.filter_map(|r| r.entry.clone())
				.collect();
			for proposal in &review.proposals {
				let Some(choice) = selected.get(proposal.key.as_str()) else {
					continue;
				};
				match &proposal.kind {
					SaveProposalKind::Capture { .. } => {
						let identity = proposal.key.trim_start_matches("capture:");
						let set = save
							.sets
							.iter()
							.find(|s| s.save_id == identity)
							.ok_or(RunError::Invalid("Missing save Pokémon"))?;
						let selection = choice.entry.as_ref().ok_or(RunError::Invalid(
							"Choose an encounter for each selected Pokémon",
						))?;
						let trade = selection.strip_prefix("trade:");
						let entry = trade.unwrap_or(selection).to_owned();
						let replace_missed = trade.is_none() && set.hatched
								&& matches!(updated.encounters.get(&entry), Some(Encounter::Missed));
						if trade.is_some() {
							if !save_trade_options(game, self, &save, set).contains(&entry) {
								return Err(RunError::Invalid("Choose a living encounter for the trade"));
							}
						} else if !save_encounter_options(game, self, &save, set).contains(&entry) {
							return Err(RunError::Invalid("Choose an available encounter"));
						}
						if trade.is_some() || replace_missed {
							for (old_identity, old) in &mut import.tracked {
								if old.entry.as_ref() == Some(&entry)
									&& (replace_missed || !save.sets.iter().any(|set| &set.save_id == old_identity)) {
									old.entry = None;
									old.expected = None;
									old.protect_species = false;
									old.protect_nickname = false;
									old.lineage.clear();
									used.remove(&entry);
								}
							}
						}
						if !used.insert(entry.clone()) {
							return Err(RunError::Invalid(
								"Each imported Pokémon needs its own available encounter",
							));
						}
						if trade.is_some() {
							updated.apply(game, Action::Trade { id: entry.clone(), pokemon: pokemon(set) })?;
						} else if replace_missed {
							updated.apply(game, Action::EditEncounter {
								id: entry.clone(),
								pokemon: Some(pokemon(set)),
								method: Method::Hatched,
								state: EncounterState::Alive,
							})?;
						} else if !updated.encounters.contains_key(&entry) {
							let starter = matches!(
								game.entry(&entry).map(|e| &e.detail),
								Some(Detail::Encounter { starter: true, .. })
							);
							updated.apply(
								game,
								Action::Catch {
									id: entry.clone(),
									pokemon: pokemon(set),
									method: if starter {
										Method::Starter
									} else if set.hatched {
										Method::Hatched
									} else {
										Method::Wild
									},
								},
							)?;
						}
						import.tracked.insert(
							identity.into(),
							TrackedPokemon {
								observed: pokemon(set),
								entry: Some(entry.clone()),
								expected: caught(&updated, &entry).map(|c| c.current().clone()),
								protect_species: caught(&updated, &entry)
									.is_some_and(|c| c.current().species != set.species),
								protect_nickname: caught(&updated, &entry)
									.is_some_and(|c| c.current().nickname != set.nickname),
								lineage: caught(&updated, &entry).map_or_else(String::new, lineage),
							},
						);
					}
					SaveProposalKind::Species { entry, species } => {
						let identity = proposal.key.trim_start_matches("species:");
						if import
							.tracked
							.get(identity)
							.and_then(|old| old.entry.as_ref())
							!= Some(entry)
						{
							return Err(RunError::Invalid("Link the Pokémon to the reviewed encounter before applying its changes"));
						}
						updated.import_pokemon_field(entry, Some(species), None)?;
						if let Some(old) = import
							.tracked
							.get_mut(proposal.key.trim_start_matches("species:"))
							&& let Some(expected) = &mut old.expected
						{
							expected.species = species.clone();
							old.protect_species = false;
						}
					}
					SaveProposalKind::Nickname { entry, nickname } => {
						let identity = proposal.key.trim_start_matches("nickname:");
						if import
							.tracked
							.get(identity)
							.and_then(|old| old.entry.as_ref())
							!= Some(entry)
						{
							return Err(RunError::Invalid("Link the Pokémon to the reviewed encounter before applying its changes"));
						}
						updated.import_pokemon_field(entry, None, Some(nickname))?;
						if let Some(old) = import
							.tracked
							.get_mut(proposal.key.trim_start_matches("nickname:"))
							&& let Some(expected) = &mut old.expected
						{
							expected.nickname = nickname.clone();
							old.protect_nickname = false;
						}
					}
					SaveProposalKind::Badge { entry } => {
						updated.defeated.insert(entry.clone());
					}
				}
			}
			for set in &save.sets {
				import
					.tracked
					.entry(set.save_id.clone())
					.or_insert_with(|| TrackedPokemon {
						observed: pokemon(set),
						entry: None,
						expected: None,
						protect_species: false,
						protect_nickname: false,
						lineage: String::new(),
					});
			}
			import.badges |= save.badges;
		}
		updated.save_import = Some(import);
		updated.revision = self.revision;
		*self = updated;
		Ok(())
	}

	pub(crate) fn protect_imported_changes(&mut self) {
		let Some(mut import) = self.save_import.take() else {
			return;
		};
		for record in import.tracked.values_mut() {
			if let (Some(entry), Some(expected)) = (&record.entry, &record.expected) {
				if let Some(caught) = caught(self, entry) {
					let history_changed =
						!record.lineage.is_empty() && lineage(caught) != record.lineage;
					record.protect_species |=
						history_changed || caught.current().species != expected.species;
					record.protect_nickname |=
						history_changed || caught.current().nickname != expected.nickname;
				} else {
					record.protect_species = true;
					record.protect_nickname = true;
				}
			}
		}
		self.save_import = Some(import);
	}

	pub fn calculator_sets(&self, game: &Game) -> Vec<CalcSet> {
		let mut sets = self
			.save_import
			.as_ref()
			.map_or_else(Vec::new, |import| import.sets.clone());
		let mut represented = BTreeSet::new();
		for set in &mut sets {
			let linked = self
				.save_import
				.as_ref()
				.and_then(|import| import.tracked.get(&set.save_id))
				.and_then(|record| record.entry.clone());
			let matched = linked.or_else(|| {
				let matches: Vec<_> = self
					.encounters
					.iter()
					.filter(|(id, _)| !represented.contains(*id))
					.filter(|(id, _)| {
						caught(self, id).is_some_and(|c| {
							compatible(game, c.current(), set)
								&& (located(game, id, set)
									|| (!c.current().nickname.is_empty()
										&& c.current().nickname == set.nickname
										&& !set.nickname.eq_ignore_ascii_case(&set.species)))
						})
					})
					.map(|(id, _)| id.clone())
					.collect();
				(matches.len() == 1).then(|| matches[0].clone())
			});
			if let Some(id) = matched {
				represented.insert(id.clone());
				set.fainted = matches!(self.encounters.get(&id), Some(Encounter::Dead { .. }));
				if let Some(mon) = caught(self, &id).map(|c| c.current()) {
					set.nickname = mon.nickname.clone();
					if set.species != mon.species
						&& let Some(replacement) = CalcSet::new(game, &mon.species, set.level)
					{
						set.species = replacement.species;
						set.types = replacement.types;
						set.ability = replacement.ability;
						set.weight_hg = replacement.weight_hg;
						let data = &game.calc.as_ref().expect("calc data").species[&set.species];
						set.stats = calculate_stats(
							data.stats,
							set.level,
							set.nature,
							set.ivs,
							set.evs,
							set.species == "Shedinja",
						);
						set.current_hp = set.stats[0];
					}
				}
			}
		}
		let default_level = self
			.summary(game)
			.ok()
			.and_then(|s| s.level_cap)
			.unwrap_or(50);
		for (id, encounter) in &self.encounters {
			if represented.contains(id) {
				continue;
			}
			let Some(mon) = caught(self, id).map(|c| c.current()) else {
				continue;
			};
			if let Some(mut set) = CalcSet::new(game, &mon.species, default_level) {
				set.nickname = mon.nickname.clone();
				set.fainted = matches!(encounter, Encounter::Dead { .. });
				set.source = "Tracker · Estimated set".into();
				sets.push(set);
			}
		}
		sets.sort_by_key(|set| set.fainted);
		sets
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::sync::Change;

	fn fixture() -> (Game, Run, SaveSnapshot) {
		let game = Game::from_toml(include_str!("../../data/games/white.toml")).unwrap();
		let run = Run::new(&game);
		let mut starter = CalcSet::new(&game, "Oshawott", 5).unwrap();
		starter.save_id = "starter-pid-ot".into();
		starter.nickname = "River".into();
		starter.met_location = "Nuvema Town".into();
		let mut capture = CalcSet::new(&game, "Lillipup", 4).unwrap();
		capture.save_id = "route-pid-ot".into();
		capture.nickname = "Pup".into();
		capture.met_location = "Route 1".into();
		let save = SaveSnapshot {
			trainer_id: "01234567".into(),
			trainer_name: "Matt".into(),
			badges: 1,
			sets: vec![starter, capture],
		};
		(game, run, save)
	}

	fn apply(run: &mut Run, game: &Game, save: SaveSnapshot, keys: &[(&str, Option<&str>)]) {
		run.apply(
			game,
			Action::ReviewSave {
				snapshot: save,
				choices: keys
					.iter()
					.map(|(key, entry)| SaveChoice {
						key: (*key).into(),
						entry: entry.map(str::to_owned),
					})
					.collect(),
				sync_tracker: true,
			},
		)
		.unwrap();
	}

	#[test]
	fn hatched_save_capture_uses_hatch_location_and_method() {
		let (game, mut run, mut save) = fixture();
		save.sets[1].hatched = true;
		let set = &save.sets[1];
		assert_eq!(
			suggested_entry(&game, &run, &save, set).as_deref(),
			Some("route-1")
		);
		assert!(!save_encounter_options(&game, &run, &save, set)
			.iter()
			.any(|id| id == "starter"));
		apply(
			&mut run,
			&game,
			save,
			&[("capture:route-pid-ot", Some("route-1"))],
		);
		assert_eq!(caught(&run, "route-1").unwrap().method, Method::Hatched);
	}

	#[test]
	fn hatched_save_capture_can_replace_a_missed_encounter() {
		let (game, mut run, mut save) = fixture();
		run.apply(&game, Action::Miss { id: "route-1".into() }).unwrap();
		assert!(!save_encounter_options(&game, &run, &save, &save.sets[1])
			.contains(&"route-1".into()));
		save.sets[1].hatched = true;
		assert_eq!(suggested_entry(&game, &run, &save, &save.sets[1]).as_deref(), Some("route-1"));
		apply(&mut run, &game, save.clone(), &[("capture:route-pid-ot", Some("route-1"))]);
		assert_eq!(caught(&run, "route-1").unwrap().method, Method::Hatched);
		assert_eq!(run.save_import.as_ref().unwrap().tracked["route-pid-ot"].entry.as_deref(), Some("route-1"));
		// A prior link may remain after the player corrects an encounter to missed.
		run.apply(&game, Action::EditEncounter {
			id: "route-1".into(), pokemon: None, method: Method::Wild, state: EncounterState::Missed,
		}).unwrap();
		let mut new_hatch = save.sets[1].clone();
		new_hatch.save_id = "new-hatch".into();
		save.sets.push(new_hatch);
		assert_eq!(suggested_entry(&game, &run, &save, &save.sets[2]).as_deref(), Some("route-1"));
		apply(&mut run, &game, save, &[("capture:new-hatch", Some("route-1"))]);
		let tracked = &run.save_import.as_ref().unwrap().tracked;
		assert!(tracked["route-pid-ot"].entry.is_none());
		assert_eq!(tracked["new-hatch"].entry.as_deref(), Some("route-1"));
	}

	#[test]
	fn hgss_badges_follow_save_bits_instead_of_catalog_order() {
		for source in [
			include_str!("../../data/games/heartgold.toml"),
			include_str!("../../data/games/soulsilver.toml"),
		] {
			let game = Game::from_toml(source).unwrap();
			let run = Run::new(&game);
			for entry in game.entries() {
				let Detail::Battle {
					kind: BattleKind::Gym,
					badge: Some(badge),
					..
				} = &entry.detail
				else {
					continue;
				};
				let bit = save_badge_bit(&game.id, &badge.name, 0).expect("HGSS badge mapping");
				let save = SaveSnapshot {
					trainer_id: "fixture".into(),
					trainer_name: String::new(),
					badges: bit,
					sets: Vec::new(),
				};
				let proposals = run.review_save(&game, &save).unwrap().proposals;
				assert!(proposals.iter().any(|proposal| matches!(&proposal.kind,
					SaveProposalKind::Badge { entry: id } if id == &entry.id)));
				assert!(proposals.iter().all(|proposal| matches!(&proposal.kind,
					SaveProposalKind::Badge { entry: id } if id == &entry.id)));
			}
		}
	}

	#[test]
	fn platinum_badges_follow_game_bits_instead_of_story_order() {
		assert_eq!(save_badge_bit("platinum", "Relic Badge", 2), Some(1 << 4));
		assert_eq!(save_badge_bit("platinum", "Cobble Badge", 3), Some(1 << 2));
		assert_eq!(save_badge_bit("platinum", "Fen Badge", 4), Some(1 << 3));
	}

	#[test]
	fn save_review_is_read_only_and_applies_captures_and_badges_atomically() {
		let (game, mut run, save) = fixture();
		let review = run.review_save(&game, &save).unwrap();
		assert!(run.save_import.is_none());
		assert!(run.encounters.is_empty());
		assert_eq!(review.proposals.len(), 3);
		assert!(
			matches!(&review.proposals[0].kind, SaveProposalKind::Capture { suggested: Some(id) } if id == "starter")
		);
		assert!(
			matches!(&review.proposals[1].kind, SaveProposalKind::Capture { suggested: Some(id) } if id == "route-1")
		);
		let before = serde_json::to_value(&run).unwrap();
		let invalid = Action::ReviewSave {
			snapshot: save.clone(),
			sync_tracker: true,
			choices: vec![
				SaveChoice {
					key: "capture:starter-pid-ot".into(),
					entry: Some("starter".into()),
				},
				SaveChoice {
					key: "capture:route-pid-ot".into(),
					entry: Some("starter".into()),
				},
			],
		};
		assert!(run.apply(&game, invalid).is_err());
		assert_eq!(serde_json::to_value(&run).unwrap(), before);
		apply(
			&mut run,
			&game,
			save.clone(),
			&[
				("capture:starter-pid-ot", Some("starter")),
				("capture:route-pid-ot", Some("route-1")),
				("badge:striaton-gym", None),
			],
		);
		assert_eq!(run.revision, 1);
		assert!(run.defeated.contains("striaton-gym"));
		assert_eq!(
			caught(&run, "route-1").unwrap().current().species,
			"Lillipup"
		);
		assert!(run.review_save(&game, &save).unwrap().proposals.is_empty());
		let restored: Run = toml::from_str(&toml::to_string(&run).unwrap()).unwrap();
		assert!(restored
			.review_save(&game, &save)
			.unwrap()
			.proposals
			.is_empty());
	}

	#[test]
	fn evolutions_and_renames_are_reviewed_and_manual_fields_stay_protected() {
		let (game, mut run, mut save) = fixture();
		apply(
			&mut run,
			&game,
			save.clone(),
			&[("capture:starter-pid-ot", Some("starter"))],
		);
		save.sets[0].species = "Dewott".into();
		save.sets[0].nickname = "Brook".into();
		let review = run.review_save(&game, &save).unwrap();
		assert_eq!(review.proposals.len(), 2);
		assert_eq!(
			caught(&run, "starter").unwrap().current().species,
			"Oshawott"
		);
		apply(
			&mut run,
			&game,
			save.clone(),
			&[
				("species:starter-pid-ot", None),
				("nickname:starter-pid-ot", None),
			],
		);
		assert_eq!(
			caught(&run, "starter").unwrap().original.species,
			"Oshawott"
		);
		assert_eq!(caught(&run, "starter").unwrap().current().species, "Dewott");
		run.apply(
			&game,
			Action::EditEncounter {
				id: "starter".into(),
				pokemon: Some(Pokemon {
					species: "Samurott".into(),
					nickname: "My name".into(),
				}),
				method: Method::Starter,
				state: EncounterState::Alive,
			},
		)
		.unwrap();
		save.sets[0].species = "Oshawott".into();
		save.sets[0].nickname = "River".into();
		let review = run.review_save(&game, &save).unwrap();
		assert!(review.proposals.is_empty());
		assert_eq!(review.protected, 1);
		apply(&mut run, &game, save.clone(), &[]);
		// Protection survives both a restart and later changes in the save.
		let mut run: Run = toml::from_str(&toml::to_string(&run).unwrap()).unwrap();
		save.sets[0].species = "Dewott".into();
		save.sets[0].nickname = "Another name".into();
		assert!(run.review_save(&game, &save).unwrap().proposals.is_empty());
		apply(&mut run, &game, save, &[]);
		assert_eq!(
			caught(&run, "starter").unwrap().current().nickname,
			"My name"
		);
		assert_eq!(
			caught(&run, "starter").unwrap().current().species,
			"Samurott"
		);
	}

	#[test]
	fn paused_import_can_be_resumed_for_one_encounter() {
		let (game, mut run, save) = fixture();
		apply(
			&mut run,
			&game,
			save.clone(),
			&[("capture:starter-pid-ot", Some("starter"))],
		);
		assert!(!run.imported_sync_paused("starter"));
		assert!(run
			.apply(
				&game,
				Action::ResumeSaveSync {
					id: "starter".into()
				}
			)
			.is_err());
		run.apply(
			&game,
			Action::EditEncounter {
				id: "starter".into(),
				pokemon: Some(Pokemon {
					species: "Oshawott".into(),
					nickname: "Manual".into(),
				}),
				method: Method::Starter,
				state: EncounterState::Alive,
			},
		)
		.unwrap();
		assert!(run.imported_sync_paused("starter"));
		assert!(run.review_save(&game, &save).unwrap().proposals.is_empty());
		let change = Change::Update {
			action: Action::ResumeSaveSync {
				id: "starter".into(),
			},
		};
		let before = change.value(Some(&run));
		run.apply(
			&game,
			Action::ResumeSaveSync {
				id: "starter".into(),
			},
		)
		.unwrap();
		assert_ne!(before, change.value(Some(&run)));
		assert!(!run.imported_sync_paused("starter"));
		let review = run.review_save(&game, &save).unwrap();
		assert!(review.proposals.iter().any(|proposal| matches!(
			&proposal.kind,
			SaveProposalKind::Nickname { entry, nickname } if entry == "starter" && nickname == "River"
		)));
		apply(&mut run, &game, save, &[("nickname:starter-pid-ot", None)]);
		assert_eq!(caught(&run, "starter").unwrap().current().nickname, "River");
	}

	#[test]
	fn deleted_imported_encounter_can_be_relinked() {
		let (game, mut run, save) = fixture();
		apply(
			&mut run,
			&game,
			save.clone(),
			&[("capture:starter-pid-ot", Some("starter"))],
		);
		run.apply(
			&game,
			Action::EditEncounter {
				id: "starter".into(),
				pokemon: None,
				method: Method::Starter,
				state: EncounterState::Open,
			},
		)
		.unwrap();
		assert!(run.imported_sync_paused("starter"));
		run.apply(
			&game,
			Action::ResumeSaveSync {
				id: "starter".into(),
			},
		)
		.unwrap();
		let review = run.review_save(&game, &save).unwrap();
		assert!(review.proposals.iter().any(|proposal| matches!(
			&proposal.kind,
			SaveProposalKind::Capture { .. } if proposal.key == "capture:starter-pid-ot"
		)));
		apply(
			&mut run,
			&game,
			save,
			&[("capture:starter-pid-ot", Some("starter"))],
		);
		assert!(caught(&run, "starter").is_some());
	}

	#[test]
	fn skipped_changes_badge_reopens_and_missing_pokemon_are_preserved() {
		let (game, mut run, mut save) = fixture();
		apply(
			&mut run,
			&game,
			save.clone(),
			&[
				("capture:starter-pid-ot", Some("starter")),
				("badge:striaton-gym", None),
			],
		);
		run.apply(
			&game,
			Action::ReopenBattle {
				id: "striaton-gym".into(),
			},
		)
		.unwrap();
		save.sets[0].species = "Dewott".into();
		apply(&mut run, &game, save.clone(), &[]);
		assert!(run.review_save(&game, &save).unwrap().proposals.is_empty());
		assert_eq!(
			caught(&run, "starter").unwrap().current().species,
			"Oshawott"
		);
		assert!(!run.encounters.contains_key("route-1"));
		save.sets.clear();
		save.badges = 0;
		apply(&mut run, &game, save.clone(), &[]);
		assert!(caught(&run, "starter").is_some());
		save.badges = 1;
		assert!(run.review_save(&game, &save).unwrap().proposals.is_empty());
	}

	#[test]
	fn calculator_orders_tracker_deaths_last_without_inferring_death_from_hp() {
		let (game, mut run, mut save) = fixture();
		save.sets[1].current_hp = 0;
		apply(
			&mut run,
			&game,
			save.clone(),
			&[
				("capture:starter-pid-ot", Some("starter")),
				("capture:route-pid-ot", Some("route-1")),
			],
		);
		run.apply(
			&game,
			Action::Death {
				id: "starter".into(),
				cause: "Cheren".into(),
			},
		)
		.unwrap();
		let sets = run.calculator_sets(&game);
		assert_eq!(sets.len(), 2);
		assert_eq!(sets[0].nickname, "Pup");
		assert!(!sets[0].fainted);
		assert!(sets[1].fainted);
		save.sets[0].species = "Dewott".into();
		apply(&mut run, &game, save, &[("species:starter-pid-ot", None)]);
		assert!(
			matches!(&run.encounters["starter"], Encounter::Dead { cause, .. } if cause == "Cheren")
		);
		assert!(run.calculator_sets(&game)[1].fainted);
		run.apply(
			&game,
			Action::RestoreEncounter {
				id: "starter".into(),
			},
		)
		.unwrap();
		assert!(run.calculator_sets(&game).iter().all(|s| !s.fainted));
	}

	#[test]
	fn foreign_trainer_capture_can_replace_a_missing_living_encounter() {
		let (game, mut run, save) = fixture();
		apply(&mut run, &game, save.clone(), &[
			("capture:starter-pid-ot", Some("starter")),
			("capture:route-pid-ot", Some("route-1")),
		]);
		let mut traded = CalcSet::new(&game, "Cottonee", 20).unwrap();
		traded.save_id = "00000001-87654321".into();
		traded.nickname = "Trade name".into();
		traded.met_location = "Nacrene City".into();
		let next = SaveSnapshot { sets: vec![save.sets[0].clone(), traded.clone()], ..save };
		assert!(different_original_trainer(&next, &traded));
		assert_eq!(suggested_entry(&game, &run, &next, &traded), None);
		let options = save_trade_options(&game, &run, &next, &traded);
		assert!(options.contains(&"route-1".into()));
		assert!(!options.contains(&"starter".into()));
		apply(&mut run, &game, next.clone(), &[("capture:00000001-87654321", Some("trade:route-1"))]);
		let caught = caught(&run, "route-1").unwrap();
		assert_eq!(caught.original.species, "Lillipup");
		assert_eq!(caught.current().species, "Cottonee");
		assert_eq!(caught.method, Method::Wild);
		let tracked = &run.save_import.as_ref().unwrap().tracked;
		assert!(tracked["route-pid-ot"].entry.is_none());
		assert_eq!(tracked["00000001-87654321"].entry.as_deref(), Some("route-1"));
		assert!(run.review_save(&game, &next).unwrap().proposals.is_empty());
	}

	#[test]
	fn traded_pokemon_can_relink_an_existing_encounter_after_the_original_leaves_the_save() {
		let (game, mut run, save) = fixture();
		apply(&mut run, &game, save.clone(), &[("capture:route-pid-ot", Some("route-1"))]);
		run.apply(&game, Action::Trade {
			id: "route-1".into(),
			pokemon: Pokemon { species: "Cottonee".into(), nickname: "Trade name".into() },
		}).unwrap();
		let mut traded = CalcSet::new(&game, "Cottonee", 20).unwrap();
		traded.save_id = "traded-pid-ot".into();
		traded.nickname = "Save name".into();
		traded.met_location = "Nacrene City".into();
		let next = SaveSnapshot { sets: vec![traded.clone()], ..save };
		assert!(save_encounter_options(&game, &run, &next, &traded).contains(&"route-1".into()));
		let review = run.review_save(&game, &next).unwrap();
		assert!(review.proposals.iter().any(|proposal| matches!(
			&proposal.kind, SaveProposalKind::Capture { suggested: Some(id) }
				if id == "route-1" && proposal.key == "capture:traded-pid-ot"
		)));
		apply(&mut run, &game, next.clone(), &[("capture:traded-pid-ot", Some("route-1"))]);
		assert_eq!(run.encounters.len(), 1);
		let caught = caught(&run, "route-1").unwrap();
		assert_eq!(caught.original.species, "Lillipup");
		assert_eq!(caught.current().nickname, "Trade name");
		let tracked = &run.save_import.as_ref().unwrap().tracked;
		assert!(tracked["route-pid-ot"].entry.is_none());
		assert_eq!(tracked["traded-pid-ot"].entry.as_deref(), Some("route-1"));
		assert!(run.review_save(&game, &next).unwrap().proposals.is_empty());
	}

	#[test]
	fn existing_catches_offer_separate_link_and_evolution_changes() {
		let (game, mut run, mut save) = fixture();
		run.apply(
			&game,
			Action::Catch {
				id: "starter".into(),
				pokemon: Pokemon {
					species: "Oshawott".into(),
					nickname: "My name".into(),
				},
				method: Method::Starter,
			},
		)
		.unwrap();
		save.sets[0].species = "Dewott".into();
		let review = run.review_save(&game, &save).unwrap();
		assert!(review
			.proposals
			.iter()
			.any(|p| p.key == "species:starter-pid-ot"));
		let before = serde_json::to_value(&run).unwrap();
		let invalid = Action::ReviewSave {
			snapshot: save.clone(),
			choices: vec![SaveChoice {
				key: "species:starter-pid-ot".into(),
				entry: None,
			}],
			sync_tracker: true,
		};
		assert!(run.apply(&game, invalid).is_err());
		assert_eq!(serde_json::to_value(&run).unwrap(), before);
		apply(
			&mut run,
			&game,
			save.clone(),
			&[
				("capture:starter-pid-ot", Some("starter")),
				("species:starter-pid-ot", None),
			],
		);
		assert_eq!(caught(&run, "starter").unwrap().current().species, "Dewott");
		assert_eq!(
			caught(&run, "starter").unwrap().current().nickname,
			"My name"
		);
		save.sets[0].species = "Samurott".into();
		save.sets[0].nickname = "Another name".into();
		let review = run.review_save(&game, &save).unwrap();
		assert!(review
			.proposals
			.iter()
			.any(|p| p.key == "species:starter-pid-ot"));
		assert!(!review
			.proposals
			.iter()
			.any(|p| p.key == "nickname:starter-pid-ot"));
	}

	#[test]
	fn sets_only_stop_and_concurrent_edits_never_replace_tracker_changes() {
		let (game, mut run, save) = fixture();
		run.apply(
			&game,
			Action::ReviewSave {
				snapshot: save.clone(),
				choices: vec![],
				sync_tracker: false,
			},
		)
		.unwrap();
		assert!(run.encounters.is_empty());
		assert!(run.defeated.is_empty());
		assert!(!run.save_import.as_ref().unwrap().enabled);
		let action = Action::ReviewSave {
			snapshot: save.clone(),
			choices: vec![],
			sync_tracker: true,
		};
		let change = Change::Update { action };
		let before = change.value(Some(&run));
		run.apply(
			&game,
			Action::Defeat {
				id: "striaton-gym".into(),
			},
		)
		.unwrap();
		assert_ne!(before, change.value(Some(&run)));
		apply(
			&mut run,
			&game,
			save.clone(),
			&[("capture:starter-pid-ot", Some("starter"))],
		);
		run.apply(&game, Action::StopSaveSync).unwrap();
		assert!(!run.save_import.as_ref().unwrap().enabled);
		assert_eq!(run.calculator_sets(&game).len(), 2);
		let mut wrong = save.clone();
		wrong.trainer_id = "other-trainer".into();
		assert!(run.review_save(&game, &wrong).is_ok());
		apply(&mut run, &game, save, &[]);
		assert!(run.review_save(&game, &wrong).is_err());
	}
}
