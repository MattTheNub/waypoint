mod store;
mod sync;
#[cfg(test)]
mod tests;
mod upstream;

use axum::{
	extract::{Path, Query, State},
	http::{header, HeaderMap, StatusCode},
	response::{Html, IntoResponse, Response},
	routing::get,
	Json, Router,
};
use nuzlocke_core::{Action, Game, Run};
use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, env, error::Error, fs, path::PathBuf, sync::Arc};
use store::Store;

struct App {
	games: BTreeMap<String, Game>,
	store: Store,
	browser: axum::body::Bytes,
	overlay_key: Option<String>,
}

type Shared = Arc<App>;
type ApiResult<T> = Result<Json<T>, ApiError>;

#[derive(Debug)]
struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
	fn into_response(self) -> Response {
		(self.0, Json(json!({ "error": self.1 }))).into_response()
	}
}

impl ApiError {
	fn bad_request(error: impl ToString) -> Self {
		Self(StatusCode::BAD_REQUEST, error.to_string())
	}

	fn not_found(message: &str) -> Self {
		Self(StatusCode::NOT_FOUND, message.into())
	}

	fn storage(error: std::io::Error) -> Self {
		eprintln!("Run storage: {error}");
		Self(
			StatusCode::INTERNAL_SERVER_ERROR,
			"Could not access run storage".into(),
		)
	}
}

#[derive(Deserialize)]
struct NewRun {
	game_id: String,
	#[serde(default)]
	view_options: nuzlocke_core::ViewOptions,
}

#[derive(Deserialize)]
struct Update {
	revision: u64,
	#[serde(flatten)]
	action: Action,
}

#[derive(Deserialize)]
struct DeleteRun {
	revision: u64,
}

#[derive(Serialize)]
struct RunLabel<'a> {
	id: u64,
	game_id: &'a str,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
	let mut games = bundled_games()?;
	let initial = Run::new(&games["emerald"]);
	if let Some(directory) = env::var_os("WAYPOINT_GAMES") {
		for entry in fs::read_dir(directory)? {
			let path = entry?.path();
			if path
				.extension()
				.is_some_and(|extension| extension == "toml")
			{
				let game = Game::from_toml(&fs::read_to_string(&path)?)
					.map_err(|error| format!("{}: {error}", path.display()))?;
				if games.contains_key(&game.id) {
					return Err(format!("Duplicate game ID: {}", game.id).into());
				}
				games.insert(game.id.clone(), game);
			}
		}
	}

	let path = env::var_os("WAYPOINT_STATE")
		.map(PathBuf::from)
		.unwrap_or_else(|| PathBuf::from("state/runs.toml"));
	let browser_path = env::var_os("WAYPOINT_WASM")
		.map(PathBuf::from)
		.unwrap_or_else(|| {
			PathBuf::from("target/wasm32-unknown-unknown/release/waypoint_browser.wasm")
		});
	let browser = fs::read(&browser_path).map_err(|error| {
		format!(
			"Could not read {}: {error}. Build waypoint-browser for wasm32-unknown-unknown first.",
			browser_path.display()
		)
	})?;
	let store = Store::open(path, initial)?;
	if env::var("WAYPOINT_PAIRING").as_deref() == Ok("1")
		&& let Some(key) = sync::enable(&store).map_err(|error| std::io::Error::other(error.1))?
	{
		eprintln!("Enter this recovery key in Waypoint to link the first device: {key}");
	}
	let app = router(App {
		games,
		store,
		browser: browser.into(),
		overlay_key: env::var("WAYPOINT_OVERLAY_KEY")
			.ok()
			.filter(|key| !key.is_empty()),
	});
	let app = upstream::configure(app)?;
	let address = env::var("WAYPOINT_ADDRESS").unwrap_or_else(|_| "127.0.0.1:3000".into());
	let listener = tokio::net::TcpListener::bind(&address).await?;
	println!("Waypoint is listening at http://{}", listener.local_addr()?);
	axum::serve(listener, app).await?;
	Ok(())
}

fn router(app: App) -> Router {
	Router::new()
		.route("/", get(index))
		.route("/overlay/{id}", get(index))
		.route("/style.css", get(styles))
		.route("/app.js", get(script))
		.route(
			"/showdown-bridge.mjs",
			get(|| async { javascript(SHOWDOWN_BRIDGE) }),
		)
		.route(
			"/showdown-calc.mjs",
			get(|| async { javascript(SHOWDOWN_CALC) }),
		)
		.route(
			"/offline.js",
			get(|| async { javascript(include_str!("../static/offline.js")) }),
		)
		.route(
			"/devices.js",
			get(|| async { javascript(include_str!("../static/devices.js")) }),
		)
		.route(
			"/save-files.js",
			get(|| async { javascript(include_str!("../static/save-files.js")) }),
		)
		.route("/worker.js", get(worker))
		.route(
			"/manifest.webmanifest",
			get(|| async {
				(
					[(header::CONTENT_TYPE, "application/manifest+json")],
					include_str!("../static/manifest.webmanifest"),
				)
			}),
		)
		.route(
			"/icon-192.png",
			get(|| async { png(include_bytes!("../static/icon-192.png")) }),
		)
		.route(
			"/icon-512.png",
			get(|| async { png(include_bytes!("../static/icon-512.png")) }),
		)
		.route("/app.wasm", get(wasm))
		.route("/pokemon-icons-v6.png", get(pokemon_icons))
		.route("/badges-v2.png", get(badge_icons))
		.route(
			"/category-physical.png",
			get(|| async { png(include_bytes!("../static/category-physical.png")) }),
		)
		.route(
			"/category-special.png",
			get(|| async { png(include_bytes!("../static/category-special.png")) }),
		)
		.route(
			"/category-status.png",
			get(|| async { png(include_bytes!("../static/category-status.png")) }),
		)
		.route(
			"/trainer-portraits.png",
			get(|| async { png(TRAINER_PORTRAITS) }),
		)
		.route("/api/games", get(list_games))
		.route("/api/games/{id}", get(read_game))
		.route("/api/runs", get(list_runs).post(create_run))
		.route("/api/runs/{id}", get(read_run).post(update_run))
		.route("/api/runs/{id}/delete", axum::routing::post(delete_run))
		.route("/api/runs/{id}/overview", get(read_overview))
		.route("/health", get(|| async { "ok" }))
		.merge(sync::routes())
		.layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024))
		.layer(axum::middleware::map_response(
			|mut response: Response| async {
				response
					.headers_mut()
					.entry(header::CACHE_CONTROL)
					.or_insert(header::HeaderValue::from_static("no-store"));
				response
			},
		))
		.with_state(Arc::new(app))
}

async fn index() -> Html<&'static str> {
	Html(include_str!("../static/index.html"))
}

async fn styles() -> impl IntoResponse {
	(
		[(header::CONTENT_TYPE, "text/css; charset=utf-8")],
		include_str!("../static/style.css"),
	)
}

fn javascript(source: impl IntoResponse) -> impl IntoResponse {
	(
		[(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
		source,
	)
}

async fn script() -> impl IntoResponse {
	javascript(include_str!("../static/app.js"))
}

const SHOWDOWN_BRIDGE: &str = include_str!("../static/showdown-bridge.mjs");
const SHOWDOWN_CALC: &str = include_str!("../static/showdown-calc.mjs");

async fn worker(State(app): State<Shared>) -> impl IntoResponse {
	let mut digest = Context::new(&SHA256);
	for resource in [
		app.browser.as_ref(),
		include_bytes!("../static/index.html").as_slice(),
		include_bytes!("../static/style.css").as_slice(),
		include_bytes!("../static/app.js").as_slice(),
		SHOWDOWN_BRIDGE.as_bytes(),
		SHOWDOWN_CALC.as_bytes(),
		include_bytes!("../static/offline.js").as_slice(),
		include_bytes!("../static/devices.js").as_slice(),
		include_bytes!("../static/save-files.js").as_slice(),
		include_bytes!("../static/worker.js").as_slice(),
		include_bytes!("../static/manifest.webmanifest").as_slice(),
		include_bytes!("../static/category-physical.png").as_slice(),
		include_bytes!("../static/category-special.png").as_slice(),
		include_bytes!("../static/category-status.png").as_slice(),
		TRAINER_PORTRAITS,
	] {
		digest.update(resource);
	}
	for game in app.games.values() {
		digest.update(&serde_json::to_vec(game).expect("serializable catalog"));
	}
	let hash = digest.finish().as_ref()[..8]
		.iter()
		.map(|byte| format!("{byte:02x}"))
		.collect::<String>();
	javascript(include_str!("../static/worker.js").replace("__BUILD__", &hash))
}

fn png(source: &'static [u8]) -> impl IntoResponse {
	([(header::CONTENT_TYPE, "image/png")], source)
}

const TRAINER_PORTRAITS: &[u8] = include_bytes!("../static/trainer-portraits.png");

async fn pokemon_icons() -> impl IntoResponse {
	immutable_png(include_bytes!("../static/pokemon-icons-v6.png"))
}

async fn badge_icons() -> impl IntoResponse {
	immutable_png(include_bytes!("../static/badges-v2.png"))
}

fn immutable_png(bytes: &'static [u8]) -> impl IntoResponse {
	(
		[
			(header::CONTENT_TYPE, "image/png"),
			(header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
		],
		bytes,
	)
}

async fn wasm(State(app): State<Shared>) -> impl IntoResponse {
	(
		[(header::CONTENT_TYPE, "application/wasm")],
		app.browser.clone(),
	)
}

async fn list_games(State(app): State<Shared>) -> Json<Value> {
	let mut games: Vec<_> = app.games.values().collect();
	games.sort_by_key(|game| (game.generation, game.name.as_str()));
	Json(json!(games
		.into_iter()
		.map(|game| json!({"id": game.id, "name": game.name}))
		.collect::<Vec<_>>()))
}

async fn read_game(State(app): State<Shared>, Path(id): Path<String>) -> ApiResult<Value> {
	let game = app
		.games
		.get(&id)
		.ok_or_else(|| ApiError::not_found("Game not found"))?;
	Ok(Json(json!(game)))
}

async fn list_runs(State(app): State<Shared>, headers: HeaderMap) -> ApiResult<Value> {
	sync::allow_runs(&app.store, &headers)?;
	app.store.read(run_labels).map_err(ApiError::storage)
}

fn run_labels(runs: &BTreeMap<u64, Run>) -> Json<Value> {
	Json(json!(runs
		.iter()
		.map(|(&id, run)| RunLabel {
			id,
			game_id: &run.game_id
		})
		.collect::<Vec<_>>()))
}

async fn create_run(
	State(app): State<Shared>,
	headers: HeaderMap,
	Json(input): Json<NewRun>,
) -> ApiResult<Value> {
	sync::allow_runs(&app.store, &headers)?;
	let game = app
		.games
		.get(&input.game_id)
		.ok_or_else(|| ApiError::not_found("Game not found"))?;
	let mut run = Run::new(game);
	run.view_options = input.view_options;
	app.store.change(|runs, next_id| {
		let id = *next_id;
		*next_id = id
			.checked_add(1)
			.ok_or_else(|| ApiError::bad_request("Run IDs exhausted"))?;
		let output = snapshot(id, &run, game, false)?;
		runs.insert(id, run);
		Ok(output)
	})
}

async fn read_run(
	State(app): State<Shared>,
	Path(id): Path<u64>,
	headers: HeaderMap,
) -> ApiResult<Value> {
	sync::allow_runs(&app.store, &headers)?;
	read_snapshot(&app, id, false)
}

#[derive(Deserialize)]
struct OverlayAccess {
	key: Option<String>,
}

async fn read_overview(
	State(app): State<Shared>,
	Path(id): Path<u64>,
	Query(access): Query<OverlayAccess>,
	headers: HeaderMap,
) -> ApiResult<Value> {
	sync::allow_overview(
		&app.store,
		&headers,
		app.overlay_key.as_deref(),
		access.key.as_deref(),
	)?;
	read_snapshot(&app, id, true)
}

fn read_snapshot(app: &App, id: u64, overview: bool) -> ApiResult<Value> {
	app.store
		.read(|runs| {
			let run = runs
				.get(&id)
				.ok_or_else(|| ApiError::not_found("Run not found"))?;
			snapshot(id, run, run_game(app, run)?, overview)
		})
		.map_err(ApiError::storage)?
}

async fn update_run(
	State(app): State<Shared>,
	Path(id): Path<u64>,
	headers: HeaderMap,
	Json(update): Json<Update>,
) -> ApiResult<Value> {
	sync::allow_runs(&app.store, &headers)?;
	app.store.change(|runs, _| {
		let run = runs
			.get_mut(&id)
			.ok_or_else(|| ApiError::not_found("Run not found"))?;
		check_revision(run, update.revision)?;
		let game = run_game(&app, run)?;
		run.apply(game, update.action)
			.map_err(ApiError::bad_request)?;
		snapshot(id, run, game, false)
	})
}

async fn delete_run(
	State(app): State<Shared>,
	Path(id): Path<u64>,
	headers: HeaderMap,
	Json(input): Json<DeleteRun>,
) -> ApiResult<Value> {
	sync::allow_runs(&app.store, &headers)?;
	app.store.change(|runs, _| {
		let run = runs
			.get(&id)
			.ok_or_else(|| ApiError::not_found("Run not found"))?;
		check_revision(run, input.revision)?;
		runs.remove(&id);
		Ok(run_labels(runs))
	})
}

fn check_revision(run: &Run, revision: u64) -> Result<(), ApiError> {
	if run.revision != revision {
		return Err(ApiError(
			StatusCode::CONFLICT,
			"The run changed in another window. Review the new state and try again.".into(),
		));
	}
	Ok(())
}

fn run_game<'a>(app: &'a App, run: &Run) -> Result<&'a Game, ApiError> {
	app.games
		.get(&run.game_id)
		.ok_or_else(|| ApiError::not_found("The catalog for this run is unavailable"))
}

fn snapshot(id: u64, run: &Run, game: &Game, overview: bool) -> ApiResult<Value> {
	let summary = run.summary(game).map_err(ApiError::bad_request)?;
	let next = summary
		.next_battle
		.as_deref()
		.and_then(|key| game.entry(key))
		.and_then(|entry| {
			entry.battle_with_opponent(run.starter(game), run.opponent_choice.as_deref())
		})
		.map(|battle| battle.name);
	let lock = summary
		.next_lock
		.as_deref()
		.filter(|_| run.view_options.show_area_locks)
		.and_then(|key| game.entry(key))
		.filter(|entry| run.lock_status(&entry.id) == nuzlocke_core::LockStatus::Active)
		.map(|entry| entry.label());
	if overview {
		return Ok(Json(json!({
			"id": id, "game": game.name, "summary": summary,
			"next_battle_name": next, "active_lock_name": lock,
		})));
	}
	Ok(Json(json!({ "id": id, "run": run, "summary": summary })))
}

fn bundled_games() -> Result<BTreeMap<String, Game>, String> {
	let catalogs = [
		include_str!("../../data/games/alpha-sapphire.toml"),
		include_str!("../../data/games/black-2.toml"),
		include_str!("../../data/games/black.toml"),
		include_str!("../../data/games/blue.toml"),
		include_str!("../../data/games/brilliant-diamond.toml"),
		include_str!("../../data/games/crystal.toml"),
		include_str!("../../data/games/diamond.toml"),
		include_str!("../../data/games/emerald.toml"),
		include_str!("../../data/games/firered.toml"),
		include_str!("../../data/games/gold.toml"),
		include_str!("../../data/games/heartgold.toml"),
		include_str!("../../data/games/leafgreen.toml"),
		include_str!("../../data/games/lets-go-eevee.toml"),
		include_str!("../../data/games/lets-go-pikachu.toml"),
		include_str!("../../data/games/moon.toml"),
		include_str!("../../data/games/omega-ruby.toml"),
		include_str!("../../data/games/pearl.toml"),
		include_str!("../../data/games/platinum.toml"),
		include_str!("../../data/games/red.toml"),
		include_str!("../../data/games/ruby.toml"),
		include_str!("../../data/games/sapphire.toml"),
		include_str!("../../data/games/scarlet.toml"),
		include_str!("../../data/games/shield.toml"),
		include_str!("../../data/games/shining-pearl.toml"),
		include_str!("../../data/games/silver.toml"),
		include_str!("../../data/games/soulsilver.toml"),
		include_str!("../../data/games/sun.toml"),
		include_str!("../../data/games/sword.toml"),
		include_str!("../../data/games/ultra-moon.toml"),
		include_str!("../../data/games/ultra-sun.toml"),
		include_str!("../../data/games/violet.toml"),
		include_str!("../../data/games/white-2.toml"),
		include_str!("../../data/games/white.toml"),
		include_str!("../../data/games/x.toml"),
		include_str!("../../data/games/y.toml"),
		include_str!("../../data/games/yellow.toml"),
	];
	catalogs
		.into_iter()
		.map(|source| {
			let mut game = Game::from_toml(source)?;
			match game.id.as_str() {
				"platinum" => {
					game.load_calc(include_str!("../../data/calc/hgss.toml"))?;
				}
				"heartgold" | "soulsilver" => {
					game.load_calc(include_str!("../../data/calc/hgss.toml"))?;
				}
				"ultra-sun" | "ultra-moon" => {
					game.load_calc(include_str!("../../data/calc/usum.toml"))?;
				}
				"x" | "y" => {
					let moves = std::mem::take(&mut game.moves);
					game.load_calc_with_overrides(
						include_str!("../../data/calc/usum.toml"),
						Some(include_str!("../../data/calc/xy-overrides.toml")),
					)?;
					game.moves.extend(moves);
					if let Some(calc) = &mut game.calc {
						let gen6_moves: std::collections::HashSet<&str> = calc
							.move_names
							.iter()
							.take(622)
							.map(String::as_str)
							.collect();
						game.moves
							.retain(|name, _| gen6_moves.contains(name.as_str()));
						calc.species
							.retain(|species, _| game.pokedex.contains_key(species));
					}
				}
				_ => {}
			}
			let move_data = match game.generation {
				1 => include_str!("../../data/moves/gen1.toml"),
				2 => include_str!("../../data/moves/gen2.toml"),
				3 => include_str!("../../data/moves/gen3.toml"),
				4 => include_str!("../../data/moves/gen4.toml"),
				5 => include_str!("../../data/moves/gen5.toml"),
				6 => include_str!("../../data/moves/gen6.toml"),
				7 => include_str!("../../data/moves/gen7.toml"),
				8 => include_str!("../../data/moves/gen8.toml"),
				9 => include_str!("../../data/moves/gen9.toml"),
				_ => return Err(format!("Missing move data for {}", game.id)),
			};
			game.load_moves(move_data)?;
			let learnsets = match game.id.as_str() {
				"red" | "blue" | "yellow" => include_str!("../../data/learnsets/gen1.toml"),
				"gold" | "silver" | "crystal" => include_str!("../../data/learnsets/gen2.toml"),
				"ruby" | "sapphire" | "emerald" => include_str!("../../data/learnsets/gen3rs.toml"),
				"firered" | "leafgreen" => include_str!("../../data/learnsets/gen3frlg.toml"),
				"diamond" | "pearl" | "heartgold" | "soulsilver" => {
					include_str!("../../data/learnsets/main4.toml")
				}
				"platinum" => include_str!("../../data/learnsets/gen4pt.toml"),
				"black" | "white" => include_str!("../../data/learnsets/gen5bw1.toml"),
				"black-2" | "white-2" => include_str!("../../data/learnsets/main5.toml"),
				"x" | "y" => include_str!("../../data/learnsets/gen6xy.toml"),
				"omega-ruby" | "alpha-sapphire" => include_str!("../../data/learnsets/main6.toml"),
				"sun" | "moon" => include_str!("../../data/learnsets/gen7sm.toml"),
				"ultra-sun" | "ultra-moon" => include_str!("../../data/learnsets/main7.toml"),
				"lets-go-pikachu" | "lets-go-eevee" => {
					include_str!("../../data/learnsets/gen7letsgo.toml")
				}
				"sword" | "shield" => include_str!("../../data/learnsets/gen8.toml"),
				"brilliant-diamond" | "shining-pearl" => {
					include_str!("../../data/learnsets/gen8bdsp.toml")
				}
				"scarlet" | "violet" => include_str!("../../data/learnsets/main9.toml"),
				_ => return Err(format!("Missing learnset source for {}", game.id)),
			};
			game.load_learnsets(learnsets)?;
			let encounters = match game.id.as_str() {
				"emerald" => Some(include_str!("../../data/encounters/emerald.json")),
				"platinum" => Some(include_str!("../../data/encounters/platinum.json")),
				"x" => Some(include_str!("../../data/encounters/x.json")),
				"y" => Some(include_str!("../../data/encounters/y.json")),
				"heartgold" => Some(include_str!("../../data/encounters/heartgold.json")),
				"soulsilver" => Some(include_str!("../../data/encounters/soulsilver.json")),
				"black" => Some(include_str!("../../data/encounters/black.json")),
				"white" => Some(include_str!("../../data/encounters/white.json")),
				"black-2" => Some(include_str!("../../data/encounters/black-2.json")),
				"white-2" => Some(include_str!("../../data/encounters/white-2.json")),
				_ => None,
			};
			if let Some(encounters) = encounters {
				game.load_encounter_tables(encounters)?;
			}
			if matches!(
				game.id.as_str(),
				"emerald" | "platinum" | "heartgold" | "soulsilver" | "x" | "y" | "black-2" | "white-2"
			) {
				game.validate_trainer_calc_data()?;
			}
			Ok((game.id.clone(), game))
		})
		.collect()
}
