// Adapted from the Pokémon Showdown Damage Calculator by Honko and contributors.
// See core/LICENSE.smogon-damage-calc and THIRD_PARTY_NOTICES.md.
use crate::{Game, MoveCategory};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const NATURES: [&str; 25] = [
	"Hardy", "Lonely", "Brave", "Adamant", "Naughty", "Bold", "Docile", "Relaxed", "Impish", "Lax",
	"Timid", "Hasty", "Serious", "Jolly", "Naive", "Modest", "Mild", "Quiet", "Bashful", "Rash",
	"Calm", "Gentle", "Sassy", "Careful", "Quirky",
];

pub fn hidden_power(ivs: [u8; 6]) -> (&'static str, u8) {
	let bits = |shift| {
		[0, 1, 2, 5, 3, 4]
			.iter()
			.enumerate()
			.fold(0, |bits, (i, index)| {
				bits | (usize::from(ivs[*index] >> shift & 1u8) << i)
			})
	};
	let element = [
		"Fighting", "Flying", "Poison", "Ground", "Rock", "Bug", "Ghost", "Steel", "Fire", "Water",
		"Grass", "Electric", "Psychic", "Ice", "Dragon", "Dark",
	][bits(0) * 15 / 63];
	(element, (30 + bits(1) * 40 / 63) as u8)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CalcData {
	pub species: BTreeMap<String, Personal>,
	pub move_names: Vec<String>,
	pub item_names: Vec<String>,
	#[serde(default)]
	pub ability_names: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Personal {
	pub stats: [u8; 6],
	pub growth: Growth,
	pub id: u16,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub types: Vec<String>,
	#[serde(default, skip_serializing_if = "is_zero")]
	pub form: u8,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub abilities: Vec<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub weight_hg: Option<u16>,
}

fn is_zero(value: &u8) -> bool {
	*value == 0
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Growth {
	Fast,
	MediumFast,
	MediumSlow,
	Slow,
	Erratic,
	Fluctuating,
}

impl Growth {
	pub fn experience(self, level: u8) -> u32 {
		let n = i32::from(level);
		let cube = n.pow(3);
		if n <= 1 {
			return 0;
		}
		match self {
			Self::Fast => 4 * cube / 5,
			Self::MediumFast => cube,
			Self::MediumSlow => 6 * cube / 5 - 15 * n * n + 100 * n - 140,
			Self::Slow => 5 * cube / 4,
			Self::Erratic if n <= 50 => cube * (100 - n) / 50,
			Self::Erratic if n <= 68 => cube * (150 - n) / 100,
			Self::Erratic if n <= 98 => cube * ((1911 - 10 * n) / 3) / 500,
			Self::Erratic => cube * (160 - n) / 100,
			Self::Fluctuating if n <= 15 => cube * ((n + 1) / 3 + 24) / 50,
			Self::Fluctuating if n <= 36 => cube * (n + 14) / 50,
			Self::Fluctuating => cube * (n / 2 + 32) / 50,
		}
		.max(0) as u32
	}

	pub fn level(self, experience: u32) -> u8 {
		(1..=100)
			.rev()
			.find(|&level| self.experience(level) <= experience)
			.unwrap_or(1)
	}
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CalcSet {
	#[serde(default)]
	pub save_id: String,
	#[serde(default)]
	pub met_location: String,
	#[serde(default)]
	pub hatched: bool,
	#[serde(default)]
	pub fainted: bool,
	pub species: String,
	pub nickname: String,
	pub level: u8,
	pub types: Vec<String>,
	pub nature: u8,
	pub ivs: [u8; 6],
	pub evs: [u8; 6],
	pub ability: String,
	pub item: String,
	pub moves: Vec<String>,
	pub stats: [u16; 6],
	pub current_hp: u16,
	pub friendship: u8,
	pub weight_hg: Option<u16>,
	pub source: String,
}

impl CalcSet {
	pub fn new(game: &Game, species: &str, level: u8) -> Option<Self> {
		let personal = game.calc.as_ref()?.species.get(species)?;
		let types = game
			.pokemon(species)
			.map_or(personal.types.as_slice(), |info| info.types())
			.to_vec();
		let stats = calculate_stats(
			personal.stats,
			level,
			0,
			[31; 6],
			[0; 6],
			species == "Shedinja",
		);
		Some(Self {
			save_id: String::new(),
			met_location: String::new(),
			hatched: false,
			fainted: false,
			species: species.into(),
			nickname: String::new(),
			level,
			types,
			nature: 0,
			ivs: [31; 6],
			evs: [0; 6],
			ability: personal.abilities.first().cloned().unwrap_or_default(),
			item: String::new(),
			moves: Vec::new(),
			stats,
			current_hp: stats[0],
			friendship: 255,
			weight_hg: personal.weight_hg,
			source: String::new(),
		})
	}
}

/// Stats are in display order: HP, Attack, Defense, Sp. Atk, Sp. Def, Speed.
pub fn calculate_stats(
	base: [u8; 6],
	level: u8,
	nature: u8,
	ivs: [u8; 6],
	evs: [u8; 6],
	shedinja: bool,
) -> [u16; 6] {
	let level = u32::from(level.clamp(1, 100));
	let order = [1, 2, 5, 3, 4];
	std::array::from_fn(|i| {
		let value = (2 * u32::from(base[i]) + u32::from(ivs[i].min(31)) + u32::from(evs[i] / 4))
			* level
			/ 100;
		if i == 0 {
			return if shedinja {
				1
			} else {
				(value + level + 10) as u16
			};
		}
		let up = order[usize::from(nature.min(24) / 5)];
		let down = order[usize::from(nature.min(24) % 5)];
		let modifier = 100 + (if i == up { 10 } else { 0 }) - (if i == down { 10 } else { 0 });
		((value + 5) * modifier / 100) as u16
	})
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Weather {
	#[default]
	None,
	Sun,
	Rain,
	Sand,
	Hail,
}

#[derive(Debug, Default)]
pub struct DamageOptions {
	pub critical: bool,
	pub burned: bool,
	pub reflect: bool,
	pub light_screen: bool,
	pub doubles: bool,
	pub spread: bool,
	pub attacker_stages: [i8; 6],
	pub defender_stages: [i8; 6],
	pub weather: Weather,
	pub power: Option<u16>,
	pub hits: Option<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Damage {
	pub rolls: [u32; 16],
	pub max_hp: u16,
	pub effectiveness: u8,
	pub hits: (u8, u8),
	pub attack_stat: usize,
	pub defense_stat: usize,
	pub element: String,
	pub base_power: u16,
	pub weather: Weather,
	pub critical: bool,
	pub burned: bool,
	pub screened: bool,
	pub attack_stage: i8,
	pub defense_stage: i8,
	pub attacker_item: Option<String>,
	pub attacker_ability: Option<String>,
	pub defender_item: Option<String>,
	pub defender_ability: Option<String>,
}

impl Damage {
	pub fn recoil_range(
		&self,
		move_name: &str,
		generation: u8,
		attacker: &CalcSet,
		defender: &CalcSet,
	) -> Option<(u32, u32)> {
		let low = self.rolls[0].saturating_mul(u32::from(self.hits.0));
		let high = self.rolls[15].saturating_mul(u32::from(self.hits.1));
		if high == 0 || defender.current_hp == 0 {
			return None;
		}
		let name = key(move_name);
		let max_hp = u32::from(attacker.stats[0].max(1));
		if matches!(name.as_str(), "struggle" if generation >= 4) {
			let recoil = (max_hp / 4).max(1);
			return Some((recoil, recoil));
		}
		if matches!(name.as_str(), "mindblown" | "steelbeam" | "chloroblast") {
			let recoil = max_hp.div_ceil(2);
			return Some((recoil, recoil));
		}
		let denominator = match name.as_str() {
			"struggle" if generation <= 3 => 2,
			"headsmash" | "lightofruin" => 2,
			"doubleedge" if generation <= 2 => 4,
			"doubleedge" | "bravebird" | "flareblitz" | "volttackle" | "woodhammer"
			| "wavecrash" => 3,
			"takedown" | "submission" | "headcharge" | "wildcharge" => 4,
			_ => return None,
		};
		let ability = key(&attacker.ability);
		if name != "struggle" && matches!(ability.as_str(), "rockhead" | "magicguard") {
			return None;
		}
		let taken = u32::from(defender.current_hp);
		Some((
			(low.min(taken) / denominator).max(1),
			(high.min(taken) / denominator).max(1),
		))
	}

	pub fn knockout_probabilities(&self, current_hp: u16, recovery: usize) -> [f64; 9] {
		let max_hp = usize::from(self.max_hp);
		let mut attack = vec![0.0; max_hp + 1];
		attack[0] = 1.0;
		for _ in 0..self.hits.0 {
			let mut next = vec![0.0; max_hp + 1];
			for (total, probability) in attack.iter().copied().enumerate().filter(|(_, p)| *p > 0.0)
			{
				for roll in self.rolls {
					next[(total + roll as usize).min(max_hp)] += probability / 16.0;
				}
			}
			attack = next;
		}
		let rolls: Vec<_> = attack
			.into_iter()
			.enumerate()
			.filter(|(_, chance)| *chance > 0.0)
			.collect();
		let mut health = vec![0.0; max_hp + 1];
		health[usize::from(current_hp.min(self.max_hp))] = 1.0;
		let mut knocked_out = 0.0;
		std::array::from_fn(|_| {
			let mut next = vec![0.0; max_hp + 1];
			for (hp, chance) in health.iter().copied().enumerate().filter(|(_, p)| *p > 0.0) {
				for (amount, roll_chance) in &rolls {
					let probability = chance * roll_chance;
					if *amount >= hp {
						knocked_out += probability;
					} else {
						next[(hp - amount + recovery).min(max_hp)] += probability;
					}
				}
			}
			health = next;
			knocked_out
		})
	}
}

fn key(name: &str) -> String {
	crate::species_key(name)
}

fn chart(attack: &str, defense: &str) -> u8 {
	let (weak, resist, immune): (&[&str], &[&str], &[&str]) = match attack {
		"normal" => (&[], &["rock", "steel"], &["ghost"]),
		"fire" => (
			&["grass", "ice", "bug", "steel"],
			&["fire", "water", "rock", "dragon"],
			&[],
		),
		"water" => (
			&["fire", "ground", "rock"],
			&["water", "grass", "dragon"],
			&[],
		),
		"electric" => (
			&["water", "flying"],
			&["electric", "grass", "dragon"],
			&["ground"],
		),
		"grass" => (
			&["water", "ground", "rock"],
			&[
				"fire", "grass", "poison", "flying", "bug", "dragon", "steel",
			],
			&[],
		),
		"ice" => (
			&["grass", "ground", "flying", "dragon"],
			&["fire", "water", "ice", "steel"],
			&[],
		),
		"fighting" => (
			&["normal", "ice", "rock", "dark", "steel"],
			&["poison", "flying", "psychic", "bug"],
			&["ghost"],
		),
		"poison" => (
			&["grass"],
			&["poison", "ground", "rock", "ghost"],
			&["steel"],
		),
		"ground" => (
			&["fire", "electric", "poison", "rock", "steel"],
			&["grass", "bug"],
			&["flying"],
		),
		"flying" => (
			&["grass", "fighting", "bug"],
			&["electric", "rock", "steel"],
			&[],
		),
		"psychic" => (&["fighting", "poison"], &["psychic", "steel"], &["dark"]),
		"bug" => (
			&["grass", "psychic", "dark"],
			&["fire", "fighting", "poison", "flying", "ghost", "steel"],
			&[],
		),
		"rock" => (
			&["fire", "ice", "flying", "bug"],
			&["fighting", "ground", "steel"],
			&[],
		),
		"ghost" => (&["psychic", "ghost"], &["dark", "steel"], &["normal"]),
		"dragon" => (&["dragon"], &["steel"], &[]),
		"dark" => (&["psychic", "ghost"], &["fighting", "dark", "steel"], &[]),
		"steel" => (
			&["ice", "rock"],
			&["fire", "water", "electric", "steel"],
			&[],
		),
		_ => (&[], &[], &[]),
	};
	if immune.contains(&defense) {
		0
	} else if weak.contains(&defense) {
		4
	} else if resist.contains(&defense) {
		1
	} else {
		2
	}
}

fn boost(stat: u64, stage: i8) -> u64 {
	let stage = stage.clamp(-6, 6);
	if stage >= 0 {
		stat * (2 + stage as u64) / 2
	} else {
		stat * 2 / (2 + u64::from(stage.unsigned_abs()))
	}
}

fn round_ratio(value: u64, numerator: u64, denominator: u64) -> u64 {
	(value * numerator + (denominator - 1) / 2) / denominator
}

pub fn calculate_damage(
	game: &Game,
	attacker: &CalcSet,
	defender: &CalcSet,
	move_name: &str,
	options: &DamageOptions,
) -> Result<Damage, &'static str> {
	let data = game.moves.get(move_name).ok_or("Move data unavailable")?;
	let name = key(move_name);
	let a = key(&attacker.ability);
	let d = key(&defender.ability);
	let item = key(&attacker.item);
	let target_item = key(&defender.item);
	let gen3 = game.generation == 3;
	let hp = defender.stats[0].max(1);
	let mut element = data.element.to_ascii_lowercase();
	let mut power = options.power.or(data.power.map(u16::from)).unwrap_or(0);
	if matches!(data.category, MoveCategory::Status) && !matches!(name.as_str(), "naturepower") {
		return Err("Status move");
	}
	let hp_ratio = u32::from(attacker.current_hp.min(attacker.stats[0])) * 48
		/ u32::from(attacker.stats[0].max(1));
	let weather = if ["cloudnine", "airlock"]
		.iter()
		.any(|ability| *ability == a || *ability == d)
	{
		Weather::None
	} else {
		options.weather
	};
	match name.as_str() {
		"hiddenpower" => {
			let (kind, strength) = hidden_power(attacker.ivs);
			element = kind.to_ascii_lowercase();
			power = options
				.power
				.unwrap_or(if game.generation >= 6 { 60 } else { u16::from(strength) });
		}
		"weatherball" if weather != Weather::None => {
			element = match weather {
				Weather::Sun => "fire",
				Weather::Rain => "water",
				Weather::Sand => "rock",
				Weather::Hail => "ice",
				Weather::None => "normal",
			}
			.into();
			power = options.power.unwrap_or(if gen3 { 50 } else { 100 });
		}
		"return" => {
			power = options
				.power
				.unwrap_or((u16::from(attacker.friendship) * 10 / 25).max(1))
		}
		"frustration" => {
			power = options
				.power
				.unwrap_or((u16::from(255 - attacker.friendship) * 10 / 25).max(1))
		}
		"eruption" | "waterspout" => {
			power = options.power.unwrap_or(
				(u32::from(attacker.current_hp) * 150 / u32::from(attacker.stats[0].max(1)))
					.clamp(1, 150) as u16,
			)
		}
		"flail" | "reversal" => {
			power = options.power.unwrap_or(match hp_ratio {
				0..=1 => 200,
				2..=4 => 150,
				5..=9 => 100,
				10..=16 => 80,
				17..=32 => 40,
				_ => 20,
			})
		}
		"lowkick" | "grassknot" if options.power.is_none() => {
			power = match defender
				.weight_hg
				.ok_or("Enter base power for this weight-based move")?
			{
				0..=99 => 20,
				100..=249 => 40,
				250..=499 => 60,
				500..=999 => 80,
				1000..=1999 => 100,
				_ => 120,
			};
		}
		"gyroball" => {
			power = options.power.unwrap_or(
				(25 * u32::from(defender.stats[5]) / u32::from(attacker.stats[5].max(1)) + 1)
					.min(150) as u16,
			)
		}
		"electroball" => {
			power = options
				.power
				.unwrap_or(match attacker.stats[5] / defender.stats[5].max(1) {
					0 => 40,
					1 => 60,
					2 => 80,
					3 => 120,
					_ => 150,
				})
		}
		"acrobatics" if item.is_empty() && options.power.is_none() => {
			power = power.saturating_mul(2);
		}
		"facade" if options.burned => power = power.saturating_mul(2),
		"naturalgift" | "fling" | "magnitude" | "trumpcard" | "spitup" | "rollout" | "iceball"
		| "present" | "beatup" | "storedpower" | "punishment" | "crushgrip" | "wringout"
		| "heavyslam" | "heatslam" | "grasspledge" | "firepledge" | "waterpledge"
		| "triplekick" | "furycutter" | "assurance" | "brine" | "payback" | "avalanche"
		| "revenge"
			if options.power.is_none() =>
		{
			return Err("Enter base power for this move’s conditions");
		}
		_ => {}
	}
	let physical = if gen3 {
		matches!(
			element.as_str(),
			"normal"
				| "fighting"
				| "flying"
				| "poison"
				| "ground"
				| "rock"
				| "bug"
				| "ghost"
				| "steel"
		)
	} else {
		matches!(data.category, MoveCategory::Physical)
	};
	let mut effectiveness = 4;
	for kind in &defender.types {
		let kind = kind.to_ascii_lowercase();
		let modifier = if a == "scrappy"
			&& kind == "ghost"
			&& matches!(element.as_str(), "normal" | "fighting")
		{
			2
		} else {
			chart(&element, &kind)
		};
		effectiveness = effectiveness * modifier / 2;
	}
	let type_immune = effectiveness == 0;
	let mold_breaker = matches!(a.as_str(), "moldbreaker" | "turboblaze" | "teravolt");
	let d = if mold_breaker { "" } else { d.as_str() };
	let ability_immune = match element.as_str() {
		"ground" => d == "levitate" || target_item == "airballoon",
		"fire" => d == "flashfire",
		"water" => matches!(d, "waterabsorb" | "stormdrain" | "dryskin"),
		"electric" => {
			matches!(d, "voltabsorb" | "lightningrod" | "motordrive")
				&& (d != "lightningrod" || !gen3)
		}
		"grass" => d == "sapsipper",
		_ => false,
	};
	if ability_immune || (d == "wonderguard" && effectiveness <= 4) {
		effectiveness = 0;
	}
	let mut hits = match name.as_str() {
		"doublekick" | "doublehit" | "duelchop" | "twineedle" | "bonemerang" => (2, 2),
		"armthrust" | "barrage" | "bonerush" | "bulletseed" | "cometpunch" | "doubleslap"
		| "furyswipes" | "furyattack" | "iciclespear" | "pinmissile" | "rockblast"
		| "spikecannon" | "tailslap" => {
			if a == "skilllink" {
				(5, 5)
			} else {
				(2, 5)
			}
		}
		_ => (1, 1),
	};
	if let Some(count) = options.hits {
		let count = count.clamp(hits.0, hits.1);
		hits = (count, count);
	}
	let attack_index = if physical { 1 } else { 3 };
	let defense_index =
		if physical || matches!(name.as_str(), "psyshock" | "psystrike" | "secretsword") {
			2
		} else {
			4
		};
	let crit = options.critical && !matches!(d, "shellarmor" | "battlearmor");
	let attacker_stage = if name == "foulplay" {
		options.defender_stages[attack_index]
	} else {
		options.attacker_stages[attack_index]
	};
	let defender_stage = options.defender_stages[defense_index];
	let attack_stage = if d == "unaware" || (crit && attacker_stage < 0) {
		0
	} else {
		attacker_stage
	};
	let defense_stage = if a == "unaware" || (crit && defender_stage > 0) {
		0
	} else {
		defender_stage
	};
	let burned = physical && options.burned && a != "guts";
	let screen = (if physical {
		options.reflect
	} else {
		options.light_screen
	}) && !crit
		&& a != "infiltrator";
	let result = |rolls| {
		Ok(Damage {
			rolls,
			max_hp: hp,
			effectiveness,
			hits,
			attack_stat: attack_index,
			defense_stat: defense_index,
			element: element.clone(),
			base_power: if name == "weatherball"
				&& gen3
				&& weather != Weather::None
				&& options.power.is_none()
			{
				power * 2
			} else {
				power
			},
			weather,
			critical: crit,
			burned,
			screened: screen,
			attack_stage,
			defense_stage,
			attacker_item: None,
			attacker_ability: None,
			defender_item: None,
			defender_ability: None,
		})
	};
	if effectiveness == 0 {
		let mut damage = result([0; 16])?;
		if !type_immune && (ability_immune || d == "wonderguard") {
			if element == "ground" && target_item == "airballoon" && d != "levitate" {
				damage.defender_item = Some(defender.item.clone());
			} else {
				damage.defender_ability = Some(defender.ability.clone());
			}
		}
		return Ok(damage);
	}
	let fixed = match name.as_str() {
		"sonicboom" => Some(20),
		"dragonrage" => Some(40),
		"nightshade" | "seismictoss" => Some(u32::from(attacker.level)),
		"superfang" => Some(u32::from(defender.current_hp / 2).max(1)),
		"endeavor" => Some(u32::from(
			defender.current_hp.saturating_sub(attacker.current_hp),
		)),
		"finalgambit" => Some(u32::from(attacker.current_hp)),
		"sheercold" | "fissure" | "guillotine" | "horndrill" | "counter" | "mirrorcoat"
		| "metalburst" | "bide" | "psywave" => {
			return Err("This move uses a separate damage mechanic");
		}
		_ => None,
	};
	if let Some(amount) = fixed {
		return result([amount; 16]);
	}
	if power == 0 {
		return Err("Enter base power for this move");
	}

	let stat_owner = if name == "foulplay" {
		defender
	} else {
		attacker
	};
	let mut attack = u64::from(stat_owner.stats[attack_index]);
	let mut defense = u64::from(defender.stats[defense_index]);
	if !gen3 {
		attack = boost(attack, attack_stage);
		defense = boost(defense, defense_stage);
	}

	if physical && matches!(a.as_str(), "hugepower" | "purepower") {
		attack *= 2;
	}
	if physical && (a == "hustle" || (a == "guts" && options.burned) || item == "choiceband") {
		attack = round_ratio(attack, 3, 2);
	}
	if !physical
		&& (item == "choicespecs"
			|| (a == "solarpower" && weather == Weather::Sun)
			|| (item == "souldew" && matches!(attacker.species.as_str(), "Latias" | "Latios")))
	{
		attack = round_ratio(attack, 3, 2);
	}
	if !physical
		&& target_item == "souldew"
		&& matches!(defender.species.as_str(), "Latias" | "Latios")
	{
		defense = round_ratio(defense, 3, 2);
	}
	if gen3 && matches!(name.as_str(), "explosion" | "selfdestruct") {
		defense /= 2;
	}
	if !gen3
		&& weather == Weather::Sand
		&& defense_index == 4
		&& defender.types.iter().any(|kind| kind == "Rock")
	{
		defense = round_ratio(defense, 3, 2);
	}
	if !gen3 && target_item == "eviolite" {
		defense = round_ratio(defense, 3, 2);
	}
	if (key(&attacker.species) == "pikachu" && item == "lightball" && (!gen3 || !physical))
		|| (physical
			&& item == "thickclub"
			&& matches!(key(&attacker.species).as_str(), "cubone" | "marowak"))
		|| (!physical && item == "deepseatooth" && key(&attacker.species) == "clamperl")
	{
		attack *= 2;
	}
	if (!physical && target_item == "deepseascale" && key(&defender.species) == "clamperl")
		|| (defense_index == 2 && target_item == "metalpowder" && key(&defender.species) == "ditto")
	{
		defense *= 2;
	}

	let mut effective_power = u64::from(power);
	let boost_type = match item.as_str() {
		"charcoal" | "flameplate" => "fire",
		"mysticwater" | "splashplate" | "seaincense" | "waveincense" => "water",
		"magnet" | "zapplate" => "electric",
		"miracleseed" | "meadowplate" | "roseincense" => "grass",
		"nevermeltice" | "icicleplate" => "ice",
		"blackbelt" | "fistplate" => "fighting",
		"poisonbarb" | "toxicplate" => "poison",
		"softsand" | "earthplate" => "ground",
		"sharpbeak" | "skyplate" => "flying",
		"twistedspoon" | "mindplate" | "oddincense" => "psychic",
		"silverpowder" | "insectplate" => "bug",
		"hardstone" | "stoneplate" | "rockincense" => "rock",
		"spelltag" | "spookyplate" => "ghost",
		"dragonfang" | "dracoplate" => "dragon",
		"blackglasses" | "dreadplate" => "dark",
		"metalcoat" | "ironplate" => "steel",
		"silkscarf" => "normal",
		_ => "",
	};
	if boost_type == element {
		if gen3 {
			attack = attack * (if item == "seaincense" { 105 } else { 110 }) / 100;
		} else {
			effective_power = round_ratio(effective_power, 6, 5);
		}
	}
	if a == "technician" && power <= 60 {
		effective_power = round_ratio(effective_power, 3, 2);
	}
	if u32::from(attacker.current_hp) * 3 <= u32::from(attacker.stats[0])
		&& matches!(
			(a.as_str(), element.as_str()),
			("overgrow", "grass") | ("blaze", "fire") | ("torrent", "water") | ("swarm", "bug")
		) {
		effective_power = round_ratio(effective_power, 3, 2);
	}
	if matches!(d, "thickfat" | "heatproof")
		&& (element == "fire" || (d == "thickfat" && element == "ice"))
	{
		attack /= 2;
	}
	if d == "dryskin" && element == "fire" {
		effective_power = round_ratio(effective_power, 5, 4);
	}
	if !gen3 && item.strip_suffix("gem") == Some(element.as_str()) {
		effective_power = round_ratio(effective_power, 3, 2);
	}
	if gen3 {
		attack = boost(attack, attack_stage);
		defense = boost(defense, defense_stage);
	}

	let mut base = (2 * u64::from(attacker.level) / 5 + 2) * effective_power.max(1) * attack.max(1)
		/ defense.max(1)
		/ 50;
	let stab = attacker
		.types
		.iter()
		.any(|kind| kind.eq_ignore_ascii_case(&element));
	let weather_boost = matches!(
		(weather, element.as_str()),
		(Weather::Sun, "fire") | (Weather::Rain, "water")
	);
	let weather_drop = matches!(
		(weather, element.as_str()),
		(Weather::Sun, "water") | (Weather::Rain, "fire")
	) || (name == "solarbeam"
		&& matches!(weather, Weather::Rain | Weather::Sand | Weather::Hail));
	let spread = options.spread && options.doubles;
	let rolls = if gen3 {
		if burned {
			base /= 2;
		}
		if screen {
			base = if options.doubles {
				base * 2 / 3
			} else {
				base / 2
			};
		}
		if spread {
			base /= 2;
		}
		if weather_boost {
			base = base * 3 / 2;
		}
		if weather_drop {
			base /= 2;
		}
		base = if physical { base.max(1) + 2 } else { base + 2 };
		if crit {
			base *= 2;
		}
		if name == "weatherball" && weather != Weather::None && options.power.is_none() {
			base *= 2;
		}
		if stab {
			base = base * 3 / 2;
		}
		base = base * u64::from(effectiveness) / 4;
		std::array::from_fn(|i| (base * (85 + i as u64) / 100).max(1) as u32)
	} else {
		base += 2;
		if spread {
			base = round_ratio(base, 3, 4);
		}
		if weather_boost {
			base = round_ratio(base, 3, 2);
		}
		if weather_drop {
			base = round_ratio(base, 1, 2);
		}
		if crit {
			base *= if a == "sniper" { 3 } else { 2 };
		}
		let rolls = std::array::from_fn(|i| {
			let mut roll = base * (85 + i as u64) / 100;
			if stab {
				roll = if a == "adaptability" {
					roll * 2
				} else {
					round_ratio(roll, 3, 2)
				};
			}
			roll = roll * u64::from(effectiveness) / 4;
			if burned {
				roll /= 2;
			}
			if screen {
				roll = if options.doubles {
					round_ratio(roll, 2732, 4096)
				} else {
					round_ratio(roll, 1, 2)
				};
			}
			if item == "lifeorb" {
				roll = round_ratio(roll, 5324, 4096);
			}
			if item == "expertbelt" && effectiveness > 4 {
				roll = round_ratio(roll, 4915, 4096);
			}
			if (d == "filter" || d == "solidrock") && effectiveness > 4 {
				roll = round_ratio(roll, 3, 4);
			}
			if d == "multiscale" && defender.current_hp == hp {
				roll = round_ratio(roll, 1, 2);
			}
			if a == "tintedlens" && effectiveness < 4 {
				roll *= 2;
			}
			if a == "reckless"
				&& matches!(
					name.as_str(),
					"bravebird"
						| "doubleedge"
						| "flareblitz"
						| "headsmash"
						| "submission"
						| "takedown"
						| "volttackle"
						| "wildcharge"
						| "woodhammer"
						| "jumpkick"
						| "highjumpkick"
				) {
				roll = round_ratio(roll, 6, 5);
			}
			roll.max(1) as u32
		});
		rolls
	};
	let mut damage = result(rolls)?;
	let attacker_item_matters = boost_type == element
		|| (physical && item == "choiceband")
		|| (!physical && item == "choicespecs")
		|| (item == "souldew"
			&& !physical
			&& matches!(attacker.species.as_str(), "Latias" | "Latios"))
		|| (item == "lightball" && key(&attacker.species) == "pikachu" && (!gen3 || !physical))
		|| (item == "thickclub"
			&& physical
			&& matches!(key(&attacker.species).as_str(), "cubone" | "marowak"))
		|| (item == "deepseatooth" && !physical && key(&attacker.species) == "clamperl")
		|| (!gen3 && item.strip_suffix("gem") == Some(element.as_str()))
		|| (!gen3 && (item == "lifeorb" || (item == "expertbelt" && effectiveness > 4)));
	let defender_item_matters = (!gen3 && target_item == "eviolite")
		|| (target_item == "souldew"
			&& !physical
			&& matches!(defender.species.as_str(), "Latias" | "Latios"))
		|| (target_item == "deepseascale" && !physical && key(&defender.species) == "clamperl")
		|| (target_item == "metalpowder"
			&& defense_index == 2
			&& key(&defender.species) == "ditto");
	let attacker_ability_matters = (physical
		&& matches!(a.as_str(), "hugepower" | "purepower" | "hustle"))
		|| (physical && a == "guts" && options.burned)
		|| (!physical && a == "solarpower" && weather == Weather::Sun)
		|| (a == "technician" && power <= 60)
		|| (u32::from(attacker.current_hp) * 3 <= u32::from(attacker.stats[0])
			&& matches!(
				(a.as_str(), element.as_str()),
				("overgrow", "grass") | ("blaze", "fire") | ("torrent", "water") | ("swarm", "bug")
			))
		|| (!gen3 && a == "adaptability" && stab)
		|| (!gen3 && a == "sniper" && crit)
		|| (!gen3 && a == "tintedlens" && effectiveness < 4)
		|| (a == "scrappy"
			&& defender
				.types
				.iter()
				.any(|kind| kind.eq_ignore_ascii_case("ghost"))
			&& matches!(element.as_str(), "normal" | "fighting"))
		|| (!gen3
			&& a == "reckless"
			&& matches!(
				name.as_str(),
				"bravebird"
					| "doubleedge"
					| "flareblitz"
					| "headsmash"
					| "submission"
					| "takedown"
					| "volttackle"
					| "wildcharge"
					| "woodhammer"
					| "jumpkick"
					| "highjumpkick"
			))
		|| (a == "skilllink" && hits.0 == 5 && hits.1 == 5)
		|| (a == "infiltrator"
			&& (if physical {
				options.reflect
			} else {
				options.light_screen
			}));
	let defender_ability_matters = (matches!(d, "thickfat" | "heatproof")
		&& (element == "fire" || (d == "thickfat" && element == "ice")))
		|| (d == "dryskin" && element == "fire")
		|| (!gen3 && matches!(d, "filter" | "solidrock") && effectiveness > 4)
		|| (!gen3 && d == "multiscale" && defender.current_hp == hp)
		|| (d == "unaware" && attacker_stage != 0)
		|| (matches!(d, "shellarmor" | "battlearmor") && options.critical);
	if attacker_item_matters {
		damage.attacker_item = Some(attacker.item.clone());
	}
	if defender_item_matters {
		damage.defender_item = Some(defender.item.clone());
	}
	if attacker_ability_matters {
		damage.attacker_ability = Some(attacker.ability.clone());
	}
	if defender_ability_matters {
		damage.defender_ability = Some(defender.ability.clone());
	}
	Ok(damage)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn hidden_power_uses_iv_bits_for_type_and_power() {
		assert_eq!(hidden_power([0; 6]), ("Fighting", 30));
		assert_eq!(hidden_power([2; 6]), ("Fighting", 70));
		assert_eq!(hidden_power([31; 6]), ("Dark", 70));
	}

	#[test]
	fn description_names_only_applied_modifiers() {
		let game = Game::from_toml(include_str!("../../data/games/black.toml")).unwrap();
		let mut attacker = CalcSet::new(&game, "Herdier", 25).unwrap();
		let mut defender = CalcSet::new(&game, "Watchog", 25).unwrap();
		attacker.item = "Life Orb".into();
		attacker.ability = "Guts".into();
		defender.item = "Eviolite".into();
		let boosted = calculate_damage(
			&game,
			&attacker,
			&defender,
			"Take Down",
			&DamageOptions {
				burned: true,
				..DamageOptions::default()
			},
		)
		.unwrap();
		assert_eq!(
			boosted.attacker_item.as_deref(),
			Some(attacker.item.as_str())
		);
		assert_eq!(
			boosted.attacker_ability.as_deref(),
			Some(attacker.ability.as_str())
		);
		assert_eq!(
			boosted.defender_item.as_deref(),
			Some(defender.item.as_str())
		);
		attacker.item = "Oran Berry".into();
		defender.item.clear();
		let ordinary = calculate_damage(
			&game,
			&attacker,
			&defender,
			"Take Down",
			&DamageOptions::default(),
		)
		.unwrap();
		assert!(ordinary.attacker_item.is_none());
		assert!(ordinary.attacker_ability.is_none());
		assert!(ordinary.defender_item.is_none());
	}

	#[test]
	fn acrobatics_doubles_without_an_item() {
		let game = Game::from_toml(include_str!("../../data/games/black.toml")).unwrap();
		let mut attacker = CalcSet::new(&game, "Emolga", 30).unwrap();
		let defender = CalcSet::new(&game, "Watchog", 30).unwrap();
		let listed_power = u16::from(game.moves["Acrobatics"].power.unwrap());
		let calculate = |attacker: &CalcSet, options: &DamageOptions| {
			calculate_damage(&game, attacker, &defender, "Acrobatics", options).unwrap()
		};
		let no_item = calculate(&attacker, &DamageOptions::default());
		assert_eq!(no_item.base_power, listed_power * 2);
		attacker.item = "Oran Berry".into();
		let held_item = calculate(&attacker, &DamageOptions::default());
		assert_eq!(held_item.base_power, listed_power);
		assert!(no_item.rolls[15] > held_item.rolls[15]);
		attacker.item.clear();
		let override_power = calculate(
			&attacker,
			&DamageOptions {
				power: Some(80),
				..DamageOptions::default()
			},
		);
		assert_eq!(override_power.base_power, 80);
	}

	#[test]
	fn recoil_uses_damage_actually_taken_and_attacker_hp() {
		let game = Game::from_toml(include_str!("../../data/games/black.toml")).unwrap();
		let mut attacker = CalcSet::new(&game, "Herdier", 25).unwrap();
		let mut defender = CalcSet::new(&game, "Watchog", 20).unwrap();
		let damage = calculate_damage(
			&game,
			&attacker,
			&defender,
			"Take Down",
			&DamageOptions::default(),
		)
		.unwrap();
		let (minimum, maximum) = damage
			.recoil_range("Take Down", game.generation, &attacker, &defender)
			.unwrap();
		assert_eq!(
			minimum,
			(damage.rolls[0].min(u32::from(defender.current_hp)) / 4).max(1)
		);
		assert_eq!(
			maximum,
			(damage.rolls[15].min(u32::from(defender.current_hp)) / 4).max(1)
		);
		defender.current_hp = 1;
		assert_eq!(
			damage.recoil_range("Take Down", game.generation, &attacker, &defender),
			Some((1, 1))
		);
		attacker.ability = "Rock Head".into();
		assert_eq!(
			damage.recoil_range("Take Down", game.generation, &attacker, &defender),
			None
		);
		assert_eq!(
			damage.recoil_range("Struggle", game.generation, &attacker, &defender),
			Some((
				(u32::from(attacker.stats[0]) / 4).max(1),
				(u32::from(attacker.stats[0]) / 4).max(1)
			))
		);
	}

	#[test]
	fn emerald_damage_uses_the_pre_split_category_and_rounding() {
		let game = Game::from_toml(include_str!("../../data/games/emerald.toml")).unwrap();
		let mudkip = CalcSet::new(&game, "Mudkip", 14).unwrap();
		let geodude = CalcSet::new(&game, "Geodude", 12).unwrap();
		let damage = calculate_damage(
			&game,
			&mudkip,
			&geodude,
			"Water Gun",
			&DamageOptions::default(),
		)
		.unwrap();
		assert_eq!(
			damage.rolls,
			[51, 51, 52, 52, 53, 54, 54, 55, 55, 56, 57, 57, 58, 58, 59, 60]
		);
		assert_eq!(damage.effectiveness, 16);
	}

	#[test]
	fn unova_damage_handles_resolved_stats_immunity_and_multi_hit_ranges() {
		let game = Game::from_toml(include_str!("../../data/games/black.toml")).unwrap();
		let mut herdier = CalcSet::new(&game, "Herdier", 25).unwrap();
		herdier.stats[1] = 57;
		let watchog = CalcSet::new(&game, "Watchog", 20).unwrap();
		let damage = calculate_damage(
			&game,
			&herdier,
			&watchog,
			"Return",
			&DamageOptions::default(),
		)
		.unwrap();
		assert_eq!(
			damage.rolls,
			[48, 48, 49, 49, 49, 51, 51, 51, 52, 52, 54, 54, 54, 55, 55, 57]
		);
		let drilbur = CalcSet::new(&game, "Drilbur", 25).unwrap();
		let emolga = CalcSet::new(&game, "Emolga", 25).unwrap();
		let damage =
			calculate_damage(&game, &drilbur, &emolga, "Dig", &DamageOptions::default()).unwrap();
		assert_eq!(damage.rolls, [0; 16]);
		let pignite = CalcSet::new(&game, "Pignite", 25).unwrap();
		let watchog = CalcSet::new(&game, "Watchog", 25).unwrap();
		let damage = calculate_damage(
			&game,
			&pignite,
			&watchog,
			"Arm Thrust",
			&DamageOptions::default(),
		)
		.unwrap();
		assert_eq!(damage.hits, (2, 5));
		assert_eq!((damage.rolls[0], damage.rolls[15]), (14, 18));
	}
}
