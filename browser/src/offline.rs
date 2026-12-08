use nuzlocke_core::{sync::Change, Game, Run};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{cell::RefCell, collections::BTreeMap};

thread_local! {
	static GAMES: RefCell<BTreeMap<String, Game>> = const { RefCell::new(BTreeMap::new()) };
}

#[derive(Deserialize)]
struct Operation {
	game_id: String,
	run: Option<Run>,
	change: Option<Change>,
}

pub fn register(bytes: &[u8]) -> bool {
	let Ok(game) = serde_json::from_slice::<Game>(bytes) else {
		return false;
	};
	GAMES.with_borrow_mut(|games| games.insert(game.id.clone(), game));
	true
}

pub fn execute(bytes: &[u8]) -> Result<Value, String> {
	let Operation {
		game_id,
		mut run,
		change,
	} = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
	GAMES.with_borrow(|games| {
		let game = games.get(&game_id).ok_or("This game has not been downloaded on this device.")?;
		let before = change.as_ref().map(|change| change.value(run.as_ref()));
		if let Some(change) = &change {
			run = change.apply(game, run)?;
		}
		let after = change.as_ref().map(|change| change.value(run.as_ref()));
		let summary = run.as_ref().map(|run| run.summary(game)).transpose()
			.map_err(|error| error.to_string())?;
		Ok(json!({ "run": run, "summary": summary, "before": before, "after": after, "target": change.map(|change| change.target()) }))
	})
}
