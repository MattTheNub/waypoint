use crate::{store::Store, ApiError, ApiResult, Shared};
use axum::{
	extract::{Path, State},
	http::{header, HeaderMap, StatusCode, Uri},
	routing::{get, post},
	Json, Router,
};
use nuzlocke_core::sync::{Change, Conflict, SyncReply, SyncRequest};
use ring::{
	digest,
	rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
	collections::{BTreeMap, BTreeSet},
	io,
	process::Command,
	time::{SystemTime, UNIX_EPOCH},
};

pub const CLIENT_IDS_START: u64 = 1 << 51;
const LAST_CLIENT_ID: u64 = (1 << 53) - 1;
const INVITE_LIFETIME: u64 = 600;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct SyncState {
	pub cursor: u64,
	received: BTreeSet<String>,
	auth: Option<Auth>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Auth {
	recovery: String,
	devices: BTreeMap<String, Device>,
	#[serde(default)]
	invites: BTreeMap<String, u64>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Device {
	id: String,
	label: String,
}

#[derive(Deserialize)]
struct Join {
	code: String,
	label: String,
}

#[derive(Deserialize)]
struct Invite {
	origin: String,
}

fn hex(bytes: &[u8]) -> String {
	use std::fmt::Write;
	let mut output = String::with_capacity(bytes.len() * 2);
	for byte in bytes {
		let _ = write!(output, "{byte:02x}");
	}
	output
}

fn secret() -> Result<String, ApiError> {
	let mut bytes = [0; 32];
	SystemRandom::new()
		.fill(&mut bytes)
		.map_err(|_| ApiError::storage(io::Error::other("Could not generate a secure key")))?;
	Ok(hex(&bytes))
}

fn hash(token: &str) -> String {
	hex(digest::digest(&digest::SHA256, token.as_bytes()).as_ref())
}

fn token(headers: &HeaderMap) -> Option<String> {
	let value = headers
		.get(header::AUTHORIZATION)?
		.to_str()
		.ok()?
		.strip_prefix("Bearer ")?;
	valid_key(value).then(|| hash(value))
}

fn valid_key(value: &str) -> bool {
	value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn unauthorized() -> ApiError {
	ApiError(StatusCode::UNAUTHORIZED, "Link this device to sync.".into())
}

fn now() -> u64 {
	SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.unwrap_or_default()
		.as_secs()
}

pub(crate) fn enable(store: &Store) -> Result<Option<String>, ApiError> {
	store.change_state(|state| {
		if state.sync.auth.is_some() {
			return Ok((None, false));
		}
		let key = secret()?;
		state.sync.auth = Some(Auth {
			recovery: hash(&key),
			devices: BTreeMap::new(),
			invites: BTreeMap::new(),
		});
		Ok((Some(key), true))
	})
}

pub(crate) fn routes() -> Router<Shared> {
	Router::new()
		.route("/api/sync", post(sync))
		.route("/api/devices", get(status))
		.route("/api/devices/pair", post(join))
		.route("/api/devices/invite", post(invite))
		.route("/api/devices/recovery", post(recovery))
		.route("/api/devices/{id}/unlink", post(unlink))
}

pub(crate) fn allow_runs(store: &Store, headers: &HeaderMap) -> Result<(), ApiError> {
	let digest = token(headers);
	store
		.read_state(|state| require_device(&state.sync, digest.as_deref()).map(|_| ()))
		.map_err(ApiError::storage)?
}

pub(crate) fn allow_overview(
	store: &Store,
	headers: &HeaderMap,
	configured_key: Option<&str>,
	key: Option<&str>,
) -> Result<(), ApiError> {
	if configured_key
		.zip(key)
		.is_some_and(|(expected, value)| hash(expected) == hash(value))
	{
		return Ok(());
	}
	allow_runs(store, headers)
}

fn require_device<'a>(
	state: &'a SyncState,
	digest: Option<&str>,
) -> Result<Option<&'a Device>, ApiError> {
	let Some(auth) = &state.auth else {
		return Ok(None);
	};
	digest
		.and_then(|digest| auth.devices.get(digest))
		.map(Some)
		.ok_or_else(unauthorized)
}

async fn status(State(app): State<Shared>, headers: HeaderMap) -> ApiResult<Value> {
	let digest = token(&headers);
	let status = app
		.store
		.read_state(|state| {
			let Some(auth) = &state.sync.auth else {
				return json!({ "required": false, "devices": [] });
			};
			let device = digest.as_ref().and_then(|digest| auth.devices.get(digest));
			json!({
				"required": true,
				"device": device,
				"devices": device.map(|_| auth.devices.values().collect::<Vec<_>>()).unwrap_or_default()
			})
		})
		.map_err(ApiError::storage)?;
	Ok(Json(status))
}

async fn join(State(app): State<Shared>, Json(join): Json<Join>) -> ApiResult<Value> {
	if !valid_key(join.code.trim()) {
		return Err(ApiError::bad_request(
			"Enter a valid pairing code or recovery key.",
		));
	}
	let code = hash(join.code.trim());
	let label = join.label.trim().chars().take(50).collect::<String>();
	if label.is_empty() {
		return Err(ApiError::bad_request("Give this device a name."));
	}
	let key = secret()?;
	let device = Device {
		id: secret()?[..24].into(),
		label,
	};
	app.store.change_state(|state| {
		let auth = state.sync.auth.as_mut().ok_or_else(unauthorized)?;
		auth.invites.retain(|_, expires| *expires > now());
		if code != auth.recovery && auth.invites.remove(&code).is_none() {
			return Err(ApiError::bad_request(
				"This pairing link has expired or was already used.",
			));
		}
		auth.devices.insert(hash(&key), device.clone());
		Ok((Json(json!({ "token": key, "device": device })), true))
	})
}

async fn invite(
	State(app): State<Shared>,
	headers: HeaderMap,
	Json(invite): Json<Invite>,
) -> ApiResult<Value> {
	let digest = token(&headers);
	let origin: Uri = invite.origin.parse().map_err(ApiError::bad_request)?;
	if !matches!(origin.scheme_str(), Some("http" | "https"))
		|| origin.authority().is_none()
		|| origin.path() != "/"
		|| origin.query().is_some()
		|| invite.origin.len() > 254
	{
		return Err(ApiError::bad_request("Invalid Waypoint address."));
	}
	let code = secret()?;
	let digest_code = hash(&code);
	app.store.change_state(|state| {
		require_device(&state.sync, digest.as_deref())?.ok_or_else(unauthorized)?;
		let auth = state.sync.auth.as_mut().unwrap();
		auth.invites.retain(|_, expires| *expires > now());
		if auth.invites.len() >= 32 {
			return Err(ApiError::bad_request(
				"Use an existing invitation or wait for it to expire.",
			));
		}
		auth.invites.insert(digest_code, now() + INVITE_LIFETIME);
		Ok(((), true))
	})?;
	let link = format!("{}/#pair={code}", invite.origin.trim_end_matches('/'));
	let qr = tokio::task::spawn_blocking({
		let link = link.clone();
		move || {
			let result = Command::new("qrencode")
				.args(["-t", "SVG", "-o", "-", "--", &link])
				.output()
				.ok()?;
			result
				.status
				.success()
				.then(|| String::from_utf8_lossy(&result.stdout).into_owned())
		}
	})
	.await
	.ok()
	.flatten();
	Ok(Json(json!({ "link": link, "qr": qr })))
}

async fn recovery(State(app): State<Shared>, headers: HeaderMap) -> ApiResult<Value> {
	let digest = token(&headers);
	let key = secret()?;
	app.store.change_state(|state| {
		require_device(&state.sync, digest.as_deref())?.ok_or_else(unauthorized)?;
		state.sync.auth.as_mut().unwrap().recovery = hash(&key);
		Ok((Json(json!({ "key": key })), true))
	})
}

async fn unlink(
	State(app): State<Shared>,
	headers: HeaderMap,
	Path(id): Path<String>,
) -> ApiResult<Value> {
	let digest = token(&headers);
	app.store.change_state(|state| {
		let caller = require_device(&state.sync, digest.as_deref())?.ok_or_else(unauthorized)?;
		if caller.id == id {
			return Err(ApiError::bad_request(
				"Unlink this device from a different device.",
			));
		}
		let auth = state.sync.auth.as_mut().unwrap();
		let previous = auth.devices.len();
		auth.devices.retain(|_, device| device.id != id);
		let removed = auth.devices.len() < previous;
		if removed {
			auth.invites.clear();
		}
		Ok((Json(json!({ "removed": removed })), removed))
	})
}

async fn sync(
	State(app): State<Shared>,
	headers: HeaderMap,
	Json(input): Json<SyncRequest>,
) -> ApiResult<SyncReply> {
	let digest = token(&headers);
	if input.edits.len() > 256
		|| input.edits.iter().any(|edit| {
			edit.id.len() != 32
				|| !edit.id.bytes().all(|b| b.is_ascii_hexdigit())
				|| !(1..=LAST_CLIENT_ID).contains(&edit.run_id)
				|| (matches!(edit.change, Change::Create { .. }) && edit.run_id < CLIENT_IDS_START)
		}) {
		return Err(ApiError::bad_request("Invalid sync edit."));
	}
	app.store.change_state(|state| {
		require_device(&state.sync, digest.as_deref())?;
		let mut applied = Vec::new();
		let mut conflicts = Vec::new();
		let mut blocked = BTreeMap::<u64, BTreeSet<String>>::new();
		let mut dirty = false;
		for edit in input.edits {
			if state.sync.received.contains(&edit.id) {
				applied.push(edit.id);
				continue;
			}
			let target = edit.change.target();
			if blocked.get(&edit.run_id).is_some_and(|targets| {
				targets.contains("") || targets.contains(&target) || target.is_empty()
			}) {
				continue;
			}
			let run = state.runs.get(&edit.run_id);
			let remote = edit.change.value(run);
			let game_id = match &edit.change {
				Change::Create { game_id, .. } => Some(game_id),
				_ => run.map(|run| &run.game_id),
			};
			let game = game_id.and_then(|game_id| app.games.get(game_id));
			let problem = if remote == edit.after && !matches!(edit.change, Change::Create { .. }) {
				None
			} else if remote != edit.before {
				let message = if run.is_none() {
					"The synced run was deleted."
				} else {
					"Both devices changed this entry."
				};
				let can_replace =
					game.is_some_and(|game| edit.change.apply(game, run.cloned()).is_ok());
				Some((message.into(), can_replace))
			} else if let Some(game) = game {
				match edit.change.apply(game, run.cloned()) {
					Ok(Some(run)) => {
						state.runs.insert(edit.run_id, run);
						state.sync.cursor += 1;
						None
					}
					Ok(None) => {
						state.runs.remove(&edit.run_id);
						state.sync.cursor += 1;
						None
					}
					Err(error) => Some((error, false)),
				}
			} else {
				Some((
					if run.is_none() {
						"This run was deleted."
					} else {
						"This game is unavailable on the server."
					}
					.into(),
					false,
				))
			};
			if let Some((description, can_replace)) = problem {
				blocked
					.entry(edit.run_id)
					.or_default()
					.insert(target.clone());
				conflicts.push(Conflict {
					id: edit.id,
					target,
					remote,
					description,
					can_replace,
				});
			} else {
				state.sync.received.insert(edit.id.clone());
				applied.push(edit.id);
				dirty = true;
			}
		}
		let cursor = state.sync.cursor;
		let runs = (input.cursor != Some(cursor)).then(|| state.runs.clone());
		Ok((
			Json(SyncReply {
				cursor,
				runs,
				applied,
				conflicts,
			}),
			dirty,
		))
	})
}
