use crate::{
	app::{Event, PickerChoice},
	view::{escape, option, pokemon_sprite, sprite_html},
};
use nuzlocke_core::{
	calculate_damage, calculate_stats, species_key, CalcSet, Damage, DamageOptions, Game, Opponent,
	Weather, MAX_SAVE_BYTES, NATURES,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt::Write};

const STATS: [&str; 6] = ["HP", "Attack", "Defense", "Sp. Atk", "Sp. Def", "Speed"];
const ABBREV: [&str; 6] = ["HP", "Atk", "Def", "SpA", "SpD", "Spe"];
const NATURE_ORDER: [usize; 5] = [1, 2, 5, 3, 4];
const PLAYER: usize = 0;
const OPPONENT: usize = 1;

#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MoveSlot {
	name: String,
	critical: bool,
	power: Option<u16>,
	hits: Option<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Side {
	key: String,
	original_species: String,
	set: CalcSet,
	moves: [MoveSlot; 4],
	stages: [i8; 6],
	natural_level: u8,
	burned: bool,
	reflect: bool,
	light_screen: bool,
	edited: bool,
}

impl Side {
	fn new(key: String, set: CalcSet, game: &Game) -> Self {
		let moves = std::array::from_fn(|index| MoveSlot {
			name: set.moves.get(index).cloned().unwrap_or_else(|| {
				if index == 0 && game.moves.contains_key("Tackle") {
					"Tackle".into()
				} else {
					String::new()
				}
			}),
			..MoveSlot::default()
		});
		let natural_level = set.level;
		Self {
			key,
			original_species: set.species.clone(),
			set,
			moves,
			natural_level,
			stages: [0; 6],
			burned: false,
			reflect: false,
			light_screen: false,
			edited: false,
		}
	}

	fn set_stats(&mut self, game: &Game) {
		let Some(personal) = game
			.calc
			.as_ref()
			.and_then(|data| data.species.get(&self.set.species))
		else {
			return;
		};
		let full = self.set.current_hp == self.set.stats[0];
		self.set.stats = calculate_stats(
			personal.stats,
			self.set.level,
			self.set.nature,
			self.set.ivs,
			self.set.evs,
			self.set.species == "Shedinja",
		);
		self.set.current_hp = if full {
			self.set.stats[0]
		} else {
			self.set.current_hp.min(self.set.stats[0])
		};
		if self.set.source == "Trainer preset" {
			self.set.source = "Calculated stats".into();
		}
	}

	fn read(
		&mut self,
		game: &Game,
		event: &Event,
		prefix: &str,
		level_override: Option<u8>,
	) -> bool {
		let before = self.clone();
		let read = |suffix: &str| event.field(&format!("{prefix}_{suffix}"));
		let number = |suffix: &str, old: u8| read(suffix).parse::<u8>().unwrap_or(old);
		let old = (self.set.level, self.set.nature, self.set.ivs, self.set.evs);
		if level_override.is_none() && !read("level").is_empty() {
			self.natural_level = number("level", self.natural_level).clamp(1, 100);
		}
		self.set.level = level_override.unwrap_or(self.natural_level);
		self.set.nature = number("nature", self.set.nature).min(24);
		for index in 0..6 {
			self.set.ivs[index] = number(&format!("iv{index}"), self.set.ivs[index]).min(31);
			self.set.evs[index] = number(&format!("ev{index}"), self.set.evs[index]);
			self.stages[index] = read(&format!("stage{index}"))
				.parse::<i8>()
				.unwrap_or(0)
				.clamp(-6, 6);
		}
		self.set.current_hp = read("hp")
			.parse()
			.unwrap_or(self.set.current_hp)
			.min(self.set.stats[0]);
		let stat_change = old != (self.set.level, self.set.nature, self.set.ivs, self.set.evs);
		if stat_change {
			self.set_stats(game);
		}
		self.set.ability = read("ability").trim().chars().take(40).collect();
		self.set.item = read("item").trim().chars().take(40).collect();
		self.set.friendship = number("friendship", self.set.friendship);
		self.burned = read("status") == "burn";
		self.reflect = read("reflect") == "on";
		self.light_screen = read("light_screen") == "on";
		let mut move_change = false;
		for (index, slot) in self.moves.iter_mut().enumerate() {
			let name = read(&format!("move{index}")).trim();
			let resolved = game
				.moves
				.keys()
				.find(|candidate| candidate.eq_ignore_ascii_case(name))
				.map_or_else(|| name.chars().take(60).collect(), String::clone);
			move_change |= slot.name != resolved;
			slot.name = resolved;
			slot.critical = read(&format!("critical{index}")) == "on";
			slot.power = read(&format!("power{index}"))
				.parse::<u16>()
				.ok()
				.filter(|&n| (1..=999).contains(&n));
			slot.hits = read(&format!("hits{index}"))
				.parse::<u8>()
				.ok()
				.filter(|&n| (2..=5).contains(&n));
		}
		let evolved = if event.value == format!("{prefix}_evolution") {
			self.temporary_evolve(game, read("evolution"))
		} else {
			false
		};
		self.edited |= self.natural_level != before.natural_level
			|| self.set.species != before.set.species
			|| self.set.nature != before.set.nature
			|| self.set.ivs != before.set.ivs
			|| self.set.evs != before.set.evs
			|| self.set.current_hp != before.set.current_hp
			|| self.set.ability != before.set.ability
			|| self.set.item != before.set.item
			|| self.set.friendship != before.set.friendship
			|| self.moves != before.moves
			|| self.stages != before.stages
			|| self.burned != before.burned
			|| self.reflect != before.reflect
			|| self.light_screen != before.light_screen;
		stat_change || move_change || evolved
	}

	fn temporary_evolve(&mut self, game: &Game, target: &str) -> bool {
		let Some(target) = game
			.evolution_options(&self.set.species)
			.iter()
			.find(|name| name.eq_ignore_ascii_case(target))
		else {
			return false;
		};
		let target = target.as_str();
		let Some(next) = CalcSet::new(game, target, self.set.level) else {
			return false;
		};
		let full = self.set.current_hp == self.set.stats[0];
		self.set.species = next.species;
		self.set.types = next.types;
		self.set.weight_hg = next.weight_hg;
		if !game.calc.as_ref().is_some_and(|catalog| {
			catalog.species[target]
				.abilities
				.contains(&self.set.ability)
		}) {
			self.set.ability = next.ability;
		}
		self.set_stats(game);
		if !full {
			self.set.current_hp = self.set.current_hp.min(self.set.stats[0]);
		}
		true
	}
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct CalcDrafts(BTreeMap<String, Side>);

impl CalcDrafts {
	pub fn encode(&self) -> String {
		let mut saved = self.clone();
		saved.clear_stages();
		toml::to_string(&saved).unwrap_or_default()
	}
	pub fn decode(text: &str) -> Option<Self> {
		let mut saved: Self = toml::from_str(text).ok()?;
		saved.clear_stages();
		Some(saved)
	}

	fn clear_stages(&mut self) {
		for side in self.0.values_mut() {
			side.stages = [0; 6];
		}
	}
}

fn draft_key(side: &Side) -> String {
	if side.set.save_id.is_empty() {
		side.key.clone()
	} else {
		format!("save-id:{}", side.set.save_id)
	}
}

#[derive(Clone, Copy, Default)]
pub struct LevelOverride {
	enabled: bool,
	level: Option<u8>,
}

pub struct Calculator {
	pub game_id: String,
	pub level_override: LevelOverride,
	default_level: u8,
	title: String,
	enemies: Vec<CalcSet>,
	sides: [Side; 2],
	selection: (usize, usize),
	manual_selection: bool,
	weather: Weather,
	doubles: bool,
	spread: bool,
	drafts: CalcDrafts,
}

impl Calculator {
	pub fn new(
		game: &Game,
		title: &str,
		opponents: &[Opponent],
		starter: Option<&str>,
		default_level: u8,
		level_override: LevelOverride,
		imported: &[CalcSet],
		mut drafts: CalcDrafts,
	) -> Option<Self> {
		let catalog = game.calc.as_ref()?;
		let enemies: Vec<_> = opponents
			.iter()
			.filter_map(|opponent| {
				let mut set = CalcSet::new(game, &opponent.species, opponent.level)?;
				set.ability = opponent
					.ability(&game.id)
					.unwrap_or(&set.ability)
					.to_owned();
				set.item = opponent.item.clone().unwrap_or_default();
				set.moves = opponent.moves.clone();
				set.nature = opponent.nature.unwrap_or(0).min(24);
				if let Some(ivs) = opponent.ivs {
					set.ivs = ivs;
				}
				if let Some(stats) = opponent.stats {
					set.stats = stats;
					set.current_hp = stats[0];
					set.source = "Trainer preset".into();
				} else {
					set.source = "Estimated trainer stats".into();
				}
				Some(set)
			})
			.collect();
		let starter = starter
			.filter(|species| catalog.species.contains_key(*species))
			.or_else(|| {
				game.entries().find_map(|entry| match &entry.detail {
					nuzlocke_core::Detail::Encounter {
						starter: true,
						suggestions,
						..
					} => suggestions
						.iter()
						.find(|species| catalog.species.contains_key(*species))
						.map(String::as_str),
					_ => None,
				})
			})
			.or_else(|| catalog.species.keys().next().map(String::as_str))?;
		let initial = CalcSet::new(game, starter, default_level)?;
		let mut player = imported.first().map_or_else(
			|| Side::new(format!("dex:{starter}"), initial.clone(), game),
			|set| Side::new("save:0".into(), set.clone(), game),
		);
		if let Some(mut saved) = drafts.0.remove(&draft_key(&player)) {
			saved.key = player.key;
			player = saved;
		}
		if level_override.enabled {
			player.set.level = level_override.level.unwrap_or(default_level);
			player.set_stats(game);
		}
		let enemy = enemies.first().map_or_else(
			|| Side::new(format!("dex:{starter}"), initial.clone(), game),
			|set| Side::new("team:0".into(), set.clone(), game),
		);
		let mut calculator = Self {
			game_id: game.id.clone(),
			title: title.into(),
			enemies,
			selection: (PLAYER, 0),
			manual_selection: false,
			sides: [player, enemy],
			weather: Weather::None,
			doubles: false,
			spread: false,
			default_level,
			level_override,
			drafts,
		};
		calculator.selection = calculator.best_move(game);
		Some(calculator)
	}

	fn override_level(&self) -> u8 {
		self.level_override.level.unwrap_or(self.default_level)
	}

	fn player_level_override(&self) -> Option<u8> {
		self.level_override.enabled.then(|| self.override_level())
	}

	pub fn select_import(&mut self, game: &Game, set: &CalcSet) {
		self.remember_player();
		let mut player = Side::new("save:0".into(), set.clone(), game);
		if let Some(saved) = self.drafts.0.remove(&draft_key(&player)) {
			player = saved;
		}
		if let Some(level) = self.player_level_override() {
			player.set.level = level;
			player.set_stats(game);
		}
		self.sides[PLAYER] = player;
		self.manual_selection = false;
		self.selection = self.best_move(game);
	}

	fn remember_player(&mut self) {
		let mut side = self.sides[PLAYER].clone();
		if side.edited {
			side.stages = [0; 6];
			self.drafts.0.insert(draft_key(&side), side);
		}
	}

	pub fn into_drafts(mut self) -> CalcDrafts {
		self.remember_player();
		self.drafts
	}

	pub fn drafts_snapshot(&self) -> CalcDrafts {
		let mut drafts = self.drafts.clone();
		let mut side = self.sides[PLAYER].clone();
		if side.edited {
			side.stages = [0; 6];
			drafts.0.insert(draft_key(&side), side);
		}
		drafts.clear_stages();
		drafts
	}

	pub fn reset_sets(&mut self, game: &Game, imported: &[CalcSet]) {
		self.drafts.0.clear();
		for index in [PLAYER, OPPONENT] {
			let key = self.sides[index].key.clone();
			let set = key.split_once(':').and_then(|(group, value)| match group {
				"save" if index == PLAYER => imported.get(value.parse::<usize>().ok()?).cloned(),
				"team" if index == OPPONENT => {
					self.enemies.get(value.parse::<usize>().ok()?).cloned()
				}
				"dex" => CalcSet::new(game, value, self.sides[index].natural_level),
				_ => None,
			});
			if let Some(set) = set {
				self.sides[index] = Side::new(key, set, game);
			}
		}
		if let Some(level) = self.player_level_override() {
			self.sides[PLAYER].set.level = level;
			self.sides[PLAYER].set_stats(game);
		}
		self.manual_selection = false;
		self.selection = self.best_move(game);
	}

	pub fn set_choices(
		&self,
		game: &Game,
		side: &str,
		imported: &[CalcSet],
		query: &str,
	) -> Vec<PickerChoice> {
		let (prefix, group, sets) = match side {
			"player" => ("save", "Your Pokémon", imported),
			"enemy" => ("team", "Trainer team", self.enemies.as_slice()),
			_ => return Vec::new(),
		};
		let query = species_key(query);
		let mut choices: Vec<_> = sets
			.iter()
			.enumerate()
			.filter_map(|(index, set)| {
				let label = set_label(set, prefix);
				species_key(&label).contains(&query).then(|| PickerChoice {
					name: set.species.clone(),
					label: Some(label),
					group: if set.fainted {
						"Fainted Pokémon"
					} else {
						group
					},
					fainted: set.fainted,
					value: format!("{prefix}:{index}"),
				})
			})
			.collect();
		if let Some(catalog) = &game.calc {
			let mut matches: Vec<_> = catalog
				.species
				.keys()
				.filter_map(|name| {
					let key = species_key(name);
					key.contains(&query)
						.then_some((!key.starts_with(&query), name))
				})
				.collect();
			matches.sort_unstable();
			choices.extend(matches.into_iter().map(|(_, name)| PickerChoice {
				name: name.clone(),
				label: None,
				group: "Pokédex",
				value: format!("dex:{name}"),
				fainted: false,
			}));
		}
		choices
	}

	pub fn update(&mut self, game: &Game, imported: &[CalcSet], event: &Event) -> bool {
		let previous_override = self.player_level_override();
		self.level_override.enabled = event.field("set_level") == "on";
		if (self.level_override.enabled || event.value == "override_level")
			&& let Ok(level) = event.field("override_level").parse::<u8>()
			&& (1..=100).contains(&level)
		{
			self.level_override.level = Some(level);
		}
		let player_override = self.player_level_override();
		let mut rerender = previous_override != player_override;
		self.doubles = event.field("battle") == "doubles";
		self.spread = event.field("spread") == "on";
		self.weather = match event.field("weather") {
			"sun" => Weather::Sun,
			"rain" => Weather::Rain,
			"sand" => Weather::Sand,
			"hail" => Weather::Hail,
			_ => Weather::None,
		};
		if event.value == "attack"
			&& let Some((side, index)) = event.field("attack").split_once(':')
			&& let Ok(index) = index.parse::<usize>()
			&& index < 4
		{
			self.selection = (usize::from(side == "enemy"), index);
			self.manual_selection = true;
		}
		for (index, prefix) in ["player", "enemy"].into_iter().enumerate() {
			if index == PLAYER && event.field(prefix) != self.sides[index].key {
				self.remember_player();
			}
			let side = &mut self.sides[index];
			let selection = event.field(prefix);
			let level_override = player_override.filter(|_| index == PLAYER);
			if selection != side.key {
				let next = selection
					.split_once(':')
					.and_then(|(group, value)| match group {
						"save" if index == PLAYER => {
							imported.get(value.parse::<usize>().ok()?).cloned()
						}
						"team" if index == OPPONENT => {
							self.enemies.get(value.parse::<usize>().ok()?).cloned()
						}
						"dex" => CalcSet::new(game, value, side.natural_level),
						_ => None,
					});
				if let Some(set) = next {
					*side = Side::new(selection.into(), set, game);
					if index == PLAYER
						&& let Some(mut saved) = self.drafts.0.remove(&draft_key(side))
					{
						saved.key = side.key.clone();
						*side = saved;
					}
					if let Some(level) = level_override {
						side.set.level = level;
						side.set_stats(game);
					}
					self.manual_selection = false;
					rerender = true;
				}
			} else {
				rerender |= side.read(game, event, prefix, level_override);
			}
		}
		if !self.manual_selection {
			self.selection = self.best_move(game);
		}
		rerender
	}

	fn best_move(&self, game: &Game) -> (usize, usize) {
		let weather = if self.sides.iter().any(|side| {
			["Cloud Nine", "Air Lock"]
				.iter()
				.any(|ability| side.set.ability.eq_ignore_ascii_case(ability))
		}) {
			Weather::None
		} else {
			self.weather
		};
		let speed = |side: &Side| {
			let stage = i32::from(side.stages[5]);
			let speed = u32::from(side.set.stats[5]);
			let boosted = if stage >= 0 {
				speed * (2 + stage as u32) / 2
			} else {
				speed * 2 / (2 - stage) as u32
			};
			let ability = side.set.ability.as_str();
			let weather_boost = match weather {
				Weather::Rain => ability.eq_ignore_ascii_case("Swift Swim"),
				Weather::Sun => ability.eq_ignore_ascii_case("Chlorophyll"),
				Weather::Sand => ability.eq_ignore_ascii_case("Sand Rush"),
				_ => false,
			};
			let boosted = if weather_boost { boosted * 2 } else { boosted };
			let boosted = if side.set.item.eq_ignore_ascii_case("Choice Scarf") {
				boosted * 3 / 2
			} else {
				boosted
			};
			if ability.eq_ignore_ascii_case("Quick Feet") && side.burned {
				boosted * 3 / 2
			} else {
				boosted
			}
		};
		let from = usize::from(speed(&self.sides[OPPONENT]) > speed(&self.sides[PLAYER]));
		let attacker = &self.sides[from];
		let defender = &self.sides[1 - from];
		let index = attacker
			.moves
			.iter()
			.enumerate()
			.filter_map(|(index, slot)| {
				calculate_damage(
					game,
					&attacker.set,
					&defender.set,
					&slot.name,
					&self.options(from, slot),
				)
				.ok()
				.map(|damage| (index, damage_range(&damage).1))
			})
			.max_by_key(|&(index, damage)| (damage, std::cmp::Reverse(index)))
			.map_or(0, |(index, _)| index);
		(from, index)
	}

	fn options(&self, from: usize, slot: &MoveSlot) -> DamageOptions {
		let [attacker, defender] = [&self.sides[from], &self.sides[1 - from]];
		DamageOptions {
			critical: slot.critical,
			burned: attacker.burned,
			reflect: defender.reflect,
			light_screen: defender.light_screen,
			doubles: self.doubles,
			spread: self.spread,
			weather: self.weather,
			attacker_stages: attacker.stages,
			defender_stages: defender.stages,
			power: slot.power,
			hits: Some(slot.hits.unwrap_or(3)),
		}
	}

	pub fn html(&self, game: &Game, imported: &[CalcSet]) -> String {
		let player = combatant(
			game,
			"player",
			"Pokémon 1",
			&self.sides[PLAYER],
			imported,
			&[],
			self.level_override.enabled,
			&self.sides[OPPONENT].set,
			std::array::from_fn(|index| self.options(PLAYER, &self.sides[PLAYER].moves[index])),
		);
		let enemy = combatant(
			game,
			"enemy",
			"Pokémon 2",
			&self.sides[OPPONENT],
			&[],
			&self.enemies,
			false,
			&self.sides[PLAYER].set,
			std::array::from_fn(|index| self.options(OPPONENT, &self.sides[OPPONENT].moves[index])),
		);
		let weather: String = [
			("none", "None", Weather::None),
			("sun", "Sun", Weather::Sun),
			("rain", "Rain", Weather::Rain),
			("sand", "Sand", Weather::Sand),
			("hail", "Hail", Weather::Hail),
		]
		.iter()
		.map(|(value, label, weather)| radio("weather", value, label, *weather == self.weather))
		.collect();
		let set_level = checkbox(
			"set_level",
			"Set Pokémon to level",
			self.level_override.enabled,
		);
		let move_names: String = game
			.moves
			.keys()
			.map(|name| format!(r#"<option value="{}"></option>"#, escape(name)))
			.collect();
		let import_status = if imported.is_empty() {
			String::new()
		} else {
			format!(
				"{} Pokémon · {} fainted",
				imported.len(),
				imported.iter().filter(|s| s.fainted).count()
			)
		};
		let import_save = if nuzlocke_core::supports_save_import(game) {
			format!(
				r#"<button type="button" class="button" data-open-save>Import save</button><input type="file" id="calc-save" class="sr-only" accept=".sav,.dsv,application/octet-stream" data-max-size="{MAX_SAVE_BYTES}">"#
			)
		} else {
			String::new()
		};
		format!(
			r#"<div class="calc-heading"><div><h2 id="dialog-title">Damage calculator</h2><small>{title} · {generation}</small></div>
        <div class="calc-actions">
          {import_save}
		  <button class="button plain" type="button" data-command="calc_reset">Reset sets</button>
          <button class="button plain" type="button" data-command="close">Close</button>
        </div></div>
        <p class="calc-import-status" aria-live="polite">{import_status}</p>
        <p id="calc-import-error" class="form-error" role="alert" hidden></p>
        <form data-calc-form class="calc-form">
          <datalist id="calc-move-names">{move_names}</datalist>
          <div class="calc-global">{set_level}<input class="field calc-global-level" type="number" name="override_level" min="1" max="100" step="1" required value="{override_level}" aria-label="Level for your Pokémon"></div>
          <div id="calc-results" aria-live="polite">{results}</div>
          <div class="calc-grid">{player}
            <fieldset class="calc-field"><legend>Field</legend>
              <div class="calc-segments" role="group" aria-label="Battle format">{singles}{doubles}</div>
              <div class="calc-segments" role="group" aria-label="Weather">{weather}</div>
              {spread}
              <div class="calc-screens">
                <span>Pokémon 1</span>{player_reflect}{player_screen}
                <span>Pokémon 2</span>{enemy_reflect}{enemy_screen}
              </div>
            </fieldset>
          {enemy}</div>
        </form>"#,
			title = escape(&self.title),
			override_level = self.override_level(),
			generation = match game.generation {
				3 => "ADV",
				5 if matches!(game.id.as_str(), "black-2" | "white-2") => "B2/W2",
				5 => "B/W",
				_ => "",
			},
			results = self.result(game),
			singles = radio("battle", "singles", "Singles", !self.doubles),
			doubles = radio("battle", "doubles", "Doubles", self.doubles),
			spread = checkbox("spread", "Apply spread reduction", self.spread),
			player_reflect = checkbox("player_reflect", "Reflect", self.sides[PLAYER].reflect),
			player_screen = checkbox(
				"player_light_screen",
				"Light Screen",
				self.sides[PLAYER].light_screen
			),
			enemy_reflect = checkbox("enemy_reflect", "Reflect", self.sides[OPPONENT].reflect),
			enemy_screen = checkbox(
				"enemy_light_screen",
				"Light Screen",
				self.sides[OPPONENT].light_screen
			)
		)
	}

	pub fn result(&self, game: &Game) -> String {
		let mut panels = String::new();
		let mut detail = String::new();
		for (from, key) in ["player", "enemy"].into_iter().enumerate() {
			let attacker = &self.sides[from].set;
			let defender = &self.sides[1 - from].set;
			let _ = write!(
				panels,
				r#"<fieldset class="calc-move-results"><legend>{}’s moves</legend>"#,
				escape(&attacker.species)
			);
			for (index, slot) in self.sides[from].moves.iter().enumerate() {
				let active = self.selection == (from, index);
				let value = format!("{key}:{index}");
				let options = self.options(from, slot);
				let damage = calculate_damage(game, attacker, defender, &slot.name, &options);
				let summary = damage.as_ref().map_or_else(
					|_| "—".into(),
					|damage| {
						let (low, high) = damage_range(damage);
						format!(
							"{} - {}%",
							percent(low, damage.max_hp),
							percent(high, damage.max_hp)
						)
					},
				);
				let power_attr = damage.as_ref().ok().map_or_else(String::new, |damage| {
					format!(r#" data-base-power="{}""#, damage.base_power)
				});
				let name = if slot.name.is_empty() {
					"(No move)"
				} else {
					&slot.name
				};
				let _ = write!(
					panels,
					r#"<label class="calc-move-result"><span><input type="radio" name="attack" id="calc-attack-{from}-{index}" value="{value}"{checked}{power_attr}>{name}</span><strong>{summary}</strong></label>"#,
					name = escape(name),
					checked = if active { " checked" } else { "" },
				);
				if active {
					detail = match damage {
						Ok(damage) => {
							battle_result(attacker, defender, slot, &damage, game.generation)
						}
						Err(_) if slot.name.is_empty() => "<strong>Choose a move</strong>".into(),
						Err(message) => format!(
							"<strong>{}</strong><p>{}</p>",
							escape(name),
							escape(message)
						),
					};
				}
			}
			panels.push_str("</fieldset>");
		}
		format!(
			r#"<div class="calc-duel">{panels}</div><div id="calc-result" class="calc-result">{detail}</div>"#
		)
	}
}

fn damage_range(damage: &Damage) -> (u32, u32) {
	(
		damage.rolls[0] * u32::from(damage.hits.0),
		damage.rolls[15] * u32::from(damage.hits.1),
	)
}

fn tenths(value: u32) -> String {
	if value.is_multiple_of(10) {
		(value / 10).to_string()
	} else {
		format!("{}.{}", value / 10, value % 10)
	}
}

fn percent(amount: u32, maximum: u16) -> String {
	tenths(amount.saturating_mul(1000) / u32::from(maximum.max(1)))
}

fn investment(set: &CalcSet, stat: usize) -> String {
	let plus = NATURE_ORDER[usize::from(set.nature / 5)];
	let minus = NATURE_ORDER[usize::from(set.nature % 5)];
	let sign = if plus == minus {
		""
	} else if stat == plus {
		"+"
	} else if stat == minus {
		"-"
	} else {
		""
	};
	format!("{}{sign} {}", set.evs[stat], ABBREV[stat])
}

fn battle_result(
	attacker: &CalcSet,
	defender: &CalcSet,
	slot: &MoveSlot,
	damage: &Damage,
	generation: u8,
) -> String {
	let level = |mon: &CalcSet| {
		if mon.level == 100 || (attacker.level == defender.level && matches!(mon.level, 5 | 50)) {
			String::new()
		} else {
			format!("Lvl {} ", mon.level)
		}
	};
	let atk_stage = stage_label(damage.attack_stage);
	let def_stage = stage_label(damage.defense_stage);
	let burned = if damage.burned { "burned " } else { "" };
	let hits = if damage.hits.0 > 1 {
		format!(" ({} hits)", damage.hits.0)
	} else {
		String::new()
	};
	let weather = match (damage.weather, damage.element.as_str(), slot.name.as_str()) {
		(Weather::Sun, "fire" | "water", _) => " in Sun",
		(Weather::Rain, "fire" | "water", _) | (Weather::Rain, _, "Solar Beam") => " in Rain",
		(Weather::Sand, _, "Weather Ball" | "Solar Beam") => " in Sand",
		(Weather::Hail, _, "Weather Ball" | "Solar Beam") => " in Hail",
		(Weather::Sand, _, _)
			if generation == 5
				&& damage.defense_stat == 4
				&& defender.types.iter().any(|kind| kind == "Rock") =>
		{
			" in Sand"
		}
		_ => "",
	};
	let show_power =
		slot.power.is_some()
			|| matches!(
				slot.name.as_str(),
				"Return"
					| "Frustration" | "Hidden Power"
					| "Gyro Ball" | "Electro Ball"
					| "Water Spout" | "Eruption"
					| "Low Kick" | "Grass Knot"
					| "Flail" | "Reversal"
					| "Weather Ball"
			);
	let move_type = if matches!(slot.name.as_str(), "Hidden Power" | "Weather Ball") {
		let mut type_name = damage.element.clone();
		type_name[0..1].make_ascii_uppercase();
		format!(" {}", escape(&type_name))
	} else {
		String::new()
	};
	let attack = if show_power {
		format!(
			"{} ({} BP{})",
			escape(&slot.name),
			damage.base_power,
			move_type
		)
	} else {
		format!("{}{}", escape(&slot.name), move_type)
	};
	let critical = if damage.critical {
		" on a critical hit"
	} else {
		""
	};
	let screen = if damage.screened {
		if damage.attack_stat == 1 {
			" through Reflect"
		} else {
			" through Light Screen"
		}
	} else {
		""
	};
	let (low, high) = damage_range(damage);
	let ko = ko_description(attacker, defender, damage, generation);
	let damage_values = if damage.rolls.iter().all(|&value| value == damage.rolls[0]) {
		damage.rolls[0].to_string()
	} else {
		damage.rolls.map(|value| value.to_string()).join(", ")
	};
	let recoil = damage
		.recoil_range(&slot.name, generation, attacker, defender)
		.map_or_else(String::new, |(minimum, maximum)| {
			let amount = if minimum == maximum {
				minimum.to_string()
			} else {
				format!("{minimum}–{maximum}")
			};
			let share = if minimum == maximum {
				percent(minimum, attacker.stats[0])
			} else {
				format!(
					"{}–{}",
					percent(minimum, attacker.stats[0]),
					percent(maximum, attacker.stats[0])
				)
			};
			format!("<p>Recoil: {amount} HP ({share}% of attacker’s max HP)</p>")
		});
	format!(
		r#"<strong>{atk_stage}{atk_level}{atk_evs} {attacker_item}{attacker_ability}{burned}{attacker} {attack}{hits} vs. {def_stage}{def_level}{hp_evs} / {def_evs} {defender_item}{defender_ability}{defender}{weather}{screen}{critical}: {low}-{high} ({low_percent} - {high_percent}%){ko}</strong><p>Possible damage amounts: ({damage_values})</p>{recoil}"#,
		atk_level = level(attacker),
		def_level = level(defender),
		atk_evs = investment(
			if slot.name == "Foul Play" {
				defender
			} else {
				attacker
			},
			damage.attack_stat
		),
		hp_evs = investment(defender, 0),
		def_evs = investment(defender, damage.defense_stat),
		attacker = escape(&attacker.species),
		defender = escape(&defender.species),
		attacker_item = damage
			.attacker_item
			.as_ref()
			.map_or_else(String::new, |name| format!("{} ", escape(name))),
		attacker_ability = damage
			.attacker_ability
			.as_ref()
			.map_or_else(String::new, |name| format!("{} ", escape(name))),
		defender_item = damage
			.defender_item
			.as_ref()
			.map_or_else(String::new, |name| format!("{} ", escape(name))),
		defender_ability = damage
			.defender_ability
			.as_ref()
			.map_or_else(String::new, |name| format!("{} ", escape(name))),
		low_percent = percent(low, damage.max_hp),
		high_percent = percent(high, damage.max_hp)
	)
}

fn stage_label(stage: i8) -> String {
	if stage == 0 {
		String::new()
	} else {
		format!("{stage:+} ")
	}
}

fn ko_description(
	attacker: &CalcSet,
	defender: &CalcSet,
	damage: &Damage,
	generation: u8,
) -> String {
	if damage.rolls[15] == 0 || defender.current_hp == 0 {
		return String::new();
	}
	let full = defender.current_hp == damage.max_hp;
	let mold = ["Mold Breaker", "Turboblaze", "Teravolt"]
		.iter()
		.any(|ability| attacker.ability.eq_ignore_ascii_case(ability));
	if damage.hits.0 == 1
		&& full
		&& generation == 5
		&& (defender.item.eq_ignore_ascii_case("Focus Sash")
			|| (!mold && defender.ability.eq_ignore_ascii_case("Sturdy")))
		&& damage.rolls[15] >= u32::from(defender.current_hp)
	{
		return " -- survives one hit at full HP".into();
	}
	if defender.item.eq_ignore_ascii_case("Focus Band")
		&& damage.rolls[15] >= u32::from(defender.current_hp)
	{
		return " -- Focus Band can prevent the KO".into();
	}
	let poison = defender.types.iter().any(|kind| kind == "Poison");
	let (recovery, after) = if defender.item.eq_ignore_ascii_case("Leftovers") {
		(
			usize::from((damage.max_hp / 16).max(1)),
			" after Leftovers recovery",
		)
	} else if poison && defender.item.eq_ignore_ascii_case("Black Sludge") {
		(
			usize::from((damage.max_hp / 16).max(1)),
			" after Black Sludge recovery",
		)
	} else {
		(0, "")
	};
	let chances = damage.knockout_probabilities(defender.current_hp, recovery);
	for (index, chance) in chances.into_iter().enumerate() {
		if chance == 0.0 {
			continue;
		}
		let count = index + 1;
		let ko = if count == 1 {
			"OHKO".into()
		} else {
			format!("{count}HKO")
		};
		let text = if chance >= 1.0 - f64::EPSILON {
			format!("guaranteed {ko}")
		} else if count <= 4 {
			format!(
				"{}% chance to {ko}",
				tenths((chance * 1000.0).round() as u32)
			)
		} else {
			format!("possible {ko}")
		};
		return format!(" -- {text}{}", if count == 1 { "" } else { after });
	}
	String::new()
}

fn checkbox(name: &str, label: &str, checked: bool) -> String {
	format!(
		r#"<label class="calc-check"><input type="checkbox" name="{name}"{}> {label}</label>"#,
		if checked { " checked" } else { "" }
	)
}

fn radio(name: &str, value: &str, label: &str, checked: bool) -> String {
	format!(
		r#"<label><input type="radio" name="{name}" value="{value}"{}>{label}</label>"#,
		if checked { " checked" } else { "" }
	)
}

fn set_label(set: &CalcSet, group: &str) -> String {
	let name = if set.nickname.is_empty() || set.nickname.eq_ignore_ascii_case(&set.species) {
		set.species.clone()
	} else {
		format!("{} ({})", set.nickname, set.species)
	};
	if group == "save" {
		format!(
			"{name} · Lv {} · {}{}",
			set.level,
			set.source,
			if set.fainted { " · Fainted" } else { "" }
		)
	} else {
		format!("{name} · Lv {}", set.level)
	}
}

fn combatant(
	game: &Game,
	key: &str,
	label: &str,
	side: &Side,
	imported: &[CalcSet],
	team: &[CalcSet],
	level_disabled: bool,
	defender: &CalcSet,
	options: [DamageOptions; 4],
) -> String {
	let catalog = game.calc.as_ref().expect("calculator catalog");
	let set = &side.set;
	let selected = side
		.key
		.split_once(':')
		.and_then(|(group, index)| {
			let sets = match group {
				"save" => imported,
				"team" => team,
				_ => return None,
			};
			Some(set_label(sets.get(index.parse::<usize>().ok()?)?, group))
		})
		.unwrap_or_else(|| set.species.clone());
	let base = catalog
		.species
		.get(&set.species)
		.map_or([0; 6], |personal| personal.stats);
	let mut stats = String::new();
	for (index, name) in STATS.iter().enumerate() {
		let stages: String = if index == 0 {
			String::new()
		} else {
			let options: String = (-6..=6)
				.map(|stage| {
					option(
						&stage.to_string(),
						&format!("{stage:+}"),
						stage == side.stages[index],
					)
				})
				.collect();
			format!(
				r#"<select class="field select" name="{key}_stage{index}" aria-label="{name} stage">{options}</select>"#
			)
		};
		let _ = write!(
			stats,
			r#"<tr><th scope="row">{name}</th><td>{}</td>
          <td><input class="field" type="number" min="0" max="31" name="{key}_iv{index}" value="{}" aria-label="{name} IV"></td>
          <td><input class="field" type="number" min="0" max="255" name="{key}_ev{index}" value="{}" aria-label="{name} EV"></td>
          <td><strong>{}</strong></td><td>{stages}</td></tr>"#,
			base[index], set.ivs[index], set.evs[index], set.stats[index]
		);
	}
	let natures: String = NATURES
		.iter()
		.enumerate()
		.map(|(index, nature)| option(&index.to_string(), nature, usize::from(set.nature) == index))
		.collect();
	let mut moves = String::new();
	for (index, slot) in side.moves.iter().enumerate() {
		let base_power = calculate_damage(game, set, defender, &slot.name, &options[index])
			.ok()
			.map(|damage| damage.base_power)
			.or_else(|| {
				game.moves
					.get(&slot.name)
					.and_then(|info| info.power.map(u16::from))
			})
			.map_or_else(|| "—".to_string(), |number| number.to_string());
		let power = slot
			.power
			.map(|number| number.to_string())
			.unwrap_or_default();
		let hits = slot
			.hits
			.map(|number| number.to_string())
			.unwrap_or_default();
		let _ = write!(
			moves,
			r#"<div class="calc-edit-move">
          <input class="field" list="calc-move-names" name="{key}_move{index}" aria-label="Move {number}" placeholder="Move {number}" maxlength="60" value="{move_name}">
			    <input class="field" type="number" name="{key}_power{index}" min="1" max="999" value="{power}" placeholder="{base_power}" aria-label="Base power override (calculated: {base_power})">
          <input class="field" type="number" name="{key}_hits{index}" min="2" max="5" value="{hits}" placeholder="Auto" aria-label="Number of hits">
          {crit}</div>"#,
			number = index + 1,
			move_name = escape(&slot.name),
			crit = checkbox(&format!("{key}_critical{index}"), "Crit", slot.critical)
		);
	}
	let sprite = game.pokemon_id(&set.species).map_or_else(String::new, |dex| {
		let url = format!("https://raw.githubusercontent.com/PokeAPI/sprites/master/sprites/pokemon/{dex}.png");
		sprite_html(Some(&url), "calc-sprite", 96, 96)
	});
	let types: String = set
		.types
		.iter()
		.map(|element| {
			format!(
				r#"<span class="type" data-type="{}">{}</span>"#,
				escape(&element.to_ascii_lowercase()),
				escape(element)
			)
		})
		.collect();
	let evolutions: String = game
		.evolution_options(&set.species)
		.iter()
		.filter(|species| catalog.species.contains_key(*species))
		.map(|species| format!(r#"<option value="{}"></option>"#, escape(species)))
		.collect();
	let temporary_evolution = if evolutions.is_empty() {
		String::new()
	} else {
		format!(
			r#"<label class="calc-evolution">Evolve for this calc<input class="field" list="calc-evolutions-{key}" name="{key}_evolution" placeholder="Type an evolution" autocomplete="off"><datalist id="calc-evolutions-{key}">{evolutions}</datalist></label>"#
		)
	};
	let evolution_note = if side.original_species != set.species {
		format!(
			"<small>Temporary evolution from {}</small>",
			escape(&side.original_species)
		)
	} else {
		String::new()
	};
	format!(
		r#"<fieldset class="calc-combatant{fainted}"><legend>{label}</legend>
      <div class="species-picker">
        <input type="hidden" name="{key}" value="{selection}">
        <input class="field" id="calc:{key}" data-picker="calc:{key}" data-calc-set="{key}" data-selection-label="{selected}" value="{selected}" aria-label="{label} set" role="combobox" aria-autocomplete="list" aria-expanded="false" aria-controls="choices-calc:{key}" autocomplete="off" spellcheck="false">
        <ul id="choices-calc:{key}" class="picker-list" role="listbox" aria-label="{label} sets" hidden></ul>
      </div>
      <div class="calc-mon"><span class="calc-portrait">{sprite}{fallback}</span><div><strong>{species}</strong><button class="button plain calc-data-link" type="button" data-command="calc_data" data-value="{species}">View data</button><div class="calc-types">{types}</div><small>{source}</small>{evolution_note}</div></div>
      {temporary_evolution}
      <div class="calc-identity">
        <label>Level<input class="field" type="number" min="1" max="100" name="{key}_level" value="{level}"{disabled}></label>
        <label>Nature<select class="field select" name="{key}_nature">{natures}</select></label>
      </div>
      <table class="calc-stat-table"><thead><tr><th scope="col">Stat</th><th scope="col">Base</th><th scope="col">IVs</th><th scope="col">EVs</th><th scope="col">Total</th><th scope="col">Stage</th></tr></thead><tbody>{stats}</tbody></table>
      <div class="calc-identity">
        <label>Ability<input class="field" maxlength="40" name="{key}_ability" value="{ability}"></label>
        <label>Item<input class="field" maxlength="40" name="{key}_item" value="{item}"></label>
        <label>Status<select class="field select" name="{key}_status">{healthy}{burned}</select></label>
        <label>Current HP / {max_hp}<input class="field" type="number" min="0" max="{max_hp}" name="{key}_hp" value="{hp}"></label>
      </div>
      <div class="calc-moves">
        <div class="calc-edit-move calc-move-head"><span>Move</span><span>BP</span><span>Hits</span><span>Crit</span></div>
        {moves}
      </div>
      <details class="calc-stats"><summary>Friendship</summary><label>Friendship<input class="field" type="number" min="0" max="255" name="{key}_friendship" value="{friendship}"></label></details>
      </fieldset>"#,
		fainted = if set.fainted { " is-fainted" } else { "" },
		species = escape(&set.species),
		source = escape(&set.source),
		evolution_note = evolution_note,
		temporary_evolution = temporary_evolution,
		selection = escape(&side.key),
		selected = escape(&selected),
		level = set.level,
		disabled = if level_disabled { " disabled" } else { "" },
		hp = set.current_hp,
		max_hp = set.stats[0],
		ability = escape(&set.ability),
		item = escape(&set.item),
		friendship = set.friendship,
		fallback = pokemon_sprite(game, &set.species),
		healthy = option("none", "Healthy", !side.burned),
		burned = option("burn", "Burned", side.burned)
	)
}

pub fn battle_target<'a>(
	game: &'a Game,
	value: &str,
	starter: Option<&str>,
) -> Option<(&'a str, &'a [Opponent])> {
	if let Some(battle) = game.entry(value).and_then(|entry| entry.battle(starter)) {
		return Some((battle.name, battle.team));
	}
	let (id, trainer) = value.rsplit_once(':')?;
	let nuzlocke_core::Detail::AreaLock { route, .. } = &game.entry(id)?.detail else {
		return None;
	};
	let (trainer, _) = route.entries().nth(trainer.parse().ok()?)?;
	Some((&trainer.name, trainer.team(starter)))
}
