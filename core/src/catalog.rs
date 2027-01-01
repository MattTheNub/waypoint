use serde::{Deserialize, Deserializer, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU8;
use std::sync::OnceLock;

#[derive(Debug, Serialize, Deserialize)]
pub struct Game {
	pub id: String,
	pub name: String,
	pub region: String,
	pub generation: u8,
	pub stages: Vec<Stage>,
	#[serde(default)]
	pub pokedex: BTreeMap<String, SpeciesInfo>,
	#[serde(default)]
	pub moves: BTreeMap<String, MoveInfo>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub calc: Option<crate::CalcData>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub starter_families: BTreeMap<String, Vec<String>>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub evolution_families: Vec<Vec<u16>>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub evolutions: BTreeMap<String, Vec<String>>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub evolution_methods: BTreeMap<String, String>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub learnsets: BTreeMap<String, BTreeMap<String, Vec<String>>>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub encounter_tables: BTreeMap<String, BTreeMap<String, Vec<EncounterSlot>>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct EncounterSlot {
	pub pokemon: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub min_level: Option<u8>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub max_level: Option<u8>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub chance: Option<u8>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub time: Vec<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub version: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub season: Vec<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub trade_for: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub condition: Option<String>,
}

#[derive(Deserialize)]
struct LearnsetData {
	learnsets: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

#[derive(Deserialize)]
struct EvolutionData {
	evolutions: BTreeMap<String, Vec<String>>,
	versions: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

#[derive(Deserialize)]
struct EvolutionMethodData {
	methods: BTreeMap<String, String>,
	#[serde(default)]
	generations: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SpeciesInfo {
	Details {
		id: u16,
		#[serde(default, deserialize_with = "deserialize_species_types")]
		types: Vec<String>,
		#[serde(default)]
		icon: Option<[u16; 4]>,
	},
	Id(u16),
}

fn deserialize_species_types<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
	D: Deserializer<'de>,
{
	let mut types = Vec::<String>::deserialize(deserializer)?;
	// Some game data repeats the primary type in the second slot for monotype Pokémon.
	types.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
	Ok(types)
}

impl SpeciesInfo {
	pub fn id(&self) -> u16 {
		match self {
			Self::Details { id, .. } | Self::Id(id) => *id,
		}
	}

	pub fn types(&self) -> &[String] {
		match self {
			Self::Details { types, .. } => types,
			Self::Id(_) => &[],
		}
	}

	pub fn icon(&self) -> Option<[u16; 4]> {
		match self {
			Self::Details { icon, .. } => *icon,
			Self::Id(_) => None,
		}
	}
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MoveInfo {
	#[serde(rename = "type")]
	pub element: String,
	pub category: MoveCategory,
	pub power: Option<u8>,
	pub accuracy: Option<u8>,
	pub pp: Option<u8>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveCategory {
	Physical,
	Special,
	Status,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Stage {
	pub name: String,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub kanto: bool,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub postgame: bool,
	pub entries: Vec<Entry>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
	pub id: String,
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub name: String,
	#[serde(default, skip_serializing)]
	version: Option<String>,
	#[serde(flatten)]
	pub detail: Detail,
}

impl Entry {
	pub fn label(&self) -> Cow<'_, str> {
		match &self.detail {
			Detail::AreaLock {
				scope: LockScope::Route {
					start,
					alternate_start,
					end,
				},
				..
			} => match alternate_start {
				Some(alternate) => Cow::Owned(format!("{start} or {alternate} → {end}")),
				None => Cow::Owned(format!("{start} → {end}")),
			},
			Detail::AreaLock {
				scope: LockScope::Location { location },
				..
			} => Cow::Borrowed(location),
			_ => Cow::Borrowed(&self.name),
		}
	}

	pub fn battle(&self, starter: Option<&str>) -> Option<BattlePlan<'_>> {
		self.battle_with_opponent(starter, None)
	}

	pub fn battle_with_opponent(
		&self,
		starter: Option<&str>,
		opponent: Option<&str>,
	) -> Option<BattlePlan<'_>> {
		let Detail::Battle {
			kind,
			location,
			specialty,
			team,
			participants,
			format,
			bag_items,
			sprite,
			starter_teams,
			opponent_teams,
			..
		} = &self.detail
		else {
			return None;
		};
		let variant = starter.and_then(|starter| starter_teams.get(starter));
		let selected = opponent.and_then(|name| opponent_teams.get_key_value(name));
		let selected_team =
			selected.and_then(|(_, teams)| starter.and_then(|starter| teams.get(starter)));
		Some(BattlePlan {
			name: selected
				.map(|(name, _)| name.as_str())
				.or_else(|| variant.and_then(|plan| plan.name.as_deref()))
				.unwrap_or(&self.name),
			kind: *kind,
			location,
			specialty: variant
				.and_then(|plan| plan.specialty.as_deref())
				.unwrap_or(specialty),
			team: selected_team
				.map_or_else(|| variant.map_or(team, |plan| &plan.team), Vec::as_slice),
			participants,
			format: *format,
			bag_items,
			sprite: variant
				.and_then(|plan| plan.sprite.as_deref())
				.or(sprite.as_deref()),
		})
	}
}

pub struct BattlePlan<'a> {
	pub name: &'a str,
	pub kind: BattleKind,
	pub location: &'a str,
	pub specialty: &'a str,
	pub team: &'a [Opponent],
	pub participants: &'a [BattleParticipant],
	pub format: Option<BattleFormat>,
	pub bag_items: &'a [BagItem],
	pub sprite: Option<&'a str>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BagItem {
	pub name: String,
	pub count: NonZeroU8,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Badge {
	pub name: String,
	pub icon: [u16; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BattleFormat {
	Double,
	Multi,
	Triple,
	Rotation,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Detail {
	Encounter {
		area: String,
		#[serde(default)]
		starter: bool,
		#[serde(default)]
		suggestions: Vec<String>,
		#[serde(default, skip_serializing)]
		version_suggestions: BTreeMap<String, Vec<String>>,
	},
	Battle {
		kind: BattleKind,
		location: String,
		specialty: String,
		team: Vec<Opponent>,
		#[serde(default, skip_serializing_if = "Vec::is_empty")]
		participants: Vec<BattleParticipant>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		format: Option<BattleFormat>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		warning_before: Option<String>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		forced_heal_after: Option<String>,
		#[serde(default, skip_serializing_if = "Vec::is_empty")]
		bag_items: Vec<BagItem>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		sprite: Option<String>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		badge: Option<Badge>,
		#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
		starter_teams: BTreeMap<String, StarterBattle>,
		#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
		opponent_teams: BTreeMap<String, BTreeMap<String, Vec<Opponent>>>,
	},
	AreaLock {
		#[serde(flatten)]
		scope: LockScope,
		#[serde(flatten)]
		route: TrainerRoute,
	},
	SideArea {
		#[serde(flatten)]
		route: TrainerRoute,
	},
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LockScope {
	Location {
		location: String,
	},
	Route {
		start: String,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		alternate_start: Option<String>,
		#[serde(alias = "goal")]
		end: String,
	},
}

impl LockScope {
	fn valid(&self) -> bool {
		match self {
			Self::Location { location } => !location.trim().is_empty(),
			Self::Route {
				start,
				alternate_start,
				end,
			} => {
				!start.trim().is_empty()
					&& !end.trim().is_empty()
					&& alternate_start.as_ref().is_none_or(|alternate| {
						!alternate.trim().is_empty() && alternate.trim() != start.trim()
					})
			}
		}
	}
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StarterBattle {
	pub team: Vec<Opponent>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub name: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub specialty: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub sprite: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BattleKind {
	Gym,
	Totem,
	Kahuna,
	EliteFour,
	EliteFourRematch,
	Champion,
	Story,
	Participation,
}

impl BattleKind {
	pub fn supplies_cap(self) -> bool {
		matches!(self, Self::Gym | Self::Totem | Self::Kahuna)
	}

	pub fn matches_team_size(self) -> bool {
		matches!(
			self,
			Self::Gym | Self::Kahuna | Self::EliteFour | Self::EliteFourRematch
		)
	}
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Trainer {
	pub name: String,
	pub location: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub availability: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub team: Vec<Opponent>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub opponent_teams: BTreeMap<String, BTreeMap<String, Vec<Opponent>>>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub participants: Vec<BattleParticipant>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub format: Option<BattleFormat>,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub can_fight_singly: bool,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub warning_before: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub battle: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub bag_items: Vec<BagItem>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub sprite: Option<String>,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub required: bool,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub starter_teams: BTreeMap<String, Vec<Opponent>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BattleParticipant {
	pub name: String,
	pub slots: Vec<usize>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub bag_items: Vec<BagItem>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub required: Option<bool>,
}

impl Trainer {
	pub fn team(&self, starter: Option<&str>) -> &[Opponent] {
		starter
			.and_then(|starter| self.starter_teams.get(starter))
			.unwrap_or(&self.team)
	}

	pub fn selected_team(
		&self,
		starter: Option<&str>,
		opponent: Option<&str>,
	) -> Option<&[Opponent]> {
		if self.opponent_teams.is_empty() {
			return Some(self.team(starter));
		}
		let teams = self.opponent_teams.get(opponent?)?;
		Some(teams.get(starter?).map(Vec::as_slice)?)
	}
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TrainerRoute {
	Steps {
		steps: Vec<RouteStep>,
	},
	Ordered {
		trainers: Vec<Trainer>,
	},
	Separated {
		required: Vec<Trainer>,
		optional: Vec<Trainer>,
	},
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RouteStep {
	pub name: String,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub optional: bool,
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub choose_one: bool,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub trainers: Vec<Trainer>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub forced_wild: Vec<WildBattle>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub forced_heal: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub heal_after_each_battle: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WildBattle {
	pub name: String,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub warning_before: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub battle: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub team: Vec<Opponent>,
}

pub struct RouteStop<'a> {
	pub name: &'a str,
	pub optional: bool,
	pub choose_one: bool,
	pub trainers: Vec<(&'a Trainer, bool)>,
	pub forced_wild: &'a [WildBattle],
	pub forced_heal: Option<&'a str>,
	pub heal_after_each_battle: Option<&'a str>,
}

impl RouteStop<'_> {
	pub fn same_waypoint(&self, other: &Self) -> bool {
		self.name == other.name && self.optional == other.optional
	}
}

impl TrainerRoute {
	fn steps(&self) -> &[RouteStep] {
		match self {
			Self::Steps { steps } => steps,
			_ => &[],
		}
	}

	fn battle_ids(&self) -> impl Iterator<Item = &str> {
		self.entries()
			.filter_map(|(trainer, _)| trainer.battle.as_deref())
			.chain(self.steps().iter().flat_map(|step| {
				step.forced_wild
					.iter()
					.filter_map(|battle| battle.battle.as_deref())
			}))
	}

	pub fn entries(&self) -> impl Iterator<Item = (&Trainer, bool)> {
		let (steps, ordered, required, optional) = match self {
			Self::Steps { steps } => (steps.as_slice(), &[][..], &[][..], &[][..]),
			Self::Ordered { trainers } => (&[][..], trainers.as_slice(), &[][..], &[][..]),
			Self::Separated { required, optional } => {
				(&[][..], &[][..], required.as_slice(), optional.as_slice())
			}
		};
		steps
			.iter()
			.flat_map(|step| &step.trainers)
			.chain(ordered)
			.map(|trainer| (trainer, trainer.required))
			.chain(required.iter().map(|trainer| (trainer, true)))
			.chain(optional.iter().map(|trainer| (trainer, false)))
	}

	pub fn level_range(&self, starter: Option<&str>) -> Option<(u8, u8)> {
		let mut levels = self
			.entries()
			.flat_map(|(trainer, _)| {
				if trainer.opponent_teams.is_empty() {
					trainer.team(starter).iter().collect::<Vec<_>>()
				} else {
					trainer
						.opponent_teams
						.values()
						.flat_map(|teams| teams.values())
						.flat_map(|team| team.iter())
						.collect::<Vec<_>>()
				}
			})
			.chain(
				self.steps()
					.iter()
					.flat_map(|step| &step.forced_wild)
					.flat_map(|battle| &battle.team),
			)
			.map(|pokemon| pokemon.level);
		let first = levels.next()?;
		Some(levels.fold((first, first), |(low, high), level| {
			(low.min(level), high.max(level))
		}))
	}

	pub fn required_trainer_count(&self) -> usize {
		if let Self::Steps { steps } = self {
			return steps
				.iter()
				.filter(|step| !step.optional)
				.map(|step| {
					let required = step
						.trainers
						.iter()
						.filter(|trainer| trainer.required)
						.count();
					required + usize::from(step.choose_one && required < step.trainers.len())
				})
				.sum();
		}
		self.entries().filter(|&(_, required)| required).count()
	}

	pub fn stops(&self) -> Vec<RouteStop<'_>> {
		if let Self::Steps { steps } = self {
			return steps
				.iter()
				.map(|step| RouteStop {
					name: &step.name,
					optional: step.optional,
					choose_one: step.choose_one,
					forced_heal: step.forced_heal.as_deref(),
					heal_after_each_battle: step.heal_after_each_battle.as_deref(),
					forced_wild: &step.forced_wild,
					trainers: step
						.trainers
						.iter()
						.map(|trainer| (trainer, trainer.required))
						.collect(),
				})
				.collect();
		}
		let trainers: Vec<_> = self.entries().collect();
		trainers
			.chunk_by(|left, right| left.0.location == right.0.location)
			.map(|group| RouteStop {
				name: &group[0].0.location,
				optional: false,
				choose_one: false,
				forced_wild: &[],
				trainers: group.to_vec(),
				forced_heal: None,
				heal_after_each_battle: None,
			})
			.collect()
	}
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct BattleAura {
	pub attack: i8,
	pub defense: i8,
	pub special_attack: i8,
	pub special_defense: i8,
	pub speed: i8,
}

impl BattleAura {
	pub fn stages(self) -> [i8; 6] {
		[
			0,
			self.attack,
			self.defense,
			self.special_attack,
			self.special_defense,
			self.speed,
		]
	}

	pub fn label(self) -> String {
		let stages = self.stages();
		if stages[1] != 0 && stages[1..].iter().all(|stage| *stage == stages[1]) {
			return format!("All stats {:+}", stages[1]);
		}
		["Attack", "Defense", "Sp. Atk", "Sp. Def", "Speed"]
			.into_iter()
			.zip(stages.into_iter().skip(1))
			.filter(|&(_, stage)| stage != 0)
			.map(|(stat, stage)| format!("{stat} {stage:+}"))
			.collect::<Vec<_>>()
			.join(", ")
	}
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Opponent {
	pub species: String,
	pub level: u8,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub ability: Option<String>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub ability_choices: Vec<String>,
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub version_abilities: BTreeMap<String, String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub stats: Option<[u16; 6]>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub nature: Option<u8>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub ivs: Option<[u8; 6]>,
	#[serde(default)]
	pub ivs_random: bool,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub evs: Option<[u8; 6]>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub aura: Option<BattleAura>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub weight_hg: Option<u16>,
	#[serde(default)]
	pub moves: Vec<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub item: Option<String>,
}

impl Opponent {
	pub fn ability(&self, version: &str) -> Option<&str> {
		self.version_abilities
			.get(version)
			.map(String::as_str)
			.or(self.ability.as_deref())
	}
}

impl Game {
	pub fn load_calc(&mut self, source: &str) -> Result<(), String> {
		self.load_calc_with_overrides(source, None)
	}

	pub fn load_calc_with_overrides(
		&mut self,
		source: &str,
		overrides: Option<&str>,
	) -> Result<(), String> {
		#[derive(Deserialize)]
		struct CalcCatalog {
			#[serde(flatten)]
			data: crate::CalcData,
			#[serde(default)]
			moves: BTreeMap<String, MoveInfo>,
		}
		let CalcCatalog { mut data, moves } =
			toml::from_str(source).map_err(|error| error.to_string())?;
		if let Some(overrides) = overrides {
			Self::apply_calc_overrides(&mut data, overrides)?;
		}
		if self
			.pokedex
			.keys()
			.any(|species| !data.species.contains_key(species))
		{
			return Err(format!("Missing calculator species for {}", self.id));
		}
		self.calc = Some(data);
		self.moves.extend(moves);
		Ok(())
	}

	pub fn validate_trainer_calc_data(&self) -> Result<(), String> {
		let mut missing = Vec::new();
		let mut check = |battle: &str, team: &[Opponent]| {
			for mon in team {
				let mut fields = Vec::new();
				if !mon.ivs_random && mon.stats.is_none_or(|stats| stats.contains(&0)) {
					fields.push("stats");
				}
				if mon.nature.is_none_or(|nature| nature > 24) {
					fields.push("nature");
				}
				if !mon.ivs_random && mon.ivs.is_none_or(|ivs| ivs.iter().any(|iv| *iv > 31)) {
					fields.push("IVs");
				}
				if mon.ivs_random {
					if !matches!(self.id.as_str(), "ultra-sun" | "ultra-moon")
						|| mon.ivs.is_some()
						|| mon.stats.is_some()
					{
						fields.push("invalid variable IV record");
					}
				}
				if mon.ability(&self.id).is_none_or(str::is_empty) && mon.ability_choices.is_empty()
				{
					fields.push("ability");
				}
				if mon.evs.is_none() {
					fields.push("EVs");
				}
				if mon.evs.is_some_and(|evs| {
					evs.iter().any(|ev| *ev > 252)
						|| evs.iter().map(|ev| u16::from(*ev)).sum::<u16>() > 510
				}) {
					fields.push("invalid EVs");
				}
				if mon.moves.is_empty() {
					fields.push("moves");
				} else if mon.moves.iter().any(|name| !self.moves.contains_key(name)) {
					fields.push("unknown move");
				}
				let personal = self
					.calc
					.as_ref()
					.and_then(|calc| calc.species.get(&mon.species));
				if personal.is_none() {
					fields.push("calculator species");
				}
				if let Some(personal) = personal {
					if mon
						.ability(&self.id)
						.is_some_and(|ability| !personal.abilities.contains(&ability.to_owned()))
						|| mon
							.ability_choices
							.iter()
							.any(|ability| !personal.abilities.contains(ability))
					{
						fields.push("ability not available to species");
					}
				}
				if let (Some(stats), Some(nature), Some(ivs), Some(evs), Some(personal)) =
					(mon.stats, mon.nature, mon.ivs, mon.evs, personal)
				{
					let expected = crate::calculate_stats(
						personal.stats,
						mon.level,
						nature,
						ivs,
						evs,
						mon.species == "Shedinja",
					);
					if stats != expected {
						fields.push("stats disagree with base stats, level, nature, IVs, and EVs");
					}
				}
				if !fields.is_empty() {
					missing.push(format!("{battle} / {}: {}", mon.species, fields.join(", ")));
				}
			}
		};
		for entry in self.entries() {
			match &entry.detail {
				Detail::Battle {
					team,
					starter_teams,
					opponent_teams,
					..
				} => {
					check(&entry.id, team);
					for (starter, variant) in starter_teams {
						check(&format!("{} ({starter})", entry.id), &variant.team);
					}
					for (opponent, teams) in opponent_teams {
						for (starter, team) in teams {
							check(&format!("{} / {} ({starter})", entry.id, opponent), team);
						}
					}
				}
				Detail::AreaLock { route, .. } | Detail::SideArea { route } => {
					for (trainer, _) in route.entries() {
						check(&format!("{} / {}", entry.id, trainer.name), &trainer.team);
						for (starter, team) in &trainer.starter_teams {
							check(
								&format!("{} / {} ({starter})", entry.id, trainer.name),
								team,
							);
						}
						for (opponent, teams) in &trainer.opponent_teams {
							for (starter, team) in teams {
								check(
									&format!(
										"{} / {} / {} ({starter})",
										entry.id, trainer.name, opponent
									),
									team,
								);
							}
						}
					}
				}
				Detail::Encounter { .. } => {}
			}
		}
		if missing.is_empty() {
			Ok(())
		} else {
			Err(format!(
				"{} has {} trainer Pokémon with incomplete or invalid calculator data:\n{}",
				self.id,
				missing.len(),
				missing.join("\n")
			))
		}
	}
	fn apply_calc_overrides(calc: &mut crate::CalcData, source: &str) -> Result<(), String> {
		#[derive(Deserialize)]
		struct Override {
			stats: Option<[u8; 6]>,
			abilities: Option<Vec<String>>,
		}
		#[derive(Deserialize)]
		struct Overrides {
			species: BTreeMap<String, Override>,
			#[serde(default)]
			forms: BTreeMap<String, crate::damage::Personal>,
		}
		let overrides: Overrides = toml::from_str(source).map_err(|error| error.to_string())?;
		for (name, update) in overrides.species {
			let personal = calc
				.species
				.get_mut(&name)
				.ok_or_else(|| format!("Unknown calculator species {name}"))?;
			if let Some(stats) = update.stats {
				personal.stats = stats;
			}
			if let Some(abilities) = update.abilities {
				personal.abilities = abilities;
			}
		}
		for (name, form) in overrides.forms {
			if form.form == 0
				|| !calc
					.species
					.values()
					.any(|base| base.id == form.id && base.form == 0)
				|| calc.species.contains_key(&name)
			{
				return Err(format!("Invalid calculator form {name}"));
			}
			calc.species.insert(name, form);
		}
		Ok(())
	}
	pub fn from_toml(source: &str) -> Result<Self, String> {
		Self::load(source, None)
	}

	pub fn from_toml_version(source: &str, id: &str, name: &str) -> Result<Self, String> {
		Self::load(source, Some((id, name)))
	}

	fn load(source: &str, version: Option<(&str, &str)>) -> Result<Self, String> {
		let mut game: Self = toml::from_str(source).map_err(|error| error.to_string())?;
		if let Some((id, name)) = version {
			game.id = id.into();
			game.name = name.into();
		}
		game.load_evolutions()?;
		for stage in &mut game.stages {
			stage
				.entries
				.retain(|entry| entry.version.as_ref().is_none_or(|v| v == &game.id));
			for entry in &mut stage.entries {
				if let Detail::Encounter {
					suggestions,
					version_suggestions,
					..
				} = &mut entry.detail
					&& let Some(selected) = version_suggestions.remove(&game.id)
				{
					*suggestions = selected;
				}
			}
		}
		game.stages.retain(|stage| !stage.entries.is_empty());
		let mut ids = BTreeSet::new();
		let mut linked_battles = BTreeSet::new();
		let mut encounter_areas = BTreeSet::new();
		if game.id.trim().is_empty() || game.name.trim().is_empty() || game.stages.is_empty() {
			return Err("A game needs an ID, name, and progression stages".into());
		}
		for entry in game.entries() {
			if entry.id.trim().is_empty()
				|| !ids.insert(&entry.id)
				|| (!matches!(entry.detail, Detail::AreaLock { .. })
					&& entry.name.trim().is_empty())
			{
				return Err(format!(
					"Missing or duplicate entry ID or name: {}",
					entry.id
				));
			}
			match &entry.detail {
				Detail::Encounter { area, starter, .. } => {
					if area.trim().is_empty() || !encounter_areas.insert((area, starter)) {
						return Err(format!("Duplicate or missing encounter area: {area}"));
					}
				}
				Detail::Battle {
					team,
					participants,
					starter_teams,
					opponent_teams,
					..
				} if (opponent_teams.is_empty() && team.is_empty())
					|| (!opponent_teams.is_empty()
						&& (!team.is_empty()
							|| !starter_teams.is_empty()
							|| !participants.is_empty()
							|| !valid_opponent_teams(opponent_teams)))
					|| !valid_team(team)
					|| !valid_participants(participants, team.len(), None)
					|| starter_teams
						.values()
						.any(|plan| plan.team.is_empty() || !valid_team(&plan.team)) =>
				{
					return Err(format!("Invalid battle team: {}", entry.id));
				}
				Detail::AreaLock { scope, .. } if !scope.valid() => {
					return Err(format!(
						"Missing area lock location or endpoint: {}",
						entry.id
					));
				}
				Detail::AreaLock {
					route: TrainerRoute::Steps { steps },
					..
				}
				| Detail::SideArea {
					route: TrainerRoute::Steps { steps },
				} if steps.iter().any(|step| {
					step.name.trim().is_empty()
						|| step.forced_wild.iter().any(|battle| {
							battle.name.trim().is_empty()
								|| battle.team.is_empty()
								|| !valid_team(&battle.team)
						})
				}) =>
				{
					return Err(format!("Invalid route stop: {}", entry.id));
				}
				Detail::AreaLock { route, .. } | Detail::SideArea { route }
					if route.entries().any(|(trainer, required)| {
						let variant_teams = &trainer.opponent_teams;
						let invalid_variants = !variant_teams.is_empty()
							&& (!trainer.team.is_empty()
								|| !trainer.starter_teams.is_empty()
								|| !trainer.participants.is_empty()
								|| !valid_opponent_teams(variant_teams));
						invalid_variants
							|| (variant_teams.is_empty() && trainer.team.is_empty())
							|| !valid_team(&trainer.team)
							|| !valid_participants(
								&trainer.participants,
								trainer.team.len(),
								Some(required),
							)
							|| (trainer.can_fight_singly
								&& (!matches!(
									trainer.format,
									Some(BattleFormat::Double | BattleFormat::Multi)
								) || trainer.participants.len() != 2
									|| trainer.participants[0].name
										== trainer.participants[1].name))
							|| trainer.starter_teams.values().any(|team| !valid_team(team))
					}) =>
				{
					return Err(format!("Invalid trainer team: {}", entry.id));
				}
				Detail::AreaLock { route, .. } | Detail::SideArea { route } => {
					for battle in route.battle_ids() {
						if !linked_battles.insert(battle)
							|| !game.entry(battle).is_some_and(|battle| {
								matches!(
									battle.detail,
									Detail::Battle {
										kind: BattleKind::Story | BattleKind::Champion,
										..
									}
								)
							}) {
							return Err(format!(
								"Invalid battle {battle} in area lock {}",
								entry.id
							));
						}
					}
				}
				_ => {}
			}
		}
		if game.entries().next().is_none() {
			return Err("A game needs at least one progression entry".into());
		}
		Ok(game)
	}

	pub fn entries(&self) -> impl Iterator<Item = &Entry> {
		self.stages.iter().flat_map(|stage| &stage.entries)
	}

	pub fn entry(&self, id: &str) -> Option<&Entry> {
		self.entries().find(|entry| entry.id == id)
	}

	pub fn is_kanto_sequence_entry(&self, id: &str) -> bool {
		self.stages
			.iter()
			.any(|stage| stage.kanto && stage.entries.iter().any(|entry| entry.id == id))
	}

	pub fn containing_lock(&self, battle: &str) -> Option<&str> {
		self.entries().find_map(|entry| match &entry.detail {
			Detail::AreaLock { route, .. } if route.battle_ids().any(|id| id == battle) => {
				Some(entry.id.as_str())
			}
			_ => None,
		})
	}

	pub fn pokemon(&self, species: &str) -> Option<&SpeciesInfo> {
		self.pokedex.get(species).or_else(|| {
			let key = species_key(species);
			self.pokedex
				.iter()
				.find(|(name, _)| species_key(name) == key)
				.map(|(_, info)| info)
		})
	}

	pub fn pokemon_id(&self, species: &str) -> Option<u16> {
		self.pokemon(species).map(SpeciesInfo::id)
	}

	pub fn load_learnsets(&mut self, source: &str) -> Result<(), String> {
		let mut data: LearnsetData = toml::from_str(source).map_err(|error| error.to_string())?;
		if let Some(name) = data
			.learnsets
			.values()
			.flat_map(|moves| moves.keys())
			.find(|name| !self.moves.contains_key(*name))
		{
			return Err(format!("Missing move data for {name}"));
		}
		data.learnsets.retain(|species, moves| {
			moves.retain(|_, methods| !methods.is_empty());
			self.pokedex.contains_key(species) && !moves.is_empty()
		});
		self.learnsets = data.learnsets;
		Ok(())
	}

	pub fn load_moves(&mut self, source: &str) -> Result<(), String> {
		#[derive(Deserialize)]
		struct MoveData {
			moves: BTreeMap<String, MoveInfo>,
		}
		let data: MoveData = toml::from_str(source).map_err(|error| error.to_string())?;
		self.moves.extend(data.moves);
		Ok(())
	}

	pub fn load_encounter_tables(&mut self, source: &str) -> Result<(), String> {
		self.encounter_tables = serde_json::from_str(source).map_err(|error| error.to_string())?;
		Ok(())
	}

	pub fn encounter_tables_for_area<'a>(
		&'a self,
		area: &str,
	) -> impl Iterator<Item = (&'a String, &'a BTreeMap<String, Vec<EncounterSlot>>)> + 'a {
		let source = match area {
			"The Old Chateau" => "Old Chateau",
			"The Lost Tower" => "Lost Tower",
			"Ruin Maniac's Cave" => "Ruin Maniac Cave",
			"Ruin Maniac's Tunnel" => "Maniac Tunnel",
			_ => area,
		};
		let prefix = format!("{source} (");
		let named_section = format!("{source} —");
		let source = source.to_owned();
		self.encounter_tables.iter().filter(move |(location, _)| {
			location.as_str() == source
				|| location.starts_with(&prefix)
				|| location.starts_with(&named_section)
		})
	}

	pub fn learn_methods(&self, species: &str, move_name: &str) -> Option<&[String]> {
		let species = self.learnsets.get(species).or_else(|| {
			let wanted = species_key(species);
			self.learnsets
				.iter()
				.find(|(name, _)| species_key(name) == wanted)
				.map(|(_, moves)| moves)
		})?;
		species.get(move_name).map(Vec::as_slice)
	}

	fn load_evolutions(&mut self) -> Result<(), String> {
		static DATA: OnceLock<Result<EvolutionData, toml::de::Error>> = OnceLock::new();
		let data = DATA
			.get_or_init(|| toml::from_str(include_str!("../../data/evolutions.toml")))
			.as_ref()
			.map_err(|error| error.to_string())?;
		let version = data.versions.get(&self.id);
		for (species, defaults) in &data.evolutions {
			if self.evolutions.contains_key(species) || !self.pokedex.contains_key(species) {
				continue;
			}
			let options: Vec<_> = version
				.and_then(|overrides| overrides.get(species))
				.unwrap_or(defaults)
				.iter()
				.filter(|target| self.pokedex.contains_key(*target))
				.cloned()
				.collect();
			if !options.is_empty() {
				self.evolutions.insert(species.clone(), options);
			}
		}
		static METHODS: OnceLock<Result<EvolutionMethodData, toml::de::Error>> = OnceLock::new();
		let methods = METHODS
			.get_or_init(|| toml::from_str(include_str!("../../data/evolution-methods.toml")))
			.as_ref()
			.map_err(|error| error.to_string())?;
		let overrides = methods.generations.get(&self.generation.to_string());
		for target in self.evolutions.values().flatten() {
			if let Some(method) = overrides
				.and_then(|methods| methods.get(target))
				.or_else(|| methods.methods.get(target))
			{
				self.evolution_methods
					.insert(target.clone(), method.clone());
			}
		}
		Ok(())
	}

	pub fn evolution_method(&self, species: &str) -> Option<&str> {
		self.evolution_methods.get(species).map(String::as_str)
	}

	pub fn evolution_options(&self, species: &str) -> &[String] {
		let options = self.evolutions.get(species).or_else(|| {
			let key = species_key(species);
			self.evolutions
				.iter()
				.find(|(name, _)| species_key(name) == key)
				.map(|(_, options)| options)
		});
		options.map_or(&[], Vec::as_slice)
	}
}

pub fn species_key(name: &str) -> String {
	name.chars()
		.flat_map(char::to_lowercase)
		.filter_map(|ch| match ch {
			'♀' => Some('f'),
			'♂' => Some('m'),
			ch if ch.is_alphanumeric() => Some(ch),
			_ => None,
		})
		.collect()
}

fn valid_team(team: &[Opponent]) -> bool {
	team.iter().all(|mon| {
		!mon.species.trim().is_empty()
			&& (1..=100).contains(&mon.level)
			&& (mon.ability_choices.is_empty() || mon.ability.is_none())
			&& mon
				.ability_choices
				.iter()
				.all(|ability| !ability.trim().is_empty())
	})
}

fn valid_opponent_teams(teams: &BTreeMap<String, BTreeMap<String, Vec<Opponent>>>) -> bool {
	let Some(starters) = teams.values().next() else {
		return false;
	};
	teams.len() >= 2
		&& !starters.is_empty()
		&& teams.iter().all(|(opponent, variants)| {
			!opponent.trim().is_empty()
				&& variants.keys().eq(starters.keys())
				&& variants
					.values()
					.all(|team| !team.is_empty() && valid_team(team))
		})
}

fn valid_participants(
	participants: &[BattleParticipant],
	team_size: usize,
	required: Option<bool>,
) -> bool {
	participants.is_empty()
		|| (participants.len() >= 2
			&& participants
				.iter()
				.all(|person| !person.slots.is_empty() && !person.name.trim().is_empty())
			&& (participants.iter().all(|person| person.required.is_none())
				|| (participants.iter().all(|person| person.required.is_some())
					&& required.is_none_or(|flag| {
						participants
							.iter()
							.any(|person| person.required == Some(true))
							== flag
					})))
			&& {
				let mut slots: Vec<usize> = participants
					.iter()
					.flat_map(|person| person.slots.iter().copied())
					.collect();
				slots.sort_unstable();
				slots == (0..team_size).collect::<Vec<_>>()
			})
}
