use crate::{calculate_stats, CalcData, CalcSet, Game, Personal, NATURES};
use serde::{Deserialize, Serialize};

pub const MAX_SAVE_BYTES: usize = 0x8007A;
const PARTY_LIMIT: usize = 6;
const BOX_CAPACITY: usize = 30;
const SHUFFLE: [[usize; 4]; 24] = [
	[0, 1, 2, 3],
	[0, 1, 3, 2],
	[0, 2, 1, 3],
	[0, 3, 1, 2],
	[0, 2, 3, 1],
	[0, 3, 2, 1],
	[1, 0, 2, 3],
	[1, 0, 3, 2],
	[2, 0, 1, 3],
	[3, 0, 1, 2],
	[2, 0, 3, 1],
	[3, 0, 2, 1],
	[1, 2, 0, 3],
	[1, 3, 0, 2],
	[2, 1, 0, 3],
	[3, 1, 0, 2],
	[2, 3, 0, 1],
	[3, 2, 0, 1],
	[1, 2, 3, 0],
	[1, 3, 2, 0],
	[2, 1, 3, 0],
	[3, 1, 2, 0],
	[2, 3, 1, 0],
	[3, 2, 1, 0],
];

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
	#[error(
		"Save import is available for Emerald, Platinum, HeartGold, SoulSilver, Black, and White."
	)]
	UnsupportedGame,
	#[error("Choose a battery save (.sav or .dsv) for this game.")]
	UnsupportedFormat,
	#[error("This save is for a different game than the current run.")]
	WrongGame,
	#[error("No complete save was found. Save in-game and export the battery save again.")]
	InvalidSave,
	#[error("A Pokémon record is corrupt or uses an unsupported species.")]
	InvalidRecord,
	#[error("No usable Pokémon sets were found in this save.")]
	Empty,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveSnapshot {
	pub trainer_id: String,
	pub trainer_name: String,
	pub badges: u16,
	pub sets: Vec<CalcSet>,
}

pub fn import_calc_sets(game: &Game, bytes: &[u8]) -> Result<Vec<CalcSet>, SaveError> {
	Ok(import_save(game, bytes)?.sets)
}

pub fn supports_save_import(game: &Game) -> bool {
	game.calc.is_some()
		&& matches!(
			game.id.as_str(),
			"emerald" | "platinum" | "heartgold" | "soulsilver" | "black" | "white"
		)
}

pub fn import_save(game: &Game, bytes: &[u8]) -> Result<SaveSnapshot, SaveError> {
	let catalog = game.calc.as_ref().ok_or(SaveError::UnsupportedGame)?;
	let sets = match game.id.as_str() {
		"emerald" => emerald(game, catalog, bytes)?,
		"platinum" => platinum(game, catalog, bytes)?,
		"heartgold" | "soulsilver" => hgss(game, catalog, bytes)?,
		"black" | "white" => unova(game, catalog, bytes)?,
		_ => return Err(SaveError::UnsupportedGame),
	};
	if sets.sets.is_empty() {
		return Err(SaveError::Empty);
	}
	Ok(sets)
}

fn met_location(game: &str, id: u16) -> String {
	use std::{collections::BTreeMap, sync::OnceLock};
	static LOCATIONS: OnceLock<BTreeMap<String, BTreeMap<String, String>>> = OnceLock::new();
	LOCATIONS
		.get_or_init(|| {
			toml::from_str(include_str!("../../data/save-locations.toml")).expect("save locations")
		})
		.get(game)
		.and_then(|names| names.get(&id.to_string()))
		.cloned()
		.unwrap_or_default()
}

fn read16(data: &[u8], offset: usize) -> u16 {
	u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn read32(data: &[u8], offset: usize) -> u32 {
	u32::from_le_bytes([
		data[offset],
		data[offset + 1],
		data[offset + 2],
		data[offset + 3],
	])
}

fn checksum_words(data: &[u8]) -> u16 {
	data.as_chunks::<2>()
		.0
		.iter()
		.fold(0u16, |sum, word| sum.wrapping_add(read16(word, 0)))
}

fn crc16(data: &[u8]) -> u16 {
	let mut crc = 0xffffu16;
	for &byte in data {
		crc ^= u16::from(byte) << 8;
		for _ in 0..8 {
			crc = if crc & 0x8000 == 0 {
				crc << 1
			} else {
				(crc << 1) ^ 0x1021
			};
		}
	}
	crc
}

fn decipher(data: &mut [u8], mut seed: u32) {
	for word in data.as_chunks_mut::<2>().0 {
		seed = seed.wrapping_mul(0x41c64e6d).wrapping_add(0x6073);
		*word = (u16::from_le_bytes(*word) ^ (seed >> 16) as u16).to_le_bytes();
	}
}

fn unshuffle<const N: usize>(shuffled: &[u8], selector: usize) -> [[u8; N]; 4] {
	std::array::from_fn(|block| {
		let start = SHUFFLE[selector % 24][block] * N;
		shuffled[start..start + N]
			.try_into()
			.expect("fixed Pokémon block size")
	})
}

fn personal(catalog: &CalcData, id: u16, form: u8) -> Result<(&str, &Personal), SaveError> {
	let mut base = None;
	for (name, data) in &catalog.species {
		if data.id == id {
			if data.form == form {
				return Ok((name, data));
			}
			if data.form == 0 {
				base = Some((name.as_str(), data));
			}
		}
	}
	base.ok_or(SaveError::InvalidRecord)
}

fn ordered<T: Copy>(values: [T; 6]) -> [T; 6] {
	[
		values[0], values[1], values[2], values[4], values[5], values[3],
	]
}

fn ivs(packed: u32) -> [u8; 6] {
	ordered(std::array::from_fn(|i| (packed >> (5 * i) & 31) as u8))
}

fn names(table: &[String], id: u16) -> &str {
	table
		.get(usize::from(id))
		.filter(|name| id != 0 && !name.is_empty())
		.map_or("", String::as_str)
}

fn moves(catalog: &CalcData, data: &[u8]) -> Vec<String> {
	data.as_chunks::<2>()
		.0
		.iter()
		.filter_map(|word| {
			let name = names(&catalog.move_names, read16(word, 0));
			(!name.is_empty()).then(|| name.to_owned())
		})
		.collect()
}

fn native_stats(data: &[u8], offset: usize) -> [u16; 6] {
	ordered(std::array::from_fn(|i| read16(data, offset + i * 2)))
}

fn gba_name(data: &[u8], japanese: bool) -> String {
	const JAPANESE: &str = "　あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをんぁぃぅぇぉゃゅょっ";
	if japanese
		&& data
			.iter()
			.take_while(|&&code| code != 0xff)
			.any(|&code| code < 0xa1)
	{
		return data
			.iter()
			.take_while(|&&code| code != 0xff)
			.map(|&code| JAPANESE.chars().nth(usize::from(code)).unwrap_or('�'))
			.collect::<String>()
			.trim()
			.to_owned();
	}
	data.iter()
		.take_while(|&&code| code != 0xff)
		.map(|&code| match code {
			0x00 => ' ',
			0xA1..=0xAA => char::from(code - 0xA1 + b'0'),
			0xBB..=0xD4 => char::from(code - 0xBB + b'A'),
			0xD5..=0xEE => char::from(code - 0xD5 + b'a'),
			0xAB => '!',
			0xAC => '?',
			0xAD => '.',
			0xAE => '-',
			0xB4 => '\'',
			0xB5 => '♂',
			0xB6 => '♀',
			0xB8 => ',',
			_ => '�',
		})
		.collect::<String>()
		.trim()
		.to_owned()
}

fn ds_name(data: &[u8]) -> String {
	let chars = data
		.as_chunks::<2>()
		.0
		.iter()
		.map(|pair| read16(pair, 0))
		.take_while(|&ch| ch != 0xffff && ch != 0)
		.map(|ch| match ch {
			0x246D => 0x2642,
			0x246E => 0x2640,
			_ => ch,
		});
	char::decode_utf16(chars)
		.map(|ch| ch.unwrap_or('�'))
		.collect()
}

fn gen4_name(data: &[u8]) -> String {
	use std::sync::OnceLock;
	#[derive(Deserialize)]
	struct Charset {
		international: String,
		korean: String,
	}
	static TABLES: OnceLock<(Vec<char>, Vec<char>)> = OnceLock::new();
	let (international, korean) = TABLES.get_or_init(|| {
		let source: Charset = toml::from_str(include_str!("../../data/gen4-charset.toml"))
			.expect("Gen IV character map");
		(
			source.international.chars().collect(),
			source.korean.chars().collect(),
		)
	});
	data.as_chunks::<2>()
		.0
		.iter()
		.map(|pair| read16(pair, 0))
		.take_while(|&code| code != 0 && code != 0xffff)
		.map(|code| {
			if code < 0x400 {
				international.get(usize::from(code)).copied()
			} else {
				korean.get(usize::from(code - 0x400)).copied()
			}
			.unwrap_or('�')
		})
		.collect()
}

fn emerald(game: &Game, catalog: &CalcData, bytes: &[u8]) -> Result<SaveSnapshot, SaveError> {
	const SECTOR: usize = 0x1000;
	const SLOT: usize = SECTOR * 14;
	const PAYLOAD: [usize; 14] = [
		0xF2C, 0xF80, 0xF80, 0xF80, 0xF08, 0xF80, 0xF80, 0xF80, 0xF80, 0xF80, 0xF80, 0xF80, 0xF80,
		0x7D0,
	];
	let bytes = match bytes.len() {
		0x20000 | 0x10000 => bytes,
		// Some emulators append 16 bytes of clock data to the battery save.
		0x20010 => &bytes[..0x20000],
		_ => return Err(SaveError::UnsupportedFormat),
	};
	let mut latest = None;
	for slot in bytes[..bytes.len().min(SLOT * 2)]
		.as_chunks::<SLOT>()
		.0
		.iter()
	{
		let mut sections: [Option<&[u8]>; 14] = [None; 14];
		let revision = read32(slot, 0xffc);
		for sector in slot.as_chunks::<SECTOR>().0.iter() {
			let index = usize::from(read16(sector, 0xff4));
			if index >= sections.len()
				|| read32(sector, 0xff8) != 0x08012025
				|| read32(sector, 0xffc) != revision
				|| sections[index].is_some()
			{
				break;
			}
			let payload = &sector[..PAYLOAD[index]];
			let sum = payload
				.as_chunks::<4>()
				.0
				.iter()
				.fold(0u32, |sum, word| sum.wrapping_add(read32(word, 0)));
			let checksum = sum.wrapping_add(sum >> 16) as u16;
			if read16(sector, 0xff6) != checksum {
				break;
			}
			sections[index] = Some(payload);
		}
		if sections.iter().all(Option::is_some)
			&& latest
				.as_ref()
				.is_none_or(|(previous, _)| revision.wrapping_sub(*previous) < 0x80000000)
		{
			latest = Some((
				revision,
				sections.map(|section| section.expect("complete slot")),
			));
		}
	}
	let (_, sections) = latest.ok_or(SaveError::InvalidSave)?;
	if read32(sections[0], 0xac) == 1 {
		return Err(SaveError::WrongGame);
	}
	let party = sections[1];
	let count = usize::try_from(read32(party, 0x234))
		.ok()
		.filter(|&count| count <= PARTY_LIMIT)
		.ok_or(SaveError::InvalidSave)?;
	let mut sets = Vec::new();
	for (index, record) in party[0x238..0x238 + count * 100]
		.as_chunks::<100>()
		.0
		.iter()
		.enumerate()
	{
		if let Some(set) = gen3_mon(game, catalog, record, format!("Party {}", index + 1))? {
			sets.push(set);
		}
	}
	let storage = sections[5..].concat();
	let boxed = &storage[4..4 + 14 * BOX_CAPACITY * 80];
	for (index, record) in boxed.as_chunks::<80>().0.iter().enumerate() {
		if let Some(set) = gen3_mon(
			game,
			catalog,
			record,
			format!("Box {}", index / BOX_CAPACITY + 1),
		)? {
			sets.push(set);
		}
	}
	let large = sections[1..5].concat();
	let badges = (0..8).fold(0, |bits, i| {
		let flag = 0x867 + i;
		bits | (((large[0x1270 + flag / 8] >> (flag % 8)) & 1) << i)
	});
	Ok(SaveSnapshot {
		trainer_id: format!("{:08x}", read32(sections[0], 0x0a)),
		trainer_name: gba_name(&sections[0][..8], false),
		badges: u16::from(badges),
		sets,
	})
}

fn gen3_mon(
	game: &Game,
	catalog: &CalcData,
	record: &[u8],
	source: String,
) -> Result<Option<CalcSet>, SaveError> {
	if record[0x13] & 2 == 0 || record[0x13] & 5 != 0 {
		return Ok(None);
	}
	let pid = read32(record, 0);
	let mask = pid ^ read32(record, 4);
	let mut payload: [u8; 48] = record[32..80].try_into().expect("Gen III Pokémon record");
	for word in payload.as_chunks_mut::<4>().0 {
		*word = (u32::from_le_bytes(*word) ^ mask).to_le_bytes();
	}
	if checksum_words(&payload) != read16(record, 28) {
		return Err(SaveError::InvalidRecord);
	}
	let [growth, attacks, effort, misc] = unshuffle::<12>(&payload, (pid % 24) as usize);
	let packed = read32(&misc, 4);
	if packed & (1 << 30) != 0 {
		return Ok(None);
	}
	let (species, data) = personal(catalog, read16(&growth, 0), 0)?;
	let party = record.len() == 100;
	let level = if party {
		record[84]
	} else {
		data.growth.level(read32(&growth, 4))
	};
	let mut set = CalcSet::new(game, species, level).ok_or(SaveError::InvalidRecord)?;
	set.save_id = format!("{pid:08x}-{:08x}", read32(record, 4));
	set.met_location = met_location("emerald", u16::from(misc[1]));
	// Gen III records a met level of zero for hatched Pokémon.
	set.hatched = read16(&misc, 2) & 0x7f == 0;
	set.nickname = gba_name(&record[8..18], record[18] == 1);
	set.nature = (pid % 25) as u8;
	set.ivs = ivs(packed);
	set.evs = ordered(effort[..6].try_into().expect("Gen III effort values"));
	set.ability = data
		.abilities
		.get((packed >> 31) as usize)
		.cloned()
		.unwrap_or_else(|| set.ability.clone());
	set.item = names(&catalog.item_names, read16(&growth, 2)).into();
	set.moves = moves(catalog, &attacks[..8]);
	set.friendship = growth[9];
	finish_set(
		set,
		data,
		party.then(|| (read16(record, 86), native_stats(record, 88))),
		source,
	)
	.map(Some)
}

fn platinum(game: &Game, catalog: &CalcData, bytes: &[u8]) -> Result<SaveSnapshot, SaveError> {
	const PARTITION: usize = 0x40000;
	const GENERAL_SIZE: usize = 0xcf2c;
	const STORAGE_START: usize = 0xcf2c;
	const STORAGE_SIZE: usize = 0x121e4;
	let raw = match bytes.len() {
		0x80000 => bytes,
		0x8007a if bytes.ends_with(b"|-DESMUME SAVE-|") => &bytes[..0x80000],
		_ => return Err(SaveError::UnsupportedFormat),
	};
	let active = |start: usize, size: usize| -> Result<&[u8], SaveError> {
		[0, PARTITION]
			.into_iter()
			.map(|bank| &raw[bank + start..bank + start + size])
			.filter(|block| {
				read32(block, size - 8) == 0x20060623
					&& crc16(&block[..size - 0x14]) == read16(block, size - 2)
			})
			.max_by_key(|block| (read32(block, size - 0x14), read32(block, size - 0x10)))
			.ok_or(SaveError::InvalidSave)
	};
	let general = active(0, GENERAL_SIZE)?;
	let storage = active(STORAGE_START, STORAGE_SIZE)?;
	if general[0x84] != 12 {
		return Err(SaveError::WrongGame);
	}
	let count = usize::from(general[0x9c]);
	if count > PARTY_LIMIT {
		return Err(SaveError::InvalidSave);
	}
	let mut sets = Vec::new();
	for (index, record) in general[0xa0..0xa0 + count * 236]
		.as_chunks::<236>()
		.0
		.iter()
		.enumerate()
	{
		if let Some(set) = gen4_mon(game, catalog, record, format!("Party {}", index + 1))? {
			sets.push(set);
		}
	}
	for box_index in 0..18 {
		let start = 4 + box_index * BOX_CAPACITY * 136;
		for record in storage[start..start + BOX_CAPACITY * 136]
			.as_chunks::<136>()
			.0
			.iter()
		{
			if let Some(set) = gen4_mon(game, catalog, record, format!("Box {}", box_index + 1))? {
				sets.push(set);
			}
		}
	}
	Ok(SaveSnapshot {
		trainer_id: format!("{:08x}", read32(general, 0x78)),
		trainer_name: gen4_name(&general[0x68..0x78]),
		badges: u16::from(general[0x82]),
		sets,
	})
}

fn hgss(game: &Game, catalog: &CalcData, bytes: &[u8]) -> Result<SaveSnapshot, SaveError> {
	const PARTITION: usize = 0x40000;
	const GENERAL_SIZE: usize = 0xf628;
	const STORAGE_START: usize = 0xf700;
	const STORAGE_SIZE: usize = 0x12310;
	let raw = match bytes.len() {
		0x80000 => bytes,
		0x8007a if bytes.ends_with(b"|-DESMUME SAVE-|") => &bytes[..0x80000],
		_ => return Err(SaveError::UnsupportedFormat),
	};
	let active = |start: usize, size: usize| -> Result<&[u8], SaveError> {
		[0, PARTITION]
			.into_iter()
			.map(|bank| &raw[bank + start..bank + start + size])
			.filter(|block| {
				read32(block, size - 8) == 0x20060623
					&& crc16(&block[..size - 0x10]) == read16(block, size - 2)
			})
			.max_by_key(|block| (read32(block, size - 0x14), read32(block, size - 0x10)))
			.ok_or(SaveError::InvalidSave)
	};
	let general = active(0, GENERAL_SIZE)?;
	let storage = active(STORAGE_START, STORAGE_SIZE)?;
	let game_code = match game.id.as_str() {
		"heartgold" => 7,
		"soulsilver" => 8,
		_ => return Err(SaveError::UnsupportedGame),
	};
	if general[0x80] != game_code {
		return Err(SaveError::WrongGame);
	}
	let count = usize::from(general[0x94]);
	if count > PARTY_LIMIT {
		return Err(SaveError::InvalidSave);
	}
	let mut sets = Vec::new();
	for (index, record) in general[0x98..0x98 + count * 236]
		.as_chunks::<236>()
		.0
		.iter()
		.enumerate()
	{
		if let Some(set) = gen4_mon(game, catalog, record, format!("Party {}", index + 1))? {
			sets.push(set);
		}
	}
	for box_index in 0..18 {
		let start = box_index * 0x1000;
		for record in storage[start..start + BOX_CAPACITY * 136]
			.as_chunks::<136>()
			.0
			.iter()
		{
			if let Some(set) = gen4_mon(game, catalog, record, format!("Box {}", box_index + 1))? {
				sets.push(set);
			}
		}
	}
	Ok(SaveSnapshot {
		trainer_id: format!("{:08x}", read32(general, 0x74)),
		trainer_name: gen4_name(&general[0x64..0x74]),
		badges: u16::from(general[0x7e]) | (u16::from(general[0x83]) << 8),
		sets,
	})
}

fn gen4_mon(
	game: &Game,
	catalog: &CalcData,
	record: &[u8],
	source: String,
) -> Result<Option<CalcSet>, SaveError> {
	if record.iter().all(|&byte| byte == 0) {
		return Ok(None);
	}
	let pid = read32(record, 0);
	let checksum = read16(record, 6);
	let mut payload: [u8; 128] = record[8..136].try_into().expect("Gen IV Pokémon record");
	decipher(&mut payload, u32::from(checksum));
	if checksum_words(&payload) != checksum {
		return Err(SaveError::InvalidRecord);
	}
	let [growth, attacks, nickname, origin] =
		unshuffle::<32>(&payload, ((pid >> 13) & 31) as usize);
	let packed = read32(&attacks, 0x10);
	let species_id = read16(&growth, 0);
	if species_id == 0 || packed & (1 << 30) != 0 {
		return Ok(None);
	}
	let (species, data) = personal(catalog, species_id, attacks[0x18] >> 3)?;
	let party = record.len() == 236;
	let mut extra = Vec::new();
	if party {
		extra.extend_from_slice(&record[136..]);
		decipher(&mut extra, pid);
	}
	let level = if party {
		extra[4]
	} else {
		data.growth.level(read32(&growth, 8))
	};
	let mut set = CalcSet::new(game, species, level).ok_or(SaveError::InvalidRecord)?;
	set.save_id = format!("{pid:08x}-{:08x}", read32(&growth, 4));
	let extended = read16(&attacks, 0x1e);
	let original = read16(&origin, 0x18);
	let location_game = if game.id == "platinum" {
		"platinum"
	} else {
		"hgss"
	};
	set.met_location = met_location(
		location_game,
		if extended != 0 { extended } else { original },
	);
	// Gen IV retains both the extended and Diamond/Pearl egg receipt locations.
	set.hatched = read16(&attacks, 0x1c) != 0 || read16(&origin, 0x16) != 0;
	set.nickname = gen4_name(&nickname[..22]);
	set.nature = (pid % 25) as u8;
	set.ivs = ivs(packed);
	set.evs = ordered(growth[0x10..0x16].try_into().expect("Gen IV effort values"));
	set.ability = names(&catalog.ability_names, u16::from(growth[0x0d])).into();
	set.item = names(&catalog.item_names, read16(&growth, 2)).into();
	set.moves = moves(catalog, &attacks[..8]);
	set.friendship = growth[0x0c];
	finish_set(
		set,
		data,
		party.then(|| (read16(&extra, 6), native_stats(&extra, 8))),
		source,
	)
	.map(Some)
}

fn unova(game: &Game, catalog: &CalcData, bytes: &[u8]) -> Result<SaveSnapshot, SaveError> {
	const SLOT: usize = 0x24000;
	const PARTY: usize = 0x18E00;
	let raw = match bytes.len() {
		0x24000 | 0x48000 | 0x80000 => bytes,
		0x8007A if bytes.ends_with(b"|-DESMUME SAVE-|") => &bytes[..0x80000],
		_ => return Err(SaveError::UnsupportedFormat),
	};
	// The first bank is the current save. Use the backup if the current bank is incomplete.
	let slot = raw[..raw.len().min(SLOT * 2)]
		.as_chunks::<SLOT>()
		.0
		.iter()
		.find(|&slot| {
			crc16(&slot[0x23f00..0x23f8c]) == read16(slot, 0x23f9a)
				&& crc16(&slot[PARTY..PARTY + 0x534]) == read16(slot, 0x23f34)
				&& crc16(&slot[0x19400..0x19468]) == read16(slot, 0x23f36)
				&& crc16(&slot[0x21200..0x212ec]) == read16(slot, 0x23f68)
				&& (0..24).all(|box_id| {
					let offset = 0x400 + box_id * 0x1000;
					crc16(&slot[offset..offset + 0xff0]) == read16(slot, 0x23f02 + box_id * 2)
				})
		})
		.ok_or(SaveError::InvalidSave)?;
	if !matches!(slot[0x1941f], 20 | 21) {
		return Err(SaveError::WrongGame);
	}
	let count = usize::from(slot[PARTY + 4]);
	if count > PARTY_LIMIT {
		return Err(SaveError::InvalidSave);
	}
	let mut sets = Vec::new();
	for (index, record) in slot[PARTY + 8..PARTY + 8 + count * 220]
		.as_chunks::<220>()
		.0
		.iter()
		.enumerate()
	{
		if let Some(set) = gen5_mon(game, catalog, record, format!("Party {}", index + 1))? {
			sets.push(set);
		}
	}
	for box_index in 0..24 {
		let start = 0x400 + box_index * 0x1000;
		for record in slot[start..start + BOX_CAPACITY * 136]
			.as_chunks::<136>()
			.0
			.iter()
		{
			if let Some(set) = gen5_mon(game, catalog, record, format!("Box {}", box_index + 1))? {
				sets.push(set);
			}
		}
	}
	Ok(SaveSnapshot {
		trainer_id: format!("{:08x}", read32(slot, 0x19414)),
		trainer_name: ds_name(&slot[0x19404..0x19414]),
		badges: u16::from(slot[0x21204]),
		sets,
	})
}

fn gen5_mon(
	game: &Game,
	catalog: &CalcData,
	record: &[u8],
	source: String,
) -> Result<Option<CalcSet>, SaveError> {
	if record.iter().all(|&byte| byte == 0) {
		return Ok(None);
	}
	let pid = read32(record, 0);
	let checksum = read16(record, 6);
	let mut payload: [u8; 128] = record[8..136].try_into().expect("Gen V Pokémon record");
	decipher(&mut payload, u32::from(checksum));
	if checksum_words(&payload) != checksum {
		return Err(SaveError::InvalidRecord);
	}
	let [growth, attacks, nickname, origin] =
		unshuffle::<32>(&payload, ((pid >> 13) & 31) as usize);
	let packed = read32(&attacks, 0x10);
	let species = read16(&growth, 0);
	if species == 0 || packed & (1 << 30) != 0 {
		return Ok(None);
	}
	let (species, data) = personal(catalog, species, attacks[0x18] >> 3)?;
	let party = record.len() == 220;
	let mut extra = Vec::new();
	if party {
		extra.extend_from_slice(&record[136..]);
		decipher(&mut extra, pid);
	}
	let level = if party {
		extra[4]
	} else {
		data.growth.level(read32(&growth, 8))
	};
	let mut set = CalcSet::new(game, species, level).ok_or(SaveError::InvalidRecord)?;
	set.save_id = format!("{pid:08x}-{:08x}", read32(&growth, 4));
	set.met_location = met_location("unova", read16(&origin, 0x18));
	set.hatched = read16(&origin, 0x16) != 0;
	set.nickname = ds_name(&nickname[..22]);
	set.nature = attacks[0x19];
	set.ivs = ivs(packed);
	set.evs = ordered(growth[0x10..0x16].try_into().expect("Gen V effort values"));
	set.ability = names(&catalog.ability_names, u16::from(growth[0x0d])).into();
	set.item = names(&catalog.item_names, read16(&growth, 2)).into();
	set.moves = moves(catalog, &attacks[..8]);
	set.friendship = growth[0x0c];
	finish_set(
		set,
		data,
		party.then(|| (read16(&extra, 6), native_stats(&extra, 8))),
		source,
	)
	.map(Some)
}

fn finish_set(
	mut set: CalcSet,
	data: &Personal,
	party: Option<(u16, [u16; 6])>,
	source: String,
) -> Result<CalcSet, SaveError> {
	if !(1..=100).contains(&set.level) || usize::from(set.nature) >= NATURES.len() {
		return Err(SaveError::InvalidRecord);
	}
	let inferred = calculate_stats(
		data.stats,
		set.level,
		set.nature,
		set.ivs,
		set.evs,
		set.species == "Shedinja",
	);
	let (hp, stats) = party.unwrap_or((inferred[0], inferred));
	if stats.contains(&0) || hp > stats[0] {
		return Err(SaveError::InvalidRecord);
	}
	set.stats = stats;
	set.current_hp = hp;
	set.source = source;
	Ok(set)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn write16(data: &mut [u8], offset: usize, value: u16) {
		data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
	}

	fn write32(data: &mut [u8], offset: usize, value: u32) {
		data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
	}

	#[test]
	fn hgss_import_validates_blocks_and_reads_both_badge_regions() {
		let mut soul = Game::from_toml(include_str!("../../data/games/soulsilver.toml")).unwrap();
		soul.load_calc(include_str!("../../data/calc/hgss.toml"))
			.unwrap();
		let mut heart = Game::from_toml(include_str!("../../data/games/heartgold.toml")).unwrap();
		heart
			.load_calc(include_str!("../../data/calc/hgss.toml"))
			.unwrap();
		let mut raw = vec![0u8; 0x80000];
		let bank = 0x40000;
		let general = &mut raw[bank..bank + 0xf628];
		general[0x80] = 8;
		general[0x7e] = 0x01;
		general[0x83] = 0x20;
		general[0x94] = 1;
		write32(general, 0x74, 0x12345678);
		for (index, ch) in "TRAINER".bytes().enumerate() {
			write16(general, 0x64 + index * 2, u16::from(ch - b'A') + 0x12b);
		}
		write16(general, 0x72, 0xffff);
		let mut record = [0u8; 236];
		let pid = 0x1234_0000;
		write32(&mut record, 0, pid);
		let mut growth = [0u8; 32];
		write16(&mut growth, 0, 1); // Bulbasaur
		write16(&mut growth, 2, 158); // Sitrus Berry
		write32(&mut growth, 4, 0x87654321);
		write32(&mut growth, 8, 135);
		growth[0x0d] = 65; // Overgrow
		let mut attacks = [0u8; 32];
		write16(&mut attacks, 0, 33); // Tackle
		write32(&mut attacks, 0x10, 31);
		write16(&mut attacks, 0x1c, 2000); // Egg receipt location
		write16(&mut attacks, 0x1e, 126); // New Bark Town
		let mut nickname = [0u8; 32];
		for (index, ch) in "SEED".bytes().enumerate() {
			write16(&mut nickname, index * 2, u16::from(ch - b'A') + 0x12b);
		}
		write16(&mut nickname, 8, 0xffff);
		let mut payload = [growth, attacks, nickname, [0u8; 32]].concat();
		let checksum = checksum_words(&payload);
		write16(&mut record, 6, checksum);
		decipher(&mut payload, u32::from(checksum));
		record[8..136].copy_from_slice(&payload);
		record[0x8c] = 5;
		for (index, stat) in [20, 20, 10, 10, 12, 12, 12].into_iter().enumerate() {
			write16(&mut record, 0x8e + index * 2, stat);
		}
		decipher(&mut record[136..], pid);
		general[0x98..0x98 + record.len()].copy_from_slice(&record);
		write32(general, 0xf628 - 8, 0x20060623);
		write32(general, 0xf628 - 0x14, 1);
		let general_crc = crc16(&general[..0xf628 - 0x10]);
		write16(general, 0xf628 - 2, general_crc);
		let storage = &mut raw[bank + 0xf700..bank + 0xf700 + 0x12310];
		write32(storage, 0x12310 - 8, 0x20060623);
		let storage_crc = crc16(&storage[..0x12310 - 0x10]);
		write16(storage, 0x12310 - 2, storage_crc);
		let save = import_save(&soul, &raw).unwrap();
		assert_eq!(save.badges, 0x2001);
		assert_eq!(save.trainer_id, "12345678");
		assert_eq!(save.trainer_name, "TRAINER");
		assert!(save.sets.iter().any(|set| set.species == "Bulbasaur"
			&& set.nickname == "SEED"
			&& set.met_location == "New Bark Town"
			&& set.hatched
			&& set.current_hp == 20
			&& set.moves == ["Tackle"]));
		assert!(matches!(
			import_save(&heart, &raw),
			Err(SaveError::WrongGame)
		));
		raw[bank + 0x80] = 7;
		let general = &mut raw[bank..bank + 0xf628];
		let general_crc = crc16(&general[..0xf628 - 0x10]);
		write16(general, 0xf628 - 2, general_crc);
		assert!(import_save(&heart, &raw).is_ok());
		raw[bank + 0x98] ^= 1;
		assert!(matches!(
			import_save(&heart, &raw),
			Err(SaveError::InvalidSave)
		));
	}

	#[test]
	fn emerald_import_reads_rotating_sectors_party_and_boxes() {
		let game = Game::from_toml(include_str!("../../data/games/emerald.toml")).unwrap();
		let mut raw = vec![0u8; 0x20000];
		let mut storage = vec![0u8; 0x83d0];
		let mut mon = [0u8; 100];
		let pid = 1;
		write32(&mut mon, 0, pid);
		write32(&mut mon, 4, 0x3497);
		mon[8..13].copy_from_slice(&[0xc7, 0xc9, 0xcd, 0xcd, 0xff]); // MOSS
		mon[0x13] = 2;
		let mut growth = [0u8; 12];
		write16(&mut growth, 0, 277); // Treecko
		write32(&mut growth, 4, 2035); // Lv 15
		growth[9] = 72;
		let mut attacks = [0u8; 12];
		write16(&mut attacks, 0, 71); // Absorb
		let mut misc = [0u8; 12];
		misc[1] = 16; // Route 101
		write32(&mut misc, 4, 31 | (23 << 5));
		// Selector 1 stores the blocks as growth, attacks, misc, effort.
		let mut shuffled = [growth, attacks, misc, [0u8; 12]].concat();
		write16(&mut mon, 28, checksum_words(&shuffled));
		for word in shuffled.as_chunks_mut::<4>().0 {
			*word = (u32::from_le_bytes(*word) ^ pid ^ 0x3497).to_le_bytes();
		}
		mon[32..80].copy_from_slice(&shuffled);
		mon[84] = 15;
		for (index, stat) in [30, 42, 21, 19, 24, 30, 29].into_iter().enumerate() {
			write16(&mut mon, 86 + index * 2, stat);
		}
		let mut party = [0u8; 0xf80];
		write32(&mut party, 0x234, 1);
		party[0x238..0x238 + 100].copy_from_slice(&mon);
		storage[4 + 80 * 30..4 + 80 * 31].copy_from_slice(&mon[..80]);
		let sizes = [
			0xf2c, 0xf80, 0xf80, 0xf80, 0xf08, 0xf80, 0xf80, 0xf80, 0xf80, 0xf80, 0xf80, 0xf80,
			0xf80, 0x7d0,
		];
		for (id, size) in sizes.into_iter().enumerate() {
			let slot = (id + 8) % 14;
			let offset = 0xe000 + slot * 0x1000;
			let sector = &mut raw[offset..offset + 0x1000];
			if id == 0 {
				write32(sector, 0x0a, 0x12345678);
			} else if id == 1 {
				sector[..size].copy_from_slice(&party);
			} else if id == 2 {
				sector[0x1270 + 0x867 / 8 - 0xf80] = 1 << (0x867 % 8);
				sector[0x1270 + 0x86e / 8 - 0xf80] = 1 << (0x86e % 8);
			} else if id >= 5 {
				let from = (id - 5) * 0xf80;
				sector[..size].copy_from_slice(&storage[from..from + size]);
			}
			let sum = sector[..size]
				.as_chunks::<4>()
				.0
				.iter()
				.fold(0u32, |sum, word| sum.wrapping_add(read32(word, 0)));
			write16(sector, 0xff4, id as u16);
			write16(sector, 0xff6, sum.wrapping_add(sum >> 16) as u16);
			write32(sector, 0xff8, 0x08012025);
			write32(sector, 0xffc, 12);
		}
		let sets = import_calc_sets(&game, &raw).unwrap();
		assert_eq!(sets.len(), 2);
		let imported = import_save(&game, &raw).unwrap();
		assert_eq!(imported.trainer_id, "12345678");
		assert_eq!(imported.badges, 0x81);
		let first = &sets[0];
		assert_eq!(first.save_id, "00000001-00003497");
		assert_eq!(first.met_location, "Route 101");
		assert!(first.hatched);
		assert_eq!(first.species, "Treecko");
		assert_eq!(first.nickname, "MOSS");
		assert_eq!(first.moves, ["Absorb"]);
		assert_eq!(first.level, 15);
		assert_eq!(first.nature, 1);
		assert_eq!(first.ivs, [31, 23, 0, 0, 0, 0]);
		assert_eq!(first.stats, [42, 21, 19, 30, 29, 24]);
		assert_eq!(first.current_hp, 30);
		assert_eq!(sets[1].source, "Box 2");
		assert_eq!(sets[1].level, 15);
		assert_eq!(sets[1].current_hp, sets[1].stats[0]);
		raw.extend_from_slice(&[0x42; 16]);
		let with_footer = import_save(&game, &raw).unwrap();
		assert_eq!(with_footer.trainer_id, imported.trainer_id);
		assert_eq!(with_footer.badges, imported.badges);
		assert_eq!(
			serde_json::to_value(with_footer.sets).unwrap(),
			serde_json::to_value(imported.sets).unwrap()
		);
	}

	#[test]
	fn unova_import_checks_version_reads_party_and_recovers_the_backup() {
		let game = Game::from_toml(include_str!("../../data/games/white.toml")).unwrap();
		let black = Game::from_toml(include_str!("../../data/games/black.toml")).unwrap();
		let mut raw = vec![0u8; 0x80000];
		let mut mon = [0u8; 220];
		let pid = 21 << 13;
		write32(&mut mon, 0, pid);
		let mut growth = [0u8; 32];
		write16(&mut growth, 0, 501); // Oshawott
		write16(&mut growth, 2, 158); // Sitrus Berry
		write32(&mut growth, 8, 5460); // Lv 20
		growth[0xc] = 80;
		growth[0xd] = 67; // Torrent
		growth[0x10..0x16].copy_from_slice(&[0, 0, 4, 8, 12, 16]);
		let mut attacks = [0u8; 32];
		write16(&mut attacks, 0, 55); // Water Gun
		write32(&mut attacks, 0x10, 31 | (10 << 15));
		attacks[0x19] = 15;
		let mut nickname = [0u8; 32];
		for (i, ch) in "RIVER".encode_utf16().chain([0xffff]).enumerate() {
			write16(&mut nickname, i * 2, ch);
		}
		// Selector 21 stores the blocks as D, B, C, A.
		let mut origin = [0u8; 32];
		write16(&mut origin, 0x16, 60002); // Egg receipt location
		write16(&mut origin, 0x18, 4);
		let mut shuffled = [origin, attacks, nickname, growth].concat();
		let checksum = checksum_words(&shuffled);
		write16(&mut mon, 6, checksum);
		decipher(&mut shuffled, checksum.into());
		mon[8..136].copy_from_slice(&shuffled);
		mon[0x8c] = 20;
		for (i, n) in [32, 55, 23, 25, 28, 36, 27].into_iter().enumerate() {
			write16(&mut mon, 0x8e + i * 2, n);
		}
		decipher(&mut mon[136..], pid);

		let bank = &mut raw[0x24000..0x48000];
		bank[0x1941f] = 20;
		write32(bank, 0x19414, 0x87654321);
		bank[0x21204] = 5;
		bank[0x18e04] = 1;
		bank[0x18e08..0x18e08 + 220].copy_from_slice(&mon);
		bank[0x1400..0x1400 + 136].copy_from_slice(&mon[..136]);
		for box_id in 0..24 {
			let offset = 0x400 + box_id * 0x1000;
			let crc = crc16(&bank[offset..offset + 0xff0]);
			write16(bank, 0x23f02 + box_id * 2, crc);
		}
		for (start, size, at) in [
			(0x18e00, 0x534, 0x23f34),
			(0x19400, 0x68, 0x23f36),
			(0x21200, 0xec, 0x23f68),
			(0x23f00, 0x8c, 0x23f9a),
		] {
			let crc = crc16(&bank[start..start + size]);
			write16(bank, at, crc);
		}
		raw.resize(MAX_SAVE_BYTES - b"|-DESMUME SAVE-|".len(), 0);
		raw.extend_from_slice(b"|-DESMUME SAVE-|");
		let sets = import_calc_sets(&game, &raw).unwrap();
		assert_eq!(sets.len(), 2);
		let first = &sets[0];
		assert_eq!(first.species, "Oshawott");
		let imported = import_save(&game, &raw).unwrap();
		assert_eq!(imported.trainer_id, "87654321");
		assert_eq!(imported.badges, 5);
		assert_eq!(first.save_id, "0002a000-00000000");
		assert_eq!(first.met_location, "Nuvema Town");
		assert!(first.hatched);
		assert_eq!(first.nickname, "RIVER");
		assert_eq!(first.ability, "Torrent");
		assert_eq!(first.item, "Sitrus Berry");
		assert_eq!(first.moves, ["Water Gun"]);
		assert_eq!(first.stats, [55, 23, 25, 36, 27, 28]);
		assert_eq!(first.current_hp, 32);
		assert_eq!(first.evs, [0, 0, 4, 12, 16, 8]);
		assert_eq!(first.ivs, [31, 0, 0, 0, 0, 10]);
		assert_eq!(sets[1].source, "Box 2");
		assert_eq!(sets[1].level, 20);
		assert_eq!(
			import_calc_sets(&black, &raw).unwrap()[0].species,
			"Oshawott"
		);
		raw[0x24000 + 0x18e08] ^= 1;
		assert!(matches!(
			import_calc_sets(&game, &raw),
			Err(SaveError::InvalidSave)
		));
	}
}
