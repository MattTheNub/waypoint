use crate::app::{caught_name, App, GameLabel, Overview, PickerChoice, Snapshot, View};
use nuzlocke_core::{
	different_original_trainer, hidden_power, save_encounter_options, save_trade_options, Badge,
	BagItem, BattleFormat, BattleKind, BattlePlan, Catch, Detail, Encounter, Entry, Game,
	LockScope, LockStatus, Method, MoveCategory, Opponent, Pokemon, RouteStop, Run,
	SaveProposalKind, SaveReview, SaveSnapshot, SpeciesInfo, Summary, Trainer, TrainerRoute,
	ViewOptions, MAX_SAVE_BYTES, NATURES,
};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::num::NonZeroU8;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct TrainerCreditCatalog {
	sprite: Vec<TrainerCredit>,
}

#[derive(Deserialize)]
struct TrainerCredit {
	slot: u16,
	file: String,
	artist: String,
}

fn trainer_credits() -> &'static TrainerCreditCatalog {
	static CREDITS: OnceLock<TrainerCreditCatalog> = OnceLock::new();
	CREDITS.get_or_init(|| {
		toml::from_str(include_str!("../trainer-credits.toml"))
			.expect("bundled trainer credits should be valid TOML")
	})
}

fn trainer_credit(slot: u16) -> Option<&'static TrainerCredit> {
	trainer_credits()
		.sprite
		.iter()
		.find(|credit| credit.slot == slot)
}

fn trainer_credit_label(url: Option<&str>) -> String {
	url.and_then(|url| url.strip_prefix("/trainer-portraits.png#"))
		.and_then(|slot| slot.parse::<u16>().ok())
		.and_then(trainer_credit)
		.map_or_else(String::new, |credit| {
			format!(
				r#"<small class="sprite-credit">Sprite by {}</small>"#,
				escape(&credit.artist)
			)
		})
}

fn credits_footer() -> String {
	let artists = trainer_credits()
		.sprite
		.iter()
		.map(|credit| credit.artist.as_str())
		.collect::<BTreeSet<_>>()
		.into_iter()
		.map(escape)
		.collect::<Vec<_>>()
		.join(", ");
	let github = r#"<a class="footer-github" href="https://github.com/mattthenub/waypoint" target="_blank" rel="noopener" aria-label="Waypoint on GitHub" title="Waypoint on GitHub"><svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M6.766 11.328c-2.063-.25-3.516-1.734-3.516-3.656 0-.781.281-1.625.75-2.188-.203-.515-.172-1.609.063-2.062.625-.078 1.468.25 1.968.703.594-.187 1.219-.281 1.985-.281.765 0 1.39.094 1.953.265.484-.437 1.344-.765 1.969-.687.218.422.25 1.515.046 2.047.5.593.766 1.39.766 2.203 0 1.922-1.453 3.375-3.547 3.64.531.344.89 1.094.89 1.954v1.625c0 .468.391.734.86.547C13.781 14.359 16 11.53 16 8.03 16 3.61 12.406 0 7.984 0 3.563 0 0 3.61 0 8.031a7.88 7.88 0 0 0 5.172 7.422c.422.156.828-.125.828-.547v-1.25c-.219.094-.5.156-.75.156-1.031 0-1.64-.562-2.078-1.609-.172-.422-.36-.672-.719-.719-.187-.015-.25-.093-.25-.187 0-.188.313-.328.625-.328.453 0 .844.281 1.25.86.313.452.64.655 1.031.655s.641-.14 1-.5c.266-.265.47-.5.657-.656"/></svg></a>"#;
	format!(
		r#"<footer class="wrap"><a href="https://mattthenub.dev/nuzlocke" target="_blank" rel="noopener">Nuzlocke rules reference</a><span>This project would not be possible without the great work on <a href="https://github.com/smogon/pokemon-showdown" target="_blank" rel="noopener">Pokémon Showdown</a>.</span>{github}<details class="credits"><summary>Credits</summary><p>Showdown trainer sprites: {artists}. <a href="https://play.pokemonshowdown.com/sprites/trainers/?filter=credited" target="_blank" rel="noopener">Artist credits and sprites</a></p><p>Damage calculator adapted from <a href="https://github.com/smogon/damage-calc" target="_blank" rel="noopener">Pokémon Showdown</a>.</p></details></footer>"#
	)
}

pub fn escape(value: &str) -> String {
	let mut output = String::with_capacity(value.len());
	for ch in value.chars() {
		match ch {
			'&' => output.push_str("&amp;"),
			'<' => output.push_str("&lt;"),
			'>' => output.push_str("&gt;"),
			'"' => output.push_str("&quot;"),
			'\'' => output.push_str("&#39;"),
			_ => output.push(ch),
		}
	}
	output
}

fn button(command: &str, value: &str, label: &str, style: &str) -> String {
	format!(
		r#"<button type="button" class="button {style}" data-command="{command}" data-value="{}">{label}</button>"#,
		escape(value),
	)
}

fn jump_button(class: &str) -> String {
	format!(
		r#"<button type="button" class="button jump-button {class}" data-command="jump_next" aria-label="Jump to next"><span class="jump-label">Jump to next</span><span class="jump-arrow" aria-hidden="true">↓</span></button>"#
	)
}

fn settings_menu(content: &str) -> String {
	format!(
		r#"<details class="toolbar-menu" id="run-settings"><summary class="button icon-only" aria-label="Run settings" title="Run settings">{}</summary><div class="toolbar-menu-panel">{content}</div></details>"#,
		control_icon("settings"),
	)
}

fn control_icon(name: &str) -> String {
	control_icon_with_class(name, "")
}

fn control_icon_with_class(name: &str, extra_class: &str) -> String {
	let svg = match name {
		"search" => include_str!("../icons/search.svg"),
		"miss" => include_str!("../icons/x.svg"),
		"faint" => include_str!("../icons/skull.svg"),
		"undo" => include_str!("../icons/undo-2.svg"),
		"locked" => include_str!("../icons/lock-keyhole.svg"),
		"unlocked" => include_str!("../icons/lock-keyhole-open.svg"),
		"heal" => include_str!("../icons/plus.svg"),
		"warning" => include_str!("../icons/triangle-alert.svg"),
		"sync" => include_str!("../icons/refresh-cw.svg"),
		"settings" => include_str!("../icons/settings.svg"),
		"save" => include_str!("../icons/save.svg"),
		"devices" => include_str!("../icons/monitor-smartphone.svg"),
		"sync-ok" => include_str!("../icons/circle-check.svg"),
		"sync-wait" => include_str!("../icons/clock-3.svg"),
		"sync-alert" => include_str!("../icons/circle-alert.svg"),
		"trainer" => include_str!("../icons/user-round.svg"),
		"double" => include_str!("../icons/users-round.svg"),
		"multi" => include_str!("../icons/users.svg"),
		_ => return String::new(),
	};
	let (_, svg) = svg
		.split_once("<svg")
		.expect("Lucide asset should contain SVG");
	format!("<svg aria-hidden=\"true\"{svg}")
		.replacen(
			"class=\"lucide",
			&format!("class=\"control-icon {extra_class}lucide"),
			1,
		)
		.replace('\n', "")
}

fn picked(selected: bool) -> &'static str {
	if selected {
		" selected"
	} else {
		""
	}
}

pub fn option(value: &str, label: &str, selected: bool) -> String {
	format!(
		r#"<option value="{}"{}>{}</option>"#,
		escape(value),
		picked(selected),
		escape(label)
	)
}

fn format_name(pokemon: &Pokemon) -> String {
	if pokemon.nickname.is_empty() {
		pokemon.species.clone()
	} else {
		format!("{} ({})", pokemon.nickname, pokemon.species)
	}
}

fn kind_label(kind: BattleKind) -> &'static str {
	match kind {
		BattleKind::Gym => "Gym Leader",
		BattleKind::Totem => "Totem",
		BattleKind::Kahuna => "Kahuna",
		BattleKind::EliteFour => "Elite Four",
		BattleKind::EliteFourRematch => "Elite Four rematch",
		BattleKind::Champion => "Champion",
		BattleKind::Story | BattleKind::Participation => "Story battle",
	}
}

fn method_label(method: Method) -> &'static str {
	match method {
		Method::Starter => "Starter",
		Method::Wild => "Wild encounter",
		Method::Static => "Static encounter",
		Method::Gift => "Gift",
		Method::Hatched => "Hatched",
	}
}

pub fn page(app: &App, snapshot: &Snapshot, game: &Game) -> String {
	let id = snapshot.id;
	let current = |view| {
		if app.view == view {
			r#" aria-current="page""#
		} else {
			""
		}
	};
	let tracker_link = current(View::Tracker);
	let box_link = current(View::Box);
	let planner_link = current(View::Planner);
	let dex_link = current(View::Dex);
	let sync = device_controls();
	let save_controls = if nuzlocke_core::supports_save_import(game) {
		format!(
			r#"<span class="save-controls"><button type="button" class="button plain icon-only" data-command="save_review_open" data-value="" aria-label="Import save" title="Import save">{}</button><button class="button plain" type="button" data-check-save hidden>Check save</button></span>"#,
			control_icon("save"),
		)
	} else {
		String::new()
	};
	let header_jump = if matches!(app.view, View::Tracker | View::Planner) {
		jump_button("header-jump")
	} else {
		String::new()
	};
	let mut html = format!(
		r#"<header class="topbar"><div class="wrap">
      <a href="/?run={id}" class="brand" data-command="mode" data-value="tracker">Waypoint</a>
      <nav class="navigation" aria-label="Views">
        <a href="/?run={id}"{tracker_link} data-command="mode" data-value="tracker">Tracker</a>
        <a href="/?run={id}#box"{box_link} data-command="mode" data-value="box">Box</a>
        <a href="/?run={id}#planner"{planner_link} data-command="mode" data-value="planner">Planner</a>
		<a href="/?run={id}#dex"{dex_link} data-command="mode" data-value="dex">Pokédex</a>
      </nav>
	  <div class="run-overview">{header_jump}<dl class="run-stats" aria-label="Run statistics">{stats}</dl>{save_controls}</div>
      {sync}
    </div></header>
    <main class="wrap" data-run="{id}" data-save-sync="{save_sync}">"#,
		stats = run_stats(&snapshot.summary),
		save_sync = snapshot.run.save_import.as_ref().is_some_and(|s| s.enabled),
	);
	let content = match app.view {
		View::Tracker => tracker(app, snapshot, game),
		View::Box => box_view(snapshot, game),
		View::Planner => planner(snapshot, game),
		View::Dex => dex_view(app, snapshot, game),
	};
	html.push_str(&content);
	html.push_str("</main>");
	html.push_str(&credits_footer());
	html
}

fn tracker(app: &App, snapshot: &Snapshot, game: &Game) -> String {
	let run = &snapshot.run;
	let run_options: String = app
		.runs
		.iter()
		.map(|saved| {
			let game_name = app
				.games
				.iter()
				.find(|game| game.id == saved.game_id)
				.map_or(saved.game_id.as_str(), |game| game.name.as_str());
			let id = saved.id.to_string();
			let label = if app.runs.iter().any(|other| other.id != saved.id && other.game_id == saved.game_id) {
				format!("{game_name} · Run {id}")
			} else {
				game_name.to_string()
			};
			format!(r#"<button type="button" class="run-menu-choice" data-command="choose_run" data-value="{id}" aria-current="{}">{}</button>"#, saved.id == snapshot.id, escape(&label))
		})
		.collect();
	let run_label = if app
		.runs
		.iter()
		.any(|other| other.id != snapshot.id && other.game_id == run.game_id)
	{
		format!("{} · Run {}", game.name, snapshot.id)
	} else {
		game.name.clone()
	};
	let stop_save_sync = if run.save_import.as_ref().is_some_and(|s| s.enabled) {
		button("stop_save_sync", "", "Stop save sync", "plain")
	} else {
		String::new()
	};
	let view_controls = view_controls(
		run.view_options,
		matches!(game.id.as_str(), "heartgold" | "soulsilver")
			.then_some(run.include_kanto_sequence),
		game,
		run,
	);
	let league_entry = league_entry(run, game);
	let mut stages = String::new();
	let mut stage_options = String::from(r#"<option value="">Jump to stage</option>"#);
	for (index, stage) in game.stages.iter().enumerate() {
		if stage.kanto && !run.include_kanto_sequence {
			continue;
		}
		let rows = group_optional_areas(
			stage.entries.iter().filter_map(|entry| {
				timeline(entry, run, game, false, league_entry).map(|row| (entry, row))
			}),
			true,
		);
		if rows.is_empty() {
			continue;
		}
		stage_options.push_str(&option(&index.to_string(), &stage.name, false));
		let _ = write!(
			stages,
			r#"<section class="stage">
          <h2 id="stage-{index}" tabindex="-1">{}</h2><ol class="timeline">{rows}</ol></section>"#,
			escape(&stage.name)
		);
	}
	let jump = if !stages.is_empty() {
		format!(
			r#"<select class="select" aria-label="Jump to stage" data-command="jump_stage">{stage_options}</select>"#
		)
	} else {
		stages.push_str(r#"<p class="empty">No entries.</p>"#);
		String::new()
	};
	let run_menu = format!(
		r#"<details class="toolbar-menu" id="run-menu"><summary class="button">{}<span class="menu-caret" aria-hidden="true"></span></summary><div class="toolbar-menu-panel">{run_options}<div class="menu-divider"></div>{}<button type="button" class="run-menu-choice danger" data-command="delete_run">Delete run</button></div></details>"#,
		escape(&run_label),
		button("new", "", "New run", "plain")
	);
	let settings = settings_menu(&format!("{view_controls}{stop_save_sync}"));
	format!(
		r#"
    <header class="page-intro"><h1 id="page-title" tabindex="-1">{game_name}</h1>{page_jump}</header>
    <div class="toolbar">
      <div class="toolbar-group">
		{run_menu}{settings}
		{calc}
      </div>
      <div class="toolbar-group">
		{jump}
      </div>
    </div>
    <div aria-label="Journey">{stages}</div>"#,
		game_name = escape(&game.name),
		calc = if game.calc.is_some() {
			button("calc", "", "Damage calc", "plain")
		} else {
			String::new()
		},
		page_jump = jump_button("page-jump")
	)
}

fn view_controls(
	options: ViewOptions,
	include_kanto: Option<bool>,
	game: &Game,
	run: &Run,
) -> String {
	let toggles: String = [
		("area_locks", "Show area locks", options.show_area_locks),
		("optional_areas", "Show optional areas", options.show_optional_areas),
		("team_caps", "Show team caps", options.show_team_caps),
		("trainer_teams", "Show trainer teams", options.show_trainer_teams),
	]
	.into_iter()
	.map(|(value, label, pressed)| {
		let state = if pressed {
			r#"<span class="setting-state"><span aria-hidden="true">✓</span> On</span>"#
		} else {
			r#"<span class="setting-state">Off</span>"#
		};
		format!(r#"<button class="journey-filter" type="button" id="view-{value}" data-command="toggle_view_option" data-value="{value}" aria-pressed="{pressed}"><span>{label}</span>{state}</button>"#)
	})
	.collect();
	let kanto = include_kanto.map_or_else(String::new, |included| {
		let state = if included {
			r#"<span class="setting-state"><span aria-hidden="true">✓</span> On</span>"#
		} else {
			r#"<span class="setting-state">Off</span>"#
		};
		format!(
			r#"<button class="journey-filter" type="button" id="include-kanto" data-command="toggle_kanto_sequence" aria-pressed="{included}"><span>Include Kanto</span>{state}</button>"#
		)
	});
	let choices: BTreeSet<_> = game
		.entries()
		.flat_map(|entry| match &entry.detail {
			Detail::Battle { opponent_teams, .. } => opponent_teams.keys().collect::<Vec<_>>(),
			Detail::AreaLock { route, .. } | Detail::SideArea { route } => route
				.entries()
				.flat_map(|(trainer, _)| trainer.opponent_teams.keys())
				.collect::<Vec<_>>(),
			_ => Vec::new(),
		})
		.collect();
	let opponents: String = choices.into_iter().map(|name| {
		let selected = run.opponent_choice.as_deref() == Some(name.as_str());
		format!(r#"<button class="journey-filter" type="button" data-command="choose_opponent" data-value="{}" aria-pressed="{selected}"><span>Rival: {}</span><span class="setting-state">{}</span></button>"#,
			escape(name), escape(name), if selected { "✓ Selected" } else { "Select" })
	}).collect();
	format!(
		r#"<div class="journey-filters" role="group" aria-label="Display options">{toggles}{kanto}{opponents}</div>"#
	)
}

fn league_entry<'a>(run: &Run, game: &'a Game) -> Option<&'a str> {
	let mut members = game.entries().filter(|entry| {
		matches!(
			entry.detail,
			Detail::Battle {
				kind: BattleKind::EliteFour,
				..
			}
		)
	});
	let first = members.next()?;
	if std::iter::once(first)
		.chain(members)
		.any(|entry| run.defeated.contains(&entry.id))
	{
		return None;
	}
	Some(first.id.as_str())
}

pub fn starter_previews<'a>(
	snapshot: &Snapshot,
	game: &'a Game,
	open_only: bool,
) -> Vec<(&'a str, String)> {
	let run = &snapshot.run;
	let league = league_entry(run, game);
	game.entries()
		.filter(|entry| match &entry.detail {
			Detail::Battle { starter_teams, .. } => !starter_teams.is_empty(),
			Detail::AreaLock { route, .. } | Detail::SideArea { route } => route
				.entries()
				.any(|(trainer, _)| !trainer.starter_teams.is_empty()),
			Detail::Encounter { .. } => false,
		})
		.filter_map(|entry| {
			timeline(entry, run, game, open_only, league).map(|html| (entry.id.as_str(), html))
		})
		.collect()
}

fn run_stats(summary: &Summary) -> String {
	let cap = summary
		.level_cap
		.map_or_else(|| "∞".into(), |cap| cap.to_string());
	let source = summary
		.cap_source
		.as_deref()
		.unwrap_or("No active level cap");
	[
		format!(
			r#"<div class="cap" title="{}"><dt>Level cap</dt><dd>{cap}</dd></div>"#,
			escape(source)
		),
		if summary.total_badges > 0 {
			stat(
				"Badges",
				&format!("{}/{}", summary.badges, summary.total_badges),
			)
		} else {
			String::new()
		},
		stat("Caught", &summary.captured.to_string()),
		stat("Deaths", &summary.death_count.to_string()),
	]
	.concat()
}

fn battle_badge(badge: Option<&Badge>, defeated: bool) -> String {
	let Some(badge) = badge else {
		return String::new();
	};
	let (class, state) = if defeated {
		("earned", "Earned")
	} else {
		("pending", "Pending")
	};
	let [x, y, width, height] = badge.icon;
	let name = escape(&badge.name);
	format!(
		r#"<span class="badge-icon {class}" role="img" aria-label="{name}, {state}" title="{name} · {state}" style="width:{width}px;height:{height}px;background-position:-{x}px -{y}px"></span>"#
	)
}

fn stat(label: &str, value: &str) -> String {
	format!("<div><dt>{label}</dt><dd>{value}</dd></div>")
}

fn type_label(specialty: &str) -> String {
	if specialty.is_empty() {
		return String::new();
	}
	let key = specialty.to_ascii_lowercase();
	let names = [
		"normal", "fighting", "flying", "poison", "ground", "rock", "bug", "ghost", "steel",
		"fire", "water", "grass", "electric", "psychic", "ice", "dragon", "dark",
	];
	let label = escape(specialty);
	let sprite = names.iter().position(|name| *name == key).map_or_else(String::new, |index| {
		let dex = index + 1;
		format!(r#"<img class="type-sprite" width="32" height="12" alt="{label}" src="https://raw.githubusercontent.com/PokeAPI/sprites/master/sprites/types/generation-iii/emerald/{dex}.png" data-sprite loading="lazy" decoding="async" referrerpolicy="no-referrer">"#)
	});
	format!(
		r#"<span class="type" data-type="{}">{sprite}<span class="type-label">{label}</span></span>"#,
		escape(&key)
	)
}

fn status(text: &str, class: &str) -> String {
	format!(r#"<span class="status {class}">{text}</span>"#)
}

fn lock_indicator(run: &Run, entry: &Entry) -> String {
	let (icon, label) = match run.lock_status(&entry.id) {
		LockStatus::Active => ("locked", "Locked"),
		LockStatus::Cleared => ("unlocked", "Unlocked"),
		LockStatus::Pending => return status("Pending", "pending"),
	};
	format!(
		r#"<span class="status lock-status {icon}">{}{label}</span>"#,
		control_icon(icon)
	)
}

fn lock_heading(scope: &LockScope, route: &TrainerRoute, starter: Option<&str>) -> String {
	let title = match scope {
		LockScope::Location { location } => format!("<strong>{}</strong>", escape(location)),
		LockScope::Route { start, alternate_start, end } => lock_path(start, alternate_start.as_deref(), end, route),
	};
	let count = if route.entries().next().is_some() {
		let required = route.required_trainer_count();
		let trainers = if required == 1 { "trainer" } else { "trainers" };
		format!(" · {required} required {trainers}")
	} else {
		String::new()
	};
	let levels = match route.level_range(starter) {
		Some((low, high)) if low != high => format!(" · Lv {low}–{high}"),
		Some((level, _)) => format!(" · Lv {level}"),
		None => String::new(),
	};
	format!(r#"<span class="lock-heading">{title}<small>Area Lock{count}{levels}</small></span>"#)
}

fn lock_path(start: &str, alternate_start: Option<&str>, end: &str, route: &TrainerRoute) -> String {
	let endpoint = |name: &str| escape(&name.replace(" Pokémon Center", ""));
	let arrow = r#"<span class="lock-arrow" aria-hidden="true">→</span>"#;
	let (start_label, start_title) = alternate_start.map_or_else(
		|| (endpoint(start), escape(start)),
		|alternate| (
			format!("{} or {}", endpoint(start), endpoint(alternate)),
			escape(&format!("{start} or {alternate}")),
		),
	);
	let mut html = format!(
		r#"<span class="lock-path"><strong title="{start_title}">{start_label}</strong>"#
	);
	let stops = route.stops();
	let mut at_start = true;
	let mut waypoints = Vec::new();
	for parts in stops.chunk_by(RouteStop::same_waypoint) {
		if parts.iter().all(|part| {
			part.forced_heal.is_some() && part.trainers.is_empty() && part.forced_wild.is_empty()
		}) {
			continue;
		}
		let stop = &parts[0];
		if at_start && stop.name == start.strip_suffix(" Pokémon Center").unwrap_or(start) {
			continue;
		}
		at_start = false;
		waypoints.push(stop);
	}
	let mut index = 0;
	while index < waypoints.len() {
		let parent = waypoints.get(index + 1)
			.and_then(|next| shared_waypoint_name(waypoints[index].name, next.name));
		let mut next_index = index + 1;
		if let Some(parent) = &parent {
			while next_index < waypoints.len() && waypoint_starts_with(waypoints[next_index].name, parent) {
				next_index += 1;
			}
		}
		let name = escape(parent.as_deref().unwrap_or(waypoints[index].name));
		let _ = write!(
			html,
			r#"<span class="lock-path-via"{optional}>{arrow}<span class="lock-path-name">{name}</span></span>"#,
			optional = if waypoints[index..next_index].iter().all(|stop| stop.optional) {
				r#" title="Optional stop""#
			} else {
				""
			},
		);
		index = next_index;
	}
	let _ = write!(
		html,
		r#"<span class="lock-path-end">{arrow}<strong class="lock-path-name" title="{}">{}</strong></span></span>"#,
		escape(end),
		endpoint(end)
	);
	html
}

fn shared_waypoint_name(left: &str, right: &str) -> Option<String> {
	let words: Vec<_> = left.split_whitespace().zip(right.split_whitespace())
		.take_while(|(left, right)| left == right)
		.map(|(word, _)| word)
		.collect();
	let shared = words.join(" ");
	let parent = shared.split(" (").next().unwrap_or(&shared);
	(parent.split_whitespace().count() >= 2).then(|| parent.to_owned())
}

fn waypoint_starts_with(name: &str, parent: &str) -> bool {
	name.strip_prefix(parent).is_some_and(|suffix| {
		suffix.is_empty() || suffix.starts_with(' ') || suffix.starts_with('(')
	})
}

fn timeline(
	entry: &Entry,
	run: &Run,
	game: &Game,
	open_only: bool,
	league_entry: Option<&str>,
) -> Option<String> {
	let id = &entry.id;
	let name = escape(&entry.label());
	match &entry.detail {
		Detail::Encounter {
			area,
			starter,
			suggestions,
			..
		} => {
			let recorded = run.encounters.get(id);
			if open_only && recorded.is_some() {
				return None;
			}
			let subtitle = if *starter {
				format!("<small>{}</small>", escape(area))
			} else {
				String::new()
			};
			let fields = encounter_form(entry, *starter, suggestions, game, run, recorded);
			let table = encounter_table(area, *starter, game, run);
			let (heading, panel) = if table.is_empty() {
				(name, String::new())
			} else {
				let panel_id = format!("encounter-table-{}", escape(id));
				(
					format!(r#"<button class="encounter-area-button" type="button" popovertarget="{panel_id}" aria-label="View encounters in {name}" title="View encounters">{name}<span class="encounter-area-button-icon">{}</span></button>"#, control_icon("search")),
					format!(r#"<div class="encounter-table-popover" id="{panel_id}" popover><header><strong>{name}</strong><button type="button" popovertarget="{panel_id}" popovertargetaction="hide" aria-label="Close encounters">×</button></header>{table}</div>"#),
				)
			};
			Some(format!(
				r#"<li class="entry encounter editable">
			  <div class="entry-info">{heading}{subtitle}</div>{fields}{panel}</li>"#
			))
		}
		Detail::Battle {
			badge,
			warning_before,
			..
		} => {
			let battle =
				entry.battle_with_opponent(run.starter(game), run.opponent_choice.as_deref())?;
			let in_lock = game.containing_lock(id).is_some();
			if run.view_options.show_area_locks && in_lock {
				return None;
			}
			let defeated = run.battle_completed(game, id);
			if open_only && defeated {
				return None;
			}
			let participation = battle.kind == BattleKind::Participation;
			let state = if participation {
				if defeated {
					status("Completed", "finished")
				} else {
					status("Pending", "pending")
				}
			} else if defeated {
				status("Defeated", "finished")
			} else {
				let max_level = battle
					.team
					.iter()
					.map(|mon| mon.level)
					.max()
					.unwrap_or_default();
				status(&format!("Lv {max_level}"), "battle-level pending")
			};
			let mut actions = String::new();
			if league_entry == Some(id.as_str()) {
				let (command, label) = if run.league_started {
					("reopen_league", "Undo challenge")
				} else {
					("enter_league", "Challenge Elite Four")
				};
				actions.push_str(&button(command, "", label, "plain"));
			}
			if !in_lock {
				let (command, label) = match (participation, defeated) {
					(true, true) => ("reopen_battle", "Undo"),
					(true, false) => ("record_win", "Complete"),
					(false, true) => ("reopen_battle", "Undo win"),
					(false, false) => ("record_win", "Record win"),
				};
				actions.push_str(&button(command, id, label, "plain"));
			}
			let title = format!(
				r#"{portrait}<span><strong>{name}</strong> {format} {kind_type}{badge}<small>{caption}</small>{credit}</span>"#,
				name = escape(battle.name),
				format = battle_format_label(battle.format),
				portrait = trainer_portrait(game, battle.name, battle.sprite, 48),
				kind_type = type_label(battle.specialty),
				badge = battle_badge(badge.as_ref(), defeated),
				caption = battle_caption(&battle, run.view_options.show_team_caps),
				credit = trainer_credit_label(battle.sprite),
			);
			Some(format!(
				r#"{warning}<li class="entry milestone battle" id="milestone-{id}" data-type="{element}">{details}
          <div class="milestone-controls">{state}<div class="entry-actions">{actions}</div></div></li>"#,
				id = escape(id),
				element = escape(&battle.specialty.to_ascii_lowercase()),
				warning = warning_before
					.as_deref()
					.map_or_else(String::new, |text| battle_warning(text, true)),
				details = inline_plan(entry, &title, "", run, game)
			))
		}
		Detail::AreaLock { scope, route } => {
			if !run.view_options.show_area_locks {
				return None;
			}
			let lock = run.lock_status(id);
			if open_only && lock == LockStatus::Cleared {
				return None;
			}
			let actions = match lock {
				LockStatus::Cleared => button("reopen_lock", id, "Reopen", "plain"),
				LockStatus::Active => [
					button("lock_clear", id, "Clear", "plain"),
					button("reopen_lock", id, "Undo", "plain"),
				]
				.concat(),
				LockStatus::Pending => [
					button("lock_start", id, "Start", "plain"),
					button("lock_clear", id, "Clear", "plain"),
				]
				.concat(),
			};
			let title = lock_heading(scope, route, run.starter(game));
			let controls = format!(
				r#"<span class="milestone-controls">{}<span class="entry-actions">{actions}</span></span>"#,
				lock_indicator(run, entry)
			);
			Some(format!(
				r#"<li class="entry milestone lock" id="milestone-{id}">{details}</li>"#,
				id = escape(id),
				details = inline_plan(entry, &title, &controls, run, game)
			))
		}
		Detail::SideArea { .. } if !run.view_options.show_optional_areas => None,
		Detail::SideArea { .. } => Some(format!(
			r#"<li class="entry milestone" id="milestone-{id}">{details}</li>"#,
			id = escape(id),
			details = inline_plan(
				entry,
				&format!("<strong>{name}</strong>"),
				"",
				run,
				game,
			)
		)),
	}
}

fn group_optional_areas<'a>(
	rows: impl Iterator<Item = (&'a Entry, String)>,
	tracker: bool,
) -> String {
	let rows: Vec<_> = rows.collect();
	let mut html = String::new();
	for group in rows.chunk_by(|(left, _), (right, _)| {
		matches!(left.detail, Detail::SideArea { .. })
			&& matches!(right.detail, Detail::SideArea { .. })
	}) {
		let optional = matches!(group[0].0.detail, Detail::SideArea { .. });
		if optional {
			let count = group.len();
			let label = if count == 1 {
				"1 optional area".into()
			} else {
				format!("{count} optional areas")
			};
			let (wrapper, list) = if tracker { ("li", "ol") } else { ("div", "div") };
			let _ = write!(html,
				r#"<{wrapper} class="optional-areas"><details id="optional-areas-{}"><summary>{label}</summary><{list} class="optional-area-entries">"#,
				escape(&group[0].0.id)
			);
		}
		for (_, row) in group {
			html.push_str(row);
		}
		if optional {
			html.push_str(if tracker { "</ol></details></li>" } else { "</div></details></div>" });
		}
	}
	html
}

fn encounter_table(area: &str, starter: bool, game: &Game, run: &Run) -> String {
	let mut html = String::new();
	let mut shown = BTreeSet::new();
	let duplicates = run.duplicate_species(game, "");
	let has_starter_method = game.encounter_tables_for_area(area)
		.any(|(_, methods)| methods.contains_key("Starter"));
	for (location, methods) in game.encounter_tables_for_area(area) {
		let mut location_html = String::new();
		let mut ordered_methods = methods.iter().collect::<Vec<_>>();
		ordered_methods.sort_by_key(|(method, _)| match method.as_str() {
			"Walk" => 0,
			"Honey Tree" => 1,
			"Surf" => 2,
			"Old Rod" => 3,
			"Good Rod" => 4,
			"Starter" => 5,
			"Static" => 5,
			"Gift" | "Gift Egg" => 6,
			"Fossil (Trainer ID odd)" | "Fossil (Trainer ID even)" => 7,
			"NPC Trade" => 8,
			_ => 9,
		});
		for (method, slots) in ordered_methods {
			if has_starter_method && (method == "Starter") != starter {
				continue;
			}
			let mut species = std::collections::BTreeMap::<(&str, Option<&str>, Option<&str>), (Option<u8>, Option<u8>, BTreeSet<&str>, bool)>::new();
			for slot in slots {
				if slot.version.as_deref().is_some_and(|version| version != game.name && version != game.id) {
					continue;
				}
				let item = species.entry((&slot.pokemon, slot.trade_for.as_deref(), slot.condition.as_deref())).or_insert((None, None, BTreeSet::new(), false));
				if let Some(level) = slot.min_level {
					item.0 = Some(item.0.map_or(level, |old| old.min(level)));
				}
				if let Some(level) = slot.max_level {
					item.1 = Some(item.1.map_or(level, |old| old.max(level)));
				}
				if slot.time.is_empty() {
					item.3 = true;
				} else {
					item.2.extend(slot.time.iter().map(String::as_str));
				}
			}
			if species.is_empty() { continue; }
			let kind = match method.as_str() {
				"Walk" => "grass",
				"Honey Tree" => "tree",
				"Surf" => "water",
				"Old Rod" | "Good Rod" | "Super Rod" => "fishing",
				"Starter" | "Gift" | "Gift Egg" => "gift",
				"Static" => "static",
				"NPC Trade" => "trade",
				_ if method.starts_with("Fossil") => "fossil",
				_ => "other",
			};
			let method = if method == "Walk" { "Grass" } else { method };
			let _ = write!(location_html, "<section class=\"encounter-method method-{kind}\"><h5>{}</h5><ul>", escape(method));
			for ((name, trade_for, condition), (min, max, times, unrestricted)) in species {
				let duplicate = game.pokemon_id(name).is_some_and(|id| duplicates.contains(&id));
				let duplicate_class = if duplicate { " class=\"is-duplicate\"" } else { "" };
				let duplicate_label = if duplicate { "<small class=\"encounter-table-duplicate\">Duplicate</small>" } else { "" };
				let levels = match (min, max) {
					(Some(a), Some(b)) if a == b => format!("Lv {a}"),
					(Some(a), Some(b)) => format!("Lv {a}–{b}"),
					_ => String::new(),
				};
				let mut details = Vec::new();
				if let Some(requested) = trade_for { details.push(format!("Trade {}", escape(requested))); }
				if let Some(condition) = condition { details.push(escape(condition)); }
				if !unrestricted && !times.is_empty() { details.push(times.into_iter().map(escape).collect::<Vec<_>>().join(", ")); }
				let details = details.join(" · ");
				let _ = write!(location_html, "<li{duplicate_class}><button type=\"button\" class=\"encounter-table-pokemon\" data-command=\"dex_species\" data-value=\"{}\" aria-label=\"View {} in Pokédex\">{}<span>{}{duplicate_label}</span><small>{}</small><small>{}</small></button></li>",
					escape(name), escape(name), pokemon_sprite(game, name), escape(name), levels, details);
			}
			location_html.push_str("</ul></section>");
		}
		if !location_html.is_empty() && shown.insert(location_html.clone()) {
			if location != area && (!html.is_empty() || location.contains(" (")) {
				let _ = write!(html, "<h4>{}</h4>", escape(location));
			}
			html.push_str(&location_html);
		}
	}
	html
}

struct EncounterFields<'a> {
	species: &'a str,
	nickname: &'a str,
	method: &'static str,
	state: &'static str,
}

impl<'a> EncounterFields<'a> {
	fn new(starter: bool, recorded: Option<&'a Encounter>) -> Self {
		let (caught, state) = match recorded {
			Some(Encounter::Missed) => (None, "missed"),
			Some(Encounter::Caught { caught }) => (Some(caught), "alive"),
			Some(Encounter::Dead { caught, .. }) => (Some(caught), "fainted"),
			None => (None, "open"),
		};
		let pokemon = caught.map(|caught| caught.current());
		let method = match caught.map(|caught| caught.method) {
			Some(Method::Starter) => "starter",
			Some(Method::Gift) => "gift",
			Some(Method::Static) => "static",
			Some(Method::Hatched) => "hatched",
			_ if starter => "starter",
			_ => "wild",
		};
		Self {
			species: pokemon.map_or("", |mon| &mon.species),
			nickname: pokemon.map_or("", |mon| &mon.nickname),
			method,
			state,
		}
	}
}

fn editor_icon(species: &str, game: &Game) -> String {
	let sprite = pokemon_sprite(game, species);
	if sprite.is_empty() {
		control_icon("search")
	} else {
		sprite
	}
}

fn encounter_action(value: &str, icon: &str, label: &str) -> String {
	format!(
		r#"<button class="button plain encounter-action" type="button" data-encounter-state="{value}">{}{label}</button>"#,
		control_icon(icon)
	)
}

fn evolution_actions(id: &str, caught: &Catch, game: &Game) -> String {
	let mut actions = String::new();
	if !caught.evolution_options(game).is_empty() {
		actions.push_str(&button("evolve", id, "Evolve", "plain"));
	}
	if caught.can_undo_evolution() {
		let _ = write!(
			actions,
			r#"<button type="button" class="button plain" title="Undo evolution" aria-label="Undo evolution" data-command="undo_evolution" data-value="{}">{}</button>"#,
			escape(id),
			control_icon("undo"),
		);
	}
	actions
}

fn editor_actions(id: &str, recorded: Option<&Encounter>, starter: bool, game: &Game) -> String {
	match recorded {
		Some(Encounter::Caught { caught }) => [
			evolution_actions(id, caught, game),
			encounter_action("fainted", "faint", "Faint"),
			button("trade", id, "Trade", "plain"),
		]
		.concat(),
		Some(Encounter::Dead { .. }) => [
			encounter_action("alive", "undo", "Undo faint"),
			button("death", id, "Note", "plain"),
		]
		.concat(),
		Some(Encounter::Missed) => [
			status("Missed", "missed"),
			encounter_action("open", "undo", "Undo"),
		]
		.concat(),
		None if !starter => encounter_action("missed", "miss", "Miss"),
		None => String::new(),
	}
}

fn save_sync_control(run: &Run, id: &str, name: &str) -> String {
	if !run.imported_sync_paused(id) {
		return String::new();
	}
	let label = format!("Resume save sync for {name}");
	format!(
		r#"<button type="button" class="button plain sync-entry-button" data-command="resume_save_sync" data-value="{}" aria-label="{label}" title="{label}">{}</button>"#,
		escape(id),
		control_icon("sync"),
		label = escape(&label)
	)
}

pub fn encounter_patch(
	id: &str,
	version: &str,
	snapshot: &Snapshot,
	game: &Game,
	hide_resolved: bool,
	advance: bool,
) -> serde_json::Value {
	let starter = game
		.entry(id)
		.is_some_and(|entry| matches!(&entry.detail, Detail::Encounter { starter: true, .. }));
	let recorded = snapshot.run.encounters.get(id);
	let fields = EncounterFields::new(starter, recorded);
	serde_json::json!({
		"id": id,
		"version": version,
		"fields": {"species": fields.species, "nickname": fields.nickname, "method": fields.method, "state": fields.state},
		"icon": editor_icon(fields.species, game),
		"actions": editor_actions(id, recorded, starter, game),
		"syncControl": game.entry(id).map_or_else(String::new, |entry| save_sync_control(&snapshot.run, id, &entry.name)),
		"stats": run_stats(&snapshot.summary),
		"hideResolved": hide_resolved,
		"advance": advance,
	})
}

fn encounter_form(
	entry: &Entry,
	starter: bool,
	suggestions: &[String],
	game: &Game,
	run: &Run,
	recorded: Option<&Encounter>,
) -> String {
	let id = escape(&entry.id);
	let name = escape(&entry.name);
	let fields = EncounterFields::new(starter, recorded);
	let use_picker = !game.pokedex.is_empty() || !suggestions.is_empty();
	let list_attr = if use_picker {
		format!(
			r#" data-picker="{id}" role="combobox" aria-autocomplete="list" aria-haspopup="listbox" aria-expanded="false" aria-controls="choices-{id}""#
		)
	} else {
		String::new()
	};
	let listbox = if use_picker {
		format!(
			r#"<ul id="choices-{id}" class="picker-list" role="listbox" aria-label="Pokémon suggestions for {name}" hidden></ul>"#
		)
	} else {
		String::new()
	};
	let method = if starter {
		r#"<input type="hidden" name="method" value="starter">"#.into()
	} else {
		let options = [
			("wild", "Wild"),
			("static", "Static"),
			("gift", "Gift"),
			("hatched", "Hatched"),
		]
		.into_iter()
		.map(|(key, label)| option(key, label, fields.method == key))
		.collect::<String>();
		format!(
			r#"<select name="method" class="select encounter-method" aria-label="Encounter type for {name}">{options}</select>"#
		)
	};
	format!(
		r#"<form class="quick-entry" id="entry-{id}" data-value="{id}" data-state="{state}">
      <div class="species-input"><span class="sync-control-slot">{sync_control}</span><div class="species-picker">
        <span class="encounter-icon" aria-hidden="true">{icon}</span><input id="encounter-{id}" class="field species" name="species" value="{species}" placeholder="Find Pokémon" aria-label="Pokémon for {name}"{list_attr} maxlength="60" autocomplete="off" enterkeyhint="next">
        {listbox}</div></div>
      <div class="quick-options">
        <input class="field nickname" name="nickname" value="{nickname}" aria-label="Nickname for {name}" placeholder="Nickname" maxlength="60" autocomplete="off">
        {method}
      </div>
      <input type="hidden" name="state" value="{state}">
      <div class="encounter-state"><span class="encounter-actions" role="group" aria-label="Actions for {name}">{actions}</span></div>
      <button class="sr-only" type="submit" tabindex="-1">Save and continue</button>
      <p class="form-error" role="alert" hidden></p></form>"#,
		state = fields.state,
		species = escape(fields.species),
		nickname = escape(fields.nickname),
		icon = editor_icon(fields.species, game),
		sync_control = save_sync_control(run, &entry.id, &entry.name),
		actions = editor_actions(&entry.id, recorded, starter, game)
	)
}

fn box_view(snapshot: &Snapshot, game: &Game) -> String {
	let run = &snapshot.run;
	let mut alive = String::new();
	let mut dead = String::new();
	for entry in game.entries() {
		if !run.include_kanto_sequence && game.is_kanto_sequence_entry(&entry.id) {
			continue;
		}
		let Detail::Encounter { area, .. } = &entry.detail else {
			continue;
		};
		let Some(recorded) = run.encounters.get(&entry.id) else {
			continue;
		};
		let (rows, fainted, pokemon, detail) = match recorded {
			Encounter::Caught { caught } => (
				&mut alive,
				"",
				caught.current(),
				if caught.trades.is_empty() {
					method_label(caught.method)
				} else {
					"In-game trade"
				},
			),
			Encounter::Dead { caught, cause, .. } => (
				&mut dead,
				" is-fainted",
				caught.current(),
				if cause.is_empty() { "Fainted" } else { cause },
			),
			Encounter::Missed => continue,
		};
		let _ = write!(
			rows,
			r#"<li class="box-card{fainted}">
          <div class="box-card-main">{sprite}<div class="box-card-name"><strong>{name}</strong><small>{area}</small></div></div>
		  <div class="box-card-foot"><small>{detail}</small><span>{data}{edit}</span></div></li>"#,
			sprite = pokemon_sprite(game, &pokemon.species),
			name = escape(&format_name(pokemon)),
			area = escape(area),
			detail = escape(detail),
			edit = button("edit_box", &entry.id, "Edit", "plain"),
			data = button("dex_species", &pokemon.species, "Data", "plain")
		);
	}
	let living = if alive.is_empty() {
		String::new()
	} else {
		format!(r#"<ol class="box-grid">{alive}</ol>"#)
	};
	let deaths = if dead.is_empty() {
		String::new()
	} else {
		format!(
			r#"<section class="stage"><h2>Deaths</h2><ol class="box-grid">{dead}</ol></section>"#
		)
	};
	format!(
		r#"<header class="page-intro"><h1 id="page-title" tabindex="-1">Box</h1></header>
	  <section class="stage"><h2>Living Pokémon</h2>{living}</section>{deaths}"#
	)
}

fn dex_view(app: &App, snapshot: &Snapshot, game: &Game) -> String {
	let mut species_list = String::new();
	for entry in game.entries() {
		let Some(encounter) = snapshot.run.encounters.get(&entry.id) else {
			continue;
		};
		let (caught, fainted) = match encounter {
			Encounter::Caught { caught } => (caught, false),
			Encounter::Dead { caught, .. } => (caught, true),
			Encounter::Missed => continue,
		};
		let mon = caught.current();
		let _ = write!(
			species_list,
			r#"<li class="dex-box-choice{fainted}" data-dex-name="{search}" role="option"><button type="button" data-dex-choice="species" data-value="{species}">{sprite}<span><strong>{name}</strong><small>{species}</small></span><em>Box</em></button></li>"#,
			fainted = if fainted { " is-fainted" } else { "" },
			search = escape(&nuzlocke_core::species_key(&format!(
				"{} {}",
				mon.nickname, mon.species
			))),
			name = escape(if mon.nickname.is_empty() {
				&mon.species
			} else {
				&mon.nickname
			}),
			species = escape(&mon.species),
			sprite = pokemon_sprite(game, &mon.species)
		);
	}
	for name in game.pokedex.keys() {
		let _ = write!(
			species_list,
			r#"<li data-dex-name="{search}" role="option"{current}><button type="button" data-dex-choice="species" data-value="{name}">{sprite}<span>{name}</span></button></li>"#,
			search = escape(&nuzlocke_core::species_key(name)),
			name = escape(name),
			current = if app.dex_species == *name {
				r#" aria-selected="true""#
			} else {
				""
			},
			sprite = pokemon_sprite(game, name)
		);
	}
	let mut move_choices = String::new();
	for (name, info) in &game.moves {
		let _ = write!(
			move_choices,
			r#"<li data-dex-name="{search}" role="option"><button type="button" data-dex-choice="move" data-value="{name}">{element}<span>{name}</span></button></li>"#,
			search = escape(&nuzlocke_core::species_key(name)),
			name = escape(name),
			element = type_text(&info.element)
		);
	}
	let mut compatibility = String::new();
	if !app.dex_move.is_empty() {
		compatibility.push_str(&moveset(&[app.dex_move.clone()], game, None));
		let mut yes_rows = String::new();
		let mut no_rows = String::new();
		let mut unknown_rows = String::new();
		let mut yes_count = 0;
		let mut no_count = 0;
		let mut unknown_count = 0;
		for entry in game.entries() {
			let Some(encounter) = snapshot.run.encounters.get(&entry.id) else {
				continue;
			};
			let caught = match encounter {
				Encounter::Caught { caught } => caught,
				Encounter::Dead { .. } | Encounter::Missed => continue,
			};
			let mon = caught.current();
			let methods = game.learn_methods(&mon.species, &app.dex_move);
			// TODO: Gen 8 can pass Egg moves between compatible Pokémon at the nursery.
			// Add that route once the game-specific conditions are represented here.
			let obtainable = methods.map(|methods| {
				methods
					.iter()
					.filter(
						|method| matches!(method.as_bytes().get(1), Some(kind) if *kind != b'E' && *kind != b'S'),
					)
					.collect::<Vec<_>>()
			});
			let (rows, count, category, status) =
				if obtainable.as_ref().is_some_and(|kinds| !kinds.is_empty()) {
					let kinds = obtainable.as_ref().expect("checked above");
					(
						&mut yes_rows,
						&mut yes_count,
						"yes",
						if kinds
							.iter()
							.any(|method| method.as_bytes().get(1) == Some(&b'M'))
						{
							"TM".to_string()
						} else if kinds
							.iter()
							.any(|method| method.as_bytes().get(1) == Some(&b'T'))
						{
							"Tutor".to_string()
						} else if let Some(level) = kinds
							.iter()
							.filter_map(|method| {
								(method.as_bytes().get(1) == Some(&b'L'))
									.then(|| method.get(2..)?.parse::<u16>().ok())
									.flatten()
							})
							.min()
						{
							format!("Lv {level}")
						} else {
							"Other method".to_string()
						},
					)
				} else if game.learnsets.contains_key(&mon.species) {
					(
						&mut no_rows,
						&mut no_count,
						"no",
						"No listed source".to_string(),
					)
				} else {
					(
						&mut unknown_rows,
						&mut unknown_count,
						"unknown",
						"Learnset unavailable".to_string(),
					)
				};
			*count += 1;
			let symbol = match category {
				"yes" => "✓",
				"no" => "×",
				_ => "?",
			};
			let _ = write!(
				rows,
				r#"<li><button type="button" class="dex-box-result is-{category}" data-command="dex_species" data-value="{value}" title="{full_name}: {status}" aria-label="View {full_name} in Pokédex; {status}">{sprite}<span class="dex-box-name"><strong>{name}</strong>{species}{source}</span><span class="dex-box-status" aria-hidden="true">{symbol}</span></button></li>"#,
				source = if category == "yes" {
					format!(r#"<small class="dex-box-source">{status}</small>"#)
				} else {
					String::new()
				},
				sprite = pokemon_sprite(game, &mon.species),
				value = escape(&mon.species),
				full_name = escape(&format_name(mon)),
				name = escape(if mon.nickname.is_empty() {
					&mon.species
				} else {
					&mon.nickname
				}),
				species = if mon.nickname.is_empty() {
					String::new()
				} else {
					format!("<small>{}</small>", escape(&mon.species))
				}
			);
		}
		compatibility.push_str(if yes_count + no_count + unknown_count == 0 {
			"<p class=\"empty\">No living Pokémon in your box.</p>"
		} else {
			""
		});
		for (category, label, count, rows) in [
			("yes", "Can learn", yes_count, yes_rows),
			("no", "Cannot learn", no_count, no_rows),
			("unknown", "Unknown", unknown_count, unknown_rows),
		] {
			if count > 0 {
				let _ = write!(
					compatibility,
					r#"<div class="dex-compat-group is-{category}"><h3>{label} <span>{count}</span></h3><ul class="dex-box-results">{rows}</ul></div>"#
				);
			}
		}
	}
	let details = game.pokedex.get(&app.dex_species).map_or_else(
		|| {
			r#"<p class="empty">Choose a Pokémon to see its moves and your current sets.</p>"#
				.into()
		},
		|info| dex_species_detail(snapshot, game, &app.dex_species, info),
	);
	let return_calc = app.dex_return_calc.as_ref().map_or_else(String::new, |_| {
		button("dex_return_calc", "", "Back to calculator", "plain")
	});
	format!(
		r#"<header class="page-intro dex-intro"><div><h1 id="page-title" tabindex="-1">Pokédex</h1></div>{return_calc}</header>
	<div class="dex-content"><div class="dex-toolbar">
	<div class="dex-picker"><label for="dex-species-search">Pokémon</label><input class="field" id="dex-species-search" type="search" data-dex-picker="species" data-selected="{selected_species}" value="{selected_species}" placeholder="Find Pokémon" role="combobox" aria-autocomplete="list" aria-expanded="false" aria-controls="dex-species-options" autocomplete="off" spellcheck="false"><ul class="dex-suggestions" id="dex-species-options" role="listbox" hidden>{species_list}<li class="dex-empty" hidden>No matching Pokémon</li></ul></div>
	<div class="dex-picker"><label for="dex-move-search">Check a move in your box</label><input class="field" id="dex-move-search" type="search" data-dex-picker="move" data-selected="{selected_move}" value="{selected_move}" placeholder="Find a move" role="combobox" aria-autocomplete="list" aria-expanded="false" aria-controls="dex-move-options" autocomplete="off" spellcheck="false"><ul class="dex-suggestions" id="dex-move-options" role="listbox" hidden>{move_choices}<li class="dex-empty" hidden>No matching moves</li></ul></div></div>
	{compatibility}{details}</div>"#,
		selected_species = escape(&app.dex_species),
		return_calc = return_calc,
		selected_move = escape(&app.dex_move),
		compatibility = if compatibility.is_empty() {
			String::new()
		} else {
			format!(
				r#"<section class="dex-compat"><h2>Box compatibility</h2>{compatibility}</section>"#
			)
		}
	)
}

fn dex_species_detail(snapshot: &Snapshot, game: &Game, name: &str, info: &SpeciesInfo) -> String {
	let mut stats = String::new();
	let personal = game.calc.as_ref().and_then(|calc| calc.species.get(name));
	if let Some(personal) = personal {
		for (label, value) in ["HP", "Atk", "Def", "SpA", "SpD", "Spe"]
			.into_iter()
			.zip(personal.stats)
		{
			let _ = write!(stats, r#"<div><dt>{label}</dt><dd>{value}</dd></div>"#);
		}
	}
	let abilities = personal.map_or_else(String::new, |personal| {
		personal
			.abilities
			.iter()
			.map(|ability| escape(ability))
			.collect::<Vec<_>>()
			.join(" · ")
	});
	let evolution_target = |species: &str, method: &str| {
		let label = format!(
			"{}<span>{}</span>",
			pokemon_sprite(game, species),
			escape(species)
		);
		format!(
			r#"<span class="dex-evolution">{}<small>{}</small></span>"#,
			button("dex_species", species, &label, "plain dex-evolution-target"),
			escape(method)
		)
	};
	let pre_evolutions = game
		.evolutions
		.iter()
		.filter(|(_, targets)| targets.iter().any(|target| target == name))
		.map(|(source, _)| {
			evolution_target(
				source,
				game.evolution_method(name).unwrap_or("Method unknown"),
			)
		})
		.collect::<String>();
	let evolutions = game
		.evolution_options(name)
		.iter()
		.map(|species| {
			evolution_target(
				species,
				game.evolution_method(species).unwrap_or("Method unknown"),
			)
		})
		.collect::<String>();
	let mut level_moves = Vec::new();
	let mut machine_moves = Vec::new();
	let mut other_moves = Vec::new();
	if let Some(learnset) = game.learnsets.get(name) {
		for (move_name, methods) in learnset {
			for source in methods {
				match source.as_bytes().get(1).copied() {
					Some(b'L') => {
						if let Ok(level) = source[2..].parse::<u16>() {
							level_moves.push((level, move_name.clone()));
						}
					}
					Some(b'M') => machine_moves.push(move_name.clone()),
					Some(b'T') => other_moves.push(("Tutor", move_name.clone())),
					Some(b'E' | b'S') => {}
					Some(b'D') => other_moves.push(("Dream World", move_name.clone())),
					Some(b'V') => other_moves.push(("Transfer", move_name.clone())),
					_ => other_moves.push(("Other", move_name.clone())),
				}
			}
		}
	}
	level_moves.sort();
	machine_moves.sort();
	machine_moves.dedup();
	other_moves.sort();
	other_moves.dedup();
	let mut learnset_html = String::new();
	for (level, move_name) in level_moves {
		let above_cap = snapshot
			.summary
			.level_cap
			.is_some_and(|cap| level > u16::from(cap));
		learnset_html.push_str(&dex_move_row(
			&move_name,
			&format!("Lv {level}"),
			game,
			above_cap,
		));
	}
	let machine_html = machine_moves
		.into_iter()
		.map(|name| dex_move_row(&name, "TM/HM/TR", game, false))
		.collect::<String>();
	let other_html = other_moves
		.into_iter()
		.map(|(method, name)| dex_move_row(&name, method, game, false))
		.collect::<String>();
	let mut current = String::new();
	for set in snapshot
		.run
		.calculator_sets(game)
		.iter()
		.filter(|set| set.species == name)
	{
		let exact = set.source != "Tracker · Estimated set";
		let label = if set.nickname.is_empty() {
			name.to_string()
		} else {
			format!("{} ({name})", set.nickname)
		};
		let details = if exact {
			let nature = NATURES
				.get(usize::from(set.nature))
				.copied()
				.unwrap_or("Unknown");
			let order = [1, 2, 5, 3, 4];
			let up = order.get(usize::from(set.nature / 5)).copied();
			let down = order.get(usize::from(set.nature % 5)).copied();
			let nature_effect = match (up, down) {
				(Some(up), Some(down)) if up != down => format!(
					r#"<span class="dex-nature-up">+{}</span> <span class="dex-nature-down">−{}</span>"#,
					["HP", "Atk", "Def", "SpA", "SpD", "Spe"][up],
					["HP", "Atk", "Def", "SpA", "SpD", "Spe"][down]
				),
				_ => String::new(),
			};
			let mut stat_cells = String::new();
			for (index, stat) in ["HP", "Atk", "Def", "SpA", "SpD", "Spe"].iter().enumerate() {
				let nature_class = if up != down && up == Some(index) {
					" class=\"dex-nature-up\""
				} else if up != down && down == Some(index) {
					" class=\"dex-nature-down\""
				} else {
					""
				};
				let _ = write!(
					stat_cells,
					r#"<div><dt{nature_class}>{stat}</dt><dd><strong>{value}</strong><small>IV {iv} · EV {ev}</small></dd></div>"#,
					value = set.stats[index],
					iv = set.ivs[index],
					ev = set.evs[index]
				);
			}
			format!(
				r#"<dl class="dex-current-fields"><div><dt>Ability</dt><dd>{ability}</dd></div><div><dt>Held item</dt><dd>{item}</dd></div><div><dt>Nature</dt><dd>{nature} {nature_effect}</dd></div></dl><dl class="dex-current-stats">{stat_cells}</dl>"#,
				ability = escape(if set.ability.is_empty() {
					"Unknown"
				} else {
					&set.ability
				}),
				item = if set.item.is_empty() {
					"None".into()
				} else {
					item_label(&set.item, None)
				},
				nature = escape(nature)
			)
		} else {
			"<small>Stats, ability, item, and moves available after importing a save.</small>"
				.into()
		};
		let _ = write!(
			current,
			r#"<li class="dex-current-set"><strong>{}</strong>{level}{details}{moves}</li>"#,
			escape(&label),
			level = if exact {
				format!(" · Lv {}", set.level)
			} else {
				String::new()
			},
			details = details,
			moves = if exact {
				moveset(&set.moves, game, None)
			} else {
				String::new()
			}
		);
	}
	if current.is_empty() {
		for entry in game.entries() {
			let Some(encounter) = snapshot.run.encounters.get(&entry.id) else {
				continue;
			};
			let mon = match encounter {
				Encounter::Caught { caught } | Encounter::Dead { caught, .. } => caught.current(),
				Encounter::Missed => continue,
			};
			if mon.species == name {
				let _ = write!(current, "<li><strong>{}</strong> · {}<small>Moves unavailable without an imported save.</small></li>", escape(&format_name(mon)), escape(&entry.name));
			}
		}
	}
	format!(
		r#"<section class="dex-profile" id="dex-profile" tabindex="-1"><div class="dex-profile-head">{sprite}<div><h2>{name}</h2><div class="calc-types">{types}</div></div></div>{stats}{abilities}{pre_evolutions}{evolutions}</section>
	{current}<section class="dex-learnsets"><h2>Level-up moves</h2>{level_moves}</section>
	<details class="dex-learnsets"><summary>Machine moves (TM/HM/TR)</summary>{machine_moves}</details>
	<details class="dex-learnsets"><summary>Other move sources</summary>{other_moves}</details>"#,
		sprite = pokemon_sprite(game, name),
		name = escape(name),
		types = pokemon_types(Some(info)),
		stats = if stats.is_empty() {
			String::new()
		} else {
			format!(r#"<dl class="dex-base-stats">{stats}</dl>"#)
		},
		abilities = if abilities.is_empty() {
			String::new()
		} else {
			format!(r#"<p>Abilities · {abilities}</p>"#)
		},
		pre_evolutions = if pre_evolutions.is_empty() {
			String::new()
		} else {
			format!(
				r#"<div class="dex-evolutions"><span>Evolves from</span><span class="dex-evolution-list">{pre_evolutions}</span></div>"#
			)
		},
		evolutions = if evolutions.is_empty() {
			String::new()
		} else {
			format!(
				r#"<div class="dex-evolutions"><span>Evolves to</span><span class="dex-evolution-list">{evolutions}</span></div>"#
			)
		},
		current = if current.is_empty() {
			String::new()
		} else {
			format!(r#"<section class="dex-current"><h2>Your box</h2><ul>{current}</ul></section>"#)
		},
		level_moves = if learnset_html.is_empty() {
			"<p class=\"empty\">No level-up data available.</p>".into()
		} else {
			learnset_html
		},
		machine_moves = if machine_html.is_empty() {
			"<p class=\"empty\">No TM or HM data available.</p>".into()
		} else {
			machine_html
		},
		other_moves = if other_html.is_empty() {
			"<p class=\"empty\">No other move sources listed.</p>".into()
		} else {
			other_html
		}
	)
}

fn dex_move_row(name: &str, method: &str, game: &Game, above_cap: bool) -> String {
	let Some(info) = game.moves.get(name) else {
		return String::new();
	};
	let category = move_category_icon(&info.category);
	let power = info
		.power
		.map_or_else(|| "—".into(), |value| value.to_string());
	let accuracy = info
		.accuracy
		.map_or_else(|| "—".into(), |value| format!("{value}%"));
	let pp = info
		.pp
		.map_or_else(|| "—".into(), |value| value.to_string());
	format!(
		r#"<div class="dex-move-row{above_cap}" data-type="{type_key}"><small>{method}</small><strong>{name}</strong>{element}<span>{category} · {power} BP · {accuracy} · {pp} PP</span></div>"#,
		above_cap = if above_cap { " is-above-cap" } else { "" },
		type_key = escape(&info.element.to_ascii_lowercase()),
		method = escape(method),
		name = escape(name),
		element = type_text(&info.element)
	)
}

fn inline_plan(entry: &Entry, title: &str, controls: &str, run: &Run, game: &Game) -> String {
	let is_lock = matches!(entry.detail, Detail::AreaLock { .. });
	format!(
		r#"<details class="milestone-plan" id="inline-{}"{area_lock}>
      <summary><span class="landmark"><span class="chevron" aria-hidden="true"></span>{title}</span>{controls}</summary>
      <div class="inline-plan">{}</div></details>"#,
		escape(&entry.id),
		plan_content(entry, run, game),
		area_lock = if is_lock { " data-area-lock" } else { "" },
	)
}

fn planner(snapshot: &Snapshot, game: &Game) -> String {
	let run = &snapshot.run;
	let next_battle = snapshot.summary.next_battle.as_deref().map(|id| {
		if run.view_options.show_area_locks {
			game.containing_lock(id).unwrap_or(id)
		} else {
			id
		}
	});
	let selected = game
		.entries()
		.find(|entry| {
			Some(entry.id.as_str()) == next_battle
				|| (run.view_options.show_area_locks
					&& Some(entry.id.as_str()) == snapshot.summary.next_lock.as_deref())
		})
		.map(|entry| entry.id.as_str());
	let mut html = format!(
		r#"<header class="page-intro"><h1 id="page-title" tabindex="-1">Planner</h1>{}</header><div class="toolbar">{}{}</div>"#,
		jump_button("page-jump"),
		settings_menu(&view_controls(
			run.view_options,
			matches!(game.id.as_str(), "heartgold" | "soulsilver")
				.then_some(run.include_kanto_sequence),
			game,
			run,
		)),
		if game.calc.is_some() {
			button("calc", "", "Damage calc", "plain")
		} else {
			String::new()
		},
	);
	html.push_str(&trainer_lookup(game, run));
	for stage in &game.stages {
		if stage.kanto && !run.include_kanto_sequence {
			continue;
		}
		let mut rows = Vec::new();
		for entry in &stage.entries {
			let defeated = run.battle_completed(game, &entry.id);
			let (heading, preview) = match &entry.detail {
				Detail::Battle { badge, .. } => {
					let battle = entry
						.battle_with_opponent(run.starter(game), run.opponent_choice.as_deref())
						.expect("battle entry");
					if run.view_options.show_area_locks && game.containing_lock(&entry.id).is_some()
					{
						continue;
					}
					let heading = format!(
						r#"{portrait}<span><strong>{name}</strong> {format} {specialty}{badge}<small>{caption}</small>{credit}</span>"#,
						portrait = trainer_portrait(game, battle.name, battle.sprite, 48),
						name = escape(battle.name),
						format = battle_format_label(battle.format),
						specialty = type_label(battle.specialty),
						badge = battle_badge(badge.as_ref(), defeated),
						caption = battle_caption(&battle, run.view_options.show_team_caps),
						credit = trainer_credit_label(battle.sprite),
					);
					let preview = if defeated {
						status(
							if battle.kind == BattleKind::Participation {
								"Completed"
							} else {
								"Defeated"
							},
							"finished",
						)
					} else {
						let roster: String = battle
							.team
							.iter()
							.map(|mon| pokemon_sprite(game, &mon.species))
							.collect();
						format!(
							r#"<span class="roster-preview" aria-hidden="true">{roster}</span>"#
						)
					};
					(heading, preview)
				}
				Detail::AreaLock { scope, route } if run.view_options.show_area_locks => (
					lock_heading(scope, route, run.starter(game)),
					lock_indicator(run, entry),
				),
				Detail::SideArea { .. } if run.view_options.show_optional_areas => (
					format!("<strong>{}</strong>", escape(&entry.name)),
					String::new(),
				),
				_ => continue,
			};
			let open = if Some(entry.id.as_str()) == selected {
				" open"
			} else {
				""
			};
			let row = format!(
				r#"{warning}<details class="plan-entry" id="plan-{id}"{area_lock}{open}>
              <summary><span class="landmark"><span class="chevron" aria-hidden="true"></span>{heading}</span>{preview}</summary>
              <div class="plan-body">{plan}</div></details>"#,
				id = escape(&entry.id),
				warning = match &entry.detail {
					Detail::Battle {
						warning_before: Some(text),
						..
					} => battle_warning(text, false),
					_ => String::new(),
				},
				area_lock = if matches!(entry.detail, Detail::AreaLock { .. }) {
					" data-area-lock"
				} else {
					""
				},
				plan = plan_content(entry, run, game)
			);
			rows.push((entry, row));
		}
		let content = group_optional_areas(rows.into_iter(), false);
		if !content.is_empty() {
			let _ = write!(
				html,
				r#"<section class="stage"><h2>{}</h2>{content}</section>"#,
				escape(&stage.name)
			);
		}
	}
	html
}

fn trainer_lookup(game: &Game, run: &Run) -> String {
	let mut choices = String::new();
	for entry in game.entries() {
		match &entry.detail {
			Detail::Battle { .. } => {
				if let Some(battle) =
					entry.battle_with_opponent(run.starter(game), run.opponent_choice.as_deref())
				{
					trainer_lookup_choice(
						&mut choices,
						game,
						battle.name,
						battle.location,
						battle.team,
						battle.sprite,
						&entry.id,
					);
				}
			}
			Detail::AreaLock { route, .. } | Detail::SideArea { route } => {
				for (index, (trainer, _)) in route.entries().enumerate() {
					if trainer.battle.is_some() {
						continue;
					}
					trainer_lookup_choice(
						&mut choices,
						game,
						&trainer.name,
						&trainer.location,
						trainer
							.selected_team(run.starter(game), run.opponent_choice.as_deref())
							.unwrap_or(&[]),
						trainer.sprite.as_deref(),
						&format!("{}:{index}", entry.id),
					);
				}
			}
			Detail::Encounter { .. } => {}
		}
	}
	format!(
		r#"<div class="trainer-lookup"><label for="trainer-lookup-query">Find trainer</label><input class="field" id="trainer-lookup-query" type="search" data-trainer-lookup placeholder="Name or location" autocomplete="off"><div class="trainer-lookup-results" hidden><ul>{choices}</ul><p class="trainer-lookup-empty" hidden>No trainers found</p></div></div>"#
	)
}

fn trainer_lookup_choice(
	choices: &mut String,
	game: &Game,
	name: &str,
	location: &str,
	team: &[Opponent],
	sprite: Option<&str>,
	target: &str,
) {
	let search = format!(
		"{name} {location} {}",
		team.iter()
			.map(|mon| mon.species.as_str())
			.collect::<Vec<_>>()
			.join(" ")
	)
	.to_lowercase();
	let _ = write!(
		choices,
		r#"<li data-trainer-result="{}" hidden><button type="button" data-command="trainer_lookup" data-value="{}">{}<span><strong>{}</strong><small>{}</small></span></button></li>"#,
		escape(&search),
		escape(target),
		trainer_portrait(game, name, sprite, 32),
		escape(name),
		escape(location),
	);
}

fn battle_warning(text: &str, in_list: bool) -> String {
	let tag = if in_list { "li" } else { "div" };
	format!(
		r#"<{tag} class="warning-row" role="note"><span class="warning-icon">{}</span><span>{}</span></{tag}>"#,
		control_icon("warning"),
		escape(text)
	)
}

fn battle_format_label(format: Option<BattleFormat>) -> String {
	let Some(format) = format else {
		return String::new();
	};
	let (label, icon) = match format {
		BattleFormat::Double => ("Double", "double"),
		BattleFormat::Multi => ("Multi", "multi"),
		BattleFormat::Triple => ("Triple", "multi"),
		BattleFormat::Rotation => ("Rotation", "sync"),
	};
	format!(
		r#"<span class="battle-format" title="{label} battle">{}{label}</span>"#,
		control_icon(icon)
	)
}

fn trainer_format_label(trainer: &Trainer) -> String {
	if trainer.can_fight_singly {
		let (together, battle_kind) = if trainer.format == Some(BattleFormat::Multi) {
			("Multi", "multi")
		} else {
			("Double", "double")
		};
		format!(
			r#"<span class="battle-format" title="Fight separately as singles or together as a {battle_kind} battle">{}Singles / {together}</span>"#,
			control_icon("double"),
		)
	} else {
		battle_format_label(trainer.format)
	}
}

fn battle_caption(battle: &BattlePlan<'_>, show_team_caps: bool) -> String {
	let mut caption = format!("{} · {}", escape(battle.location), kind_label(battle.kind));
	if show_team_caps && battle.kind.matches_team_size() {
		let _ = write!(caption, " · Team Size Limit {}", battle.team.len());
	}
	for mon in battle.team {
		if let Some(aura) = mon.aura {
			let _ = write!(caption, " · Aura · {}", escape(&aura.label()));
		}
	}
	caption
}

fn plan_content(entry: &Entry, run: &Run, game: &Game) -> String {
	match &entry.detail {
		Detail::AreaLock { scope, route } => {
			route_itinerary(&entry.id, Some(scope), route, run, game)
		}
		Detail::SideArea { route } => route_itinerary(&entry.id, None, route, run, game),
		Detail::Battle {
			starter_teams,
			opponent_teams,
			..
		} => {
			let starter = run.starter(game);
			let battle = entry
				.battle_with_opponent(starter, run.opponent_choice.as_deref())
				.expect("battle entry");
			if battle.team.is_empty() {
				return if !opponent_teams.is_empty() {
					let prompt = if run.opponent_choice.is_none() {
						"Choose rival in settings"
					} else {
						"Record your starter"
					};
					format!("<p class=\"rules-line\">{prompt}</p>")
				} else {
					String::new()
				};
			}
			let mut html = if starter.is_none() && !starter_teams.is_empty() {
				String::from(r#"<p class="rules-line">Record your starter to see its matchup.</p>"#)
			} else {
				String::new()
			};
			html.push_str(&bag_items(battle.bag_items));
			html.push_str(&opponents_by_trainer(
				battle.team,
				battle.participants,
				game,
			));
			let calc = if game.calc.is_some() {
				button("calc", &entry.id, "Damage calc", "plain")
			} else {
				String::new()
			};
			let _ = write!(
				html,
				r#"<div class="plan-actions">{calc}{}</div>"#,
				button("copy", &entry.id, "Copy opponent sets", "plain")
			);
			html
		}
		Detail::Encounter { .. } => String::new(),
	}
}

fn route_itinerary(
	id: &str,
	scope: Option<&LockScope>,
	route: &TrainerRoute,
	run: &Run,
	game: &Game,
) -> String {
	let mut html = String::from(r#"<ol class="lock-itinerary">"#);
	let mut trainer_index = 0;
	let mut step_index = 0;
	let endpoint = |name: &str| {
		format!(
			r#"<li class="lock-stop endpoint"><span class="lock-waypoint">{}</span></li>"#,
			escape(name)
		)
	};
	if let Some(LockScope::Route { start, alternate_start, .. }) = scope {
		if let Some(alternate) = alternate_start {
			html.push_str(&endpoint(&format!("{start} or {alternate}")));
		} else {
			html.push_str(&endpoint(start));
		}
	}
	for parts in route.stops().chunk_by(RouteStop::same_waypoint) {
		let stop = &parts[0];
		if scope.is_none()
			&& parts.iter().all(|part| {
				part.trainers.is_empty()
					&& part.forced_wild.is_empty()
					&& (part.forced_heal.is_some() || part.heal_after_each_battle.is_some())
			})
		{
			step_index += parts.len();
			continue;
		}
		if matches!(scope, Some(LockScope::Location { location }) if location == stop.name) {
			html.push_str("<li>");
		} else {
			let _ = write!(
				html,
				r#"<li class="lock-stop"><span class="lock-waypoint">{name}{optional}</span>"#,
				name = escape(stop.name),
				optional = if stop.optional {
					"<small>Optional stop</small>"
				} else {
					""
				}
			);
		}
		if parts.iter().any(|part| {
			!part.trainers.is_empty()
				|| !part.forced_wild.is_empty()
				|| (scope.is_some() && (part.forced_heal.is_some() || part.heal_after_each_battle.is_some()))
		}) {
			html.push_str(r#"<ol class="trainer-route">"#);
			for (offset, part) in parts.iter().enumerate() {
				trainer_index = write_route_step(
					&mut html,
					part,
					id,
					step_index + offset,
					scope.is_some(),
					trainer_index,
					run,
					game,
				);
			}
			html.push_str("</ol>");
		}
		step_index += parts.len();
		html.push_str("</li>");
	}
	if let Some(LockScope::Route { end, .. }) = scope {
		html.push_str(&endpoint(end));
	}
	html.push_str("</ol>");
	html
}

fn write_route_step(
	html: &mut String,
	stop: &RouteStop<'_>,
	lock_id: &str,
	step_index: usize,
	is_lock: bool,
	mut trainer_index: usize,
	run: &Run,
	game: &Game,
) -> usize {
	let escaped_id = escape(lock_id);
	let auto_heal = stop.heal_after_each_battle.filter(|_| {
		is_lock && (!stop.trainers.is_empty() || !stop.forced_wild.is_empty())
	});
	if auto_heal.is_some() {
		html.push_str(r#"<li class="auto-heal-group"><ol class="auto-heal-battles">"#);
	}
	for group in stop.trainers.chunk_by(|left, right| left.1 == right.1) {
		let required = group[0].1;
		if !required {
			let count = group.len();
			let label = if stop.choose_one {
				String::from("Choose one trainer")
			} else if count == 1 {
				String::from("1 optional trainer")
			} else {
				format!("{count} optional trainers")
			};
			let _ = write!(
				html,
				r#"<li class="optional-group"><details id="trainer-group-{escaped_id}-{trainer_index}"><summary>{label}</summary><ol>"#
			);
		}
		for (trainer, _) in group {
			write_trainer(
				html,
				(lock_id, trainer_index),
				trainer,
				required,
				stop.name,
				game,
				run,
			);
			trainer_index += 1;
		}
		if !required {
			html.push_str("</ol></details></li>");
		}
	}
	for (index, battle) in stop.forced_wild.iter().enumerate() {
		if let Some(warning) = &battle.warning_before {
			html.push_str(&battle_warning(warning, true));
		}
		let name = escape(&battle.name);
		let state = status("Forced wild", "");
		let preview = trainer_team_preview(&battle.team, game, run);
		let heading = battle.team.iter().find_map(|mon| mon.aura).map_or_else(
			|| format!("<strong>{name}</strong>"),
			|aura| {
				format!(
					"<span><strong>{name}</strong><small>Aura · {}</small></span>",
					escape(&aura.label())
				)
			},
		);
		let calc = if game.calc.is_some() {
			let target = format!("{lock_id}:wild:{step_index}:{index}");
			format!(
				r#"<div class="plan-actions">{}</div>"#,
				button("calc", &target, "Damage calc", "plain")
			)
		} else {
			String::new()
		};
		let _ = write!(
			html,
			r#"<li class="trainer"><details id="wild-{escaped_id}-{step_index}-{index}"><summary class="trainer-name"><span class="landmark"><span class="chevron" aria-hidden="true"></span>{heading}</span><span class="trainer-summary-end">{preview}{state}</span></summary>{}{calc}</details></li>"#,
			opponents(&battle.team, game, Some(&battle.name))
		);
	}
	if auto_heal.is_some() {
		let _ = write!(
			html,
			r#"</ol><div class="route-heal auto-heal-label"><span class="heal-icon">{}</span><span>Auto-heal segment</span></div></li>"#,
			control_icon("heal"),
		);
	}
	if is_lock && stop.forced_heal.is_some() {
		let _ = write!(
			html,
			r#"<li class="route-heal"><span class="heal-icon">{}</span><span>Forced heal</span></li>"#,
			control_icon("heal"),
		);
	}
	trainer_index
}

fn write_trainer(
	html: &mut String,
	(entry, index): (&str, usize),
	trainer: &Trainer,
	required: bool,
	stop: &str,
	game: &Game,
	run: &Run,
) {
	if let Some(warning) = &trainer.warning_before {
		html.push_str(&battle_warning(warning, true));
	}
	let id = format!("trainer-{}-{index}", escape(entry));
	let team = trainer
		.selected_team(run.starter(game), run.opponent_choice.as_deref())
		.unwrap_or(&[]);
	let calc = if game.calc.is_some() && !team.is_empty() {
		format!(
			r#"<div class="plan-actions">{}</div>"#,
			button("calc", &format!("{entry}:{index}"), "Damage calc", "plain")
		)
	} else {
		String::new()
	};
	let mixed_participants = trainer
		.participants
		.iter()
		.any(|person| person.required == Some(false));
	let status = if mixed_participants {
		let count = trainer
			.participants
			.iter()
			.filter(|person| person.required == Some(true))
			.count();
		status(&format!("{count} required"), "")
	} else if required {
		status("Required", "")
	} else {
		String::new()
	};
	let portrait = trainer_portrait(game, &trainer.name, trainer.sprite.as_deref(), 40);
	let credit = trainer_credit_label(trainer.sprite.as_deref());
	let location = if trainer.location == stop {
		String::new()
	} else {
		format!("<small>{}</small>", escape(&trainer.location))
	};
	let availability = trainer
		.availability
		.as_deref()
		.map_or_else(String::new, |label| {
			format!("<small>{}</small>", escape(label))
		});
	if team.is_empty() {
		let choose = if trainer.opponent_teams.is_empty() {
			""
		} else {
			"Choose rival in settings"
		};
		let _ = write!(
			html,
			r#"<li class="trainer"><div class="trainer-name"><span class="landmark">{portrait}<span><strong>{}</strong> {format}{location}{availability}{credit}</span></span><span class="trainer-summary-end">{choose}{status}</span></div></li>"#,
			escape(&trainer.name),
			format = trainer_format_label(trainer),
		);
		return;
	}
	let preview = trainer_team_preview(team, game, run);
	let _ = write!(
		html,
		r#"<li class="trainer"><details id="{id}">
      <summary class="trainer-name"><span class="landmark"><span class="chevron" aria-hidden="true"></span>{portrait}<span>
			  <strong>{}</strong> {format}{location}{availability}{credit}</span></span><span class="trainer-summary-end">{preview}{status}</span></summary>
		{bag}{}{calc}</details></li>"#,
		escape(&trainer.name),
		opponents_by_trainer(team, &trainer.participants, game),
		format = trainer_format_label(trainer),
		bag = bag_items(&trainer.bag_items)
	);
}

fn trainer_team_preview(team: &[Opponent], game: &Game, run: &Run) -> String {
	if !run.view_options.show_trainer_teams {
		return String::new();
	}
	let icons: String = team
		.iter()
		.map(|mon| pokemon_sprite(game, &mon.species))
		.collect();
	format!(
		r#"<span class="roster-preview trainer-team-preview" aria-hidden="true">{icons}</span>"#
	)
}

fn bag_items(items: &[BagItem]) -> String {
	if items.is_empty() {
		return String::new();
	}
	let items: String = items
		.iter()
		.map(|item| item_label(&item.name, Some(item.count)))
		.collect();
	format!(r#"<dl class="battle-bag"><dt>Bag items</dt><dd>{items}</dd></dl>"#)
}

fn opponents(team: &[Opponent], game: &Game, wild_heading: Option<&str>) -> String {
	let mut html = String::from(r#"<ol class="party">"#);
	for mon in team {
		let item = mon
			.item
			.as_deref()
			.map_or_else(String::new, |name| item_label(name, None));
		let ability = if mon.ability_choices.is_empty() {
			mon.ability(&game.id).map_or_else(String::new, |name| {
				format!(
					r#"<span class="opponent-ability">Ability · {}</span>"#,
					escape(name)
				)
			})
		} else {
			format!(
				r#"<span class="opponent-ability">Ability · {}</span>"#,
				mon.ability_choices
					.iter()
					.map(|name| escape(name))
					.collect::<Vec<_>>()
					.join(" / ")
			)
		};
		let types = pokemon_types(game.pokemon(&mon.species));
		let moves = moveset(&mon.moves, game, mon.ivs);
		let species = if let Some((name, form)) = wild_heading
			.and_then(|_| mon.species.strip_suffix(')'))
			.and_then(|name| name.split_once(" ("))
		{
			wild_heading
				.filter(|_| team.len() == 1)
				.map_or_else(|| format!("{name} · {form}"), str::to_owned)
		} else {
			mon.species.clone()
		};
		let _ = write!(
			html,
			r#"<li class="opponent">
          {sprite}<div class="opponent-body"><div class="opponent-title"><strong>{}</strong><span>Lv {}</span>{types}{ability}{item}</div>
          {moves}</div></li>"#,
			escape(&species),
			mon.level,
			sprite = pokemon_sprite(game, &mon.species)
		);
	}
	html.push_str("</ol>");
	html
}

fn opponents_by_trainer(
	team: &[Opponent],
	participants: &[nuzlocke_core::BattleParticipant],
	game: &Game,
) -> String {
	if participants.is_empty() {
		return opponents(team, game, None);
	}
	let mut html = String::from(r#"<div class="battle-participants">"#);
	for participant in participants {
		let trainer_team: Vec<_> = participant
			.slots
			.iter()
			.map(|&slot| team[slot].clone())
			.collect();
		let participant_status = match participant.required {
			Some(true) => status("Required", ""),
			Some(false) => status("Optional", ""),
			None => String::new(),
		};
		let _ = write!(
			html,
			r#"<section class="battle-participant"><h4>{} {participant_status}</h4>{}{}</section>"#,
			escape(&participant.name),
			bag_items(&participant.bag_items),
			opponents(&trainer_team, game, None)
		);
	}
	html.push_str("</div>");
	html
}

fn moveset(moves: &[String], game: &Game, ivs: Option<[u8; 6]>) -> String {
	if moves.is_empty() {
		return String::new();
	}
	let mut html = String::from(r#"<ul class="moveset" aria-label="Moves">"#);
	for name in moves {
		let label = escape(name);
		let Some(info) = game.moves.get(name) else {
			let _ = write!(
				html,
				r#"<li class="move-row"><strong>{label}</strong></li>"#
			);
			continue;
		};
		let category = move_category_icon(&info.category);
		let hidden_power = (name == "Hidden Power").then(|| ivs.map(hidden_power));
		let move_type = match hidden_power {
			Some(Some((element, _))) => type_text(element),
			Some(None) => String::from("<span class=\"type\">Unknown type</span>"),
			None => type_text(&info.element),
		};
		let power = match hidden_power {
			Some(result) => result.map(|(_, power)| if game.generation >= 6 { 60 } else { power }),
			None => info.power,
		}
		.map_or_else(|| "—".into(), |value| value.to_string());
		let kind = match hidden_power {
			Some(Some((element, _))) => element,
			Some(None) => "unknown",
			None => info.element.as_str(),
		};
		let accuracy = info
			.accuracy
			.map_or_else(|| "—".into(), |value| format!("{value}%"));
		let pp = info
			.pp
			.map_or_else(|| "—".into(), |value| value.to_string());
		let _ = write!(
			html,
			r#"<li class="move-row" data-type="{key}">
          <div class="move-heading"><strong>{label}</strong>{element}</div>
          <div class="move-stats"><span>{category}</span><span>Power <b>{power}</b></span>
          <span>Acc <b>{accuracy}</b></span><span>PP <b>{pp}</b></span></div></li>"#,
			key = escape(&kind.to_ascii_lowercase()),
			element = move_type
		);
	}
	html.push_str("</ul>");
	html
}

fn type_text(element: &str) -> String {
	format!(
		r#"<span class="type" data-type="{}">{}</span>"#,
		escape(&element.to_ascii_lowercase()),
		escape(element)
	)
}

fn move_category_icon(category: &MoveCategory) -> &'static str {
	match category {
		MoveCategory::Physical => {
			r#"<img class="move-category-icon" src="/category-physical.png" alt="Physical" width="32" height="14">"#
		}
		MoveCategory::Special => {
			r#"<img class="move-category-icon" src="/category-special.png" alt="Special" width="32" height="14">"#
		}
		MoveCategory::Status => {
			r#"<img class="move-category-icon" src="/category-status.png" alt="Status" width="32" height="14">"#
		}
	}
}

fn pokemon_types(info: Option<&SpeciesInfo>) -> String {
	info.into_iter()
		.flat_map(SpeciesInfo::types)
		.map(|element| type_text(element))
		.collect()
}

pub fn item_sprite(item: &str, size: u8) -> String {
	if item.trim().is_empty() {
		return String::new();
	}
	let key = item
		.replace(['.', '\'', '’'], "")
		.split_whitespace()
		.collect::<Vec<_>>()
		.join("-")
		.to_ascii_lowercase();
	let url =
		format!("https://raw.githubusercontent.com/PokeAPI/sprites/master/sprites/items/{key}.png");
	sprite_html(Some(&url), "item-sprite", size, size)
}

fn item_label(item: &str, count: Option<NonZeroU8>) -> String {
	let icon = item_sprite(item, 20);
	let quantity = count.map_or_else(String::new, |number| format!(" ×{number}"));
	format!(
		r#"<span class="item-label">{icon}{}{quantity}</span>"#,
		escape(item)
	)
}

pub fn sprite_html(url: Option<&str>, class: &str, width: u8, height: u8) -> String {
	url.filter(|url| url.starts_with("https://")).map_or_else(String::new, |url| {
		format!(r#"<img class="{class}" width="{width}" height="{height}" src="{}" alt="" data-sprite loading="lazy" decoding="async" referrerpolicy="no-referrer">"#, escape(url))
	})
}

fn trainer_portrait(game: &Game, name: &str, url: Option<&str>, size: u8) -> String {
	const PORTRAIT_COLUMNS: u16 = 24;
	if let Some(slot) = url
		.and_then(|url| url.strip_prefix("/trainer-portraits.png#"))
		.and_then(|slot| slot.parse::<u16>().ok())
	{
		let size = u16::from(size);
		let x = slot % PORTRAIT_COLUMNS * size;
		let y = u32::from(slot / PORTRAIT_COLUMNS) * u32::from(size);
		let width = PORTRAIT_COLUMNS * size;
		let credit = trainer_credit(slot).map_or_else(
			|| r#"aria-hidden="true""#.to_string(),
			|credit| {
				format!(
					r#"role="img" aria-label="Trainer sprite by {artist}" title="Trainer sprite by {artist}" data-source-sprite="{file}""#,
					artist = escape(&credit.artist),
					file = escape(&credit.file),
				)
			},
		);
		return format!(
			r#"<span class="trainer-portrait trainer-portrait-local" style="--portrait-size: {size}px; background-size: {width}px auto; background-position: -{x}px -{y}px" {credit}></span>"#
		);
	}
	let sprite = sprite_html(url, "trainer-sprite", size, size);
	let species = url
		.and_then(|url| url.strip_prefix("pokemon:"))
		.unwrap_or(name);
	let fallback = if game.pokemon(species).and_then(|mon| mon.icon()).is_some() {
		pokemon_sprite(game, species)
	} else {
		control_icon("trainer")
	};
	format!(
		r#"<span class="trainer-portrait" style="--portrait-size: {size}px" aria-hidden="true">{sprite}<span class="trainer-portrait-fallback">{fallback}</span></span>"#
	)
}

pub fn pokemon_sprite(game: &Game, species: &str) -> String {
	let Some(info) = game.pokemon(species) else {
		return String::new();
	};
	if let Some([x, y, width, height]) = info.icon() {
		return format!(
			r#"<span class="pokemon-sprite sprite-slot" aria-hidden="true"><span class="local-sprite" style="--sprite-x: {x}px; --sprite-y: {y}px; --sprite-w: {width}px; --sprite-h: {height}px"></span></span>"#
		);
	}
	let id = info.id();
	let url = format!("https://raw.githubusercontent.com/PokeAPI/sprites/master/sprites/pokemon/versions/generation-vii/icons/{id}.png");
	sprite_html(Some(&url), "pokemon-sprite", 40, 30)
}

pub fn picker_options(
	id: &str,
	choices: &[PickerChoice],
	active: Option<usize>,
	game: &Game,
	duplicates: &BTreeSet<u16>,
) -> String {
	let mut html = String::new();
	let mut current = None;
	let id = escape(id);
	for (index, choice) in choices.iter().enumerate() {
		if current != Some(choice.group) {
			current = Some(choice.group);
			let _ = write!(
				html,
				r#"<li class="picker-heading" role="presentation">{}</li>"#,
				choice.group,
			);
		}
		let sprite = pokemon_sprite(game, &choice.name);
		let info = game.pokemon(&choice.name);
		let types = pokemon_types(info);
		let (duplicate, note) = if info.is_some_and(|info| duplicates.contains(&info.id())) {
			(
				" is-duplicate",
				r#"<small class="picker-duplicate">Duplicate</small>"#,
			)
		} else {
			("", "")
		};
		let fainted = if choice.fainted { " is-fainted" } else { "" };
		let selected = active == Some(index);
		let _ = write!(
			html,
			r#"<li id="choice-{id}-{index}" class="picker-option{duplicate}{fainted}" role="option" data-picker-option="{index}" aria-selected="{selected}">
          {sprite}<span class="picker-name">{}{note}</span><span class="picker-types">{types}</span></li>"#,
			escape(choice.label.as_deref().unwrap_or(&choice.name))
		);
	}
	html
}

pub fn calc_team(team: &[Opponent]) -> String {
	team.iter()
		.map(|mon| {
			let mut output = mon.species.clone();
			if let Some(item) = &mon.item {
				let _ = write!(output, " @ {item}");
			}
			let _ = write!(output, "\nLevel: {}", mon.level);
			for move_name in &mon.moves {
				let move_name = if move_name == "Faint Attack" {
					"Feint Attack"
				} else {
					move_name
				};
				let _ = write!(output, "\n- {move_name}");
			}
			output
		})
		.collect::<Vec<_>>()
		.join("\n\n")
}

pub fn new_run_dialog(games: &[GameLabel], preferred: Option<&str>) -> String {
	let choices: String = games
		.iter()
		.map(|item| option(&item.id, &item.name, Some(item.id.as_str()) == preferred))
		.collect();
	let body = format!(
		r#"<label>Game<select name="game_id" class="field select" autofocus>{choices}</select></label><fieldset class="run-create-options"><legend>Display options</legend><label><input type="checkbox" name="show_area_locks" checked> Show area locks</label><label><input type="checkbox" name="show_optional_areas" checked> Show optional areas</label><label><input type="checkbox" name="show_team_caps"> Show team caps</label><label><input type="checkbox" name="show_trainer_teams"> Show trainer teams</label></fieldset>"#
	);
	form_dialog("new", "", "New run", &body, "Create run", "primary")
}

pub fn evolution_dialog(id: &str, pokemon: &Pokemon, options: &[String], game: &Game) -> String {
	let mut choices = String::new();
	for species in options {
		let _ = write!(
			choices,
			r#"<button type="submit" name="species" value="{name}" class="button evolution-option">{}<span>{name}</span></button>"#,
			pokemon_sprite(game, species),
			name = escape(species),
		);
	}
	format!(
		r#"<h2 id="dialog-title">Evolve {}</h2>
      <form data-command="submit_evolution" data-value="{}">
        <div class="evolution-options">{choices}</div>
        <p class="form-error" role="alert" hidden></p>
        <div class="dialog-actions">
          <button type="button" class="button plain" data-command="close">Cancel</button>
        </div>
      </form>"#,
		escape(&format_name(pokemon)),
		escape(id),
	)
}

pub fn dialog(command: &str, id: &str, snapshot: &Snapshot, game: &Game) -> Option<String> {
	if command == "trainer_lookup" {
		return trainer_lookup_dialog(id, &snapshot.run, game);
	}
	let run = &snapshot.run;
	let (title, body, submit) = match command {
		"delete_run" => {
			let id = snapshot.id;
			let body = format!(
				r#"<p>Permanently delete {} · Run {id} and its progress?</p><input type="hidden" name="revision" value="{}">"#,
				escape(&game.name),
				run.revision,
			);
			return Some(form_dialog(
				command,
				&id.to_string(),
				"Delete run",
				&body,
				"Delete run",
				"danger",
			));
		}
		"trade" => {
			caught_name(run.encounters.get(id)?)?;
			let body = pokemon_fields().to_string();
			("Log in-game trade", body, "Save trade")
		}
		"death" => {
			let encounter = run.encounters.get(id)?;
			let current = caught_name(encounter)?;
			let (title, cause) = match encounter {
				Encounter::Dead { cause, .. } => ("Faint note", cause.as_str()),
				_ => ("Log faint", ""),
			};
			(
				title,
				format!(
					r#"<p class="dialog-desc">{}</p>
              <label>Cause or battle <input class="field" name="cause" maxlength="140" value="{}" placeholder="Optional"></label>"#,
					escape(&format_name(current)),
					escape(cause)
				),
				"Save",
			)
		}
		_ => return None,
	};
	Some(form_dialog(command, id, title, &body, submit, "primary"))
}

fn trainer_lookup_dialog(target: &str, run: &Run, game: &Game) -> Option<String> {
	let starter = run.starter(game);
	let (name, location, team, participants, bag, format_label, sprite, needs_choice) =
		if let Some(battle) = game
			.entry(target)
			.and_then(|entry| entry.battle_with_opponent(starter, run.opponent_choice.as_deref()))
		{
			let needs_choice = game.entry(target).is_some_and(|entry| {
				matches!(&entry.detail,
				Detail::Battle { opponent_teams, .. } if !opponent_teams.is_empty() && battle.team.is_empty())
			});
			(
				battle.name,
				battle.location,
				battle.team,
				battle.participants,
				battle.bag_items,
				battle_format_label(battle.format),
				battle.sprite,
				needs_choice,
			)
		} else {
			let (id, index) = target.rsplit_once(':')?;
			let route = match &game.entry(id)?.detail {
				Detail::AreaLock { route, .. } | Detail::SideArea { route } => route,
				_ => return None,
			};
			let (trainer, _) = route.entries().nth(index.parse().ok()?)?;
			let selected = trainer.selected_team(starter, run.opponent_choice.as_deref());
			(
				trainer.name.as_str(),
				trainer.location.as_str(),
				selected.unwrap_or(&[]),
				trainer.participants.as_slice(),
				trainer.bag_items.as_slice(),
				trainer_format_label(trainer),
				trainer.sprite.as_deref(),
				selected.is_none() && !trainer.opponent_teams.is_empty(),
			)
		};
	let calc = if game.calc.is_some() && !team.is_empty() {
		button("calc", target, "Damage calc", "plain")
	} else {
		String::new()
	};
	Some(format!(
		r#"<div class="trainer-lookup-dialog"><header>{portrait}<span><h2 id="dialog-title">{name} {format_label}</h2><small>{location}</small></span><button type="button" class="button plain" data-command="close" aria-label="Close">×</button></header>{bag}{team}{choice}<div class="plan-actions">{calc}</div></div>"#,
		portrait = trainer_portrait(game, name, sprite, 40),
		name = escape(name),
		location = escape(location),
		bag = bag_items(bag),
		team = opponents_by_trainer(team, participants, game),
		choice = if needs_choice {
			if run.opponent_choice.is_none() {
				"Choose rival in settings"
			} else {
				"Record your starter"
			}
		} else {
			""
		},
	))
}

fn form_dialog(
	command: &str,
	id: &str,
	title: &str,
	body: &str,
	submit: &str,
	style: &str,
) -> String {
	let cancel_focus = if command == "delete_run" {
		" autofocus"
	} else {
		""
	};
	format!(
		r#"<h2 id="dialog-title">{title}</h2>
      <form data-command="submit_{command}" data-value="{value}">
        {body}<p class="form-error" role="alert" hidden></p>
        <div class="dialog-actions">
          <button type="button" class="button plain" data-command="close"{cancel_focus}>Cancel</button>
          <button type="submit" class="button {style}">{submit}</button>
        </div>
      </form>"#,
		value = escape(id)
	)
}

fn pokemon_fields() -> &'static str {
	r#"<label>Pokémon<input class="field" name="species" maxlength="60" required autofocus placeholder="Species"></label>
      <label>Nickname<input class="field" name="nickname" maxlength="60" placeholder="Optional"></label>"#
}

pub fn overlay(overview: Option<&Overview>, error: Option<&str>) -> String {
	let mut html = String::from(r#"<main class="overlay-shell">"#);
	if let Some(overview) = overview {
		let summary = &overview.summary;
		let cap = summary
			.level_cap
			.map_or_else(|| "∞".into(), |n| n.to_string());
		let badges = format!("{}/{}", summary.badges, summary.total_badges);
		let _ = write!(
			html,
			r#"<h1 class="overlay-title">{}</h1>
          <div class="overlay-stats">
          <span>Level cap <strong>{cap}</strong></span><span>Badges <strong>{badges}</strong></span>
          <span>Living <strong>{}</strong></span><span>Deaths <strong>{}</strong></span></div>"#,
			escape(&overview.game),
			summary.living,
			summary.death_count
		);
		if !summary.recent_deaths.is_empty() {
			let recent = summary
				.recent_deaths
				.iter()
				.map(|death| {
					let name = if death.pokemon.nickname.is_empty() {
						&death.pokemon.species
					} else {
						&death.pokemon.nickname
					};
					escape(name)
				})
				.collect::<Vec<_>>()
				.join(" · ");
			let _ = write!(
				html,
				r#"<p class="overlay-recent">Recent deaths · {recent}</p>"#
			);
		}
		if let Some(name) = &overview.active_lock_name {
			let _ = write!(
				html,
				r#"<p class="overlay-lock"><span class="lock-status locked">{}Area locked</span> · {}</p>"#,
				control_icon("locked"),
				escape(name)
			);
		} else if let Some(name) = &overview.next_battle_name {
			let _ = write!(
				html,
				r#"<p class="overlay-lock">Next battle · {}</p>"#,
				escape(name)
			);
		}
	}
	if let Some(error) = error {
		let _ = write!(html, r#"<p class="overlay-error">{}</p>"#, escape(error));
	}
	html.push_str("</main>");
	html
}

pub fn loading_error(message: &str) -> String {
	format!(
		r#"<main class="loading"><h1>Waypoint</h1><p>{}</p><p><a href="/">Open tracker</a></p></main>"#,
		escape(message)
	)
}

fn device_controls() -> String {
	format!(
		r#"<div class="sync-controls"><button type="button" class="button plain icon-button" data-pair-device title="Devices" aria-label="Devices">{}<span class="sr-only">Devices</span></button><button type="button" class="button plain icon-button" data-sync-status aria-live="polite" title="Synced" aria-label="Synced" hidden>{}{}{}<span class="sr-only">Synced</span></button></div>"#,
		control_icon("devices"),
		control_icon_with_class("sync-ok", "sync-icon sync-ok "),
		control_icon_with_class("sync-wait", "sync-icon sync-wait "),
		control_icon_with_class("sync-alert", "sync-icon sync-alert "),
	)
}

pub fn empty_runs() -> String {
	format!(
		r#"<main class="wrap"><h1>Waypoint</h1><p class="empty">No runs yet.</p>{}{}</main>"#,
		button("new", "", "New run", "primary"),
		device_controls(),
	)
}

pub fn save_import_dialog() -> String {
	format!(
		r#"<h2 id="dialog-title">Import save</h2><p>Choose a battery save to review captures, evolutions, nicknames, and badges.</p>
	<button type="button" class="button" data-open-save>Choose save</button><input type="file" id="calc-save" class="sr-only" accept=".sav,.dsv,application/octet-stream" data-max-size="{MAX_SAVE_BYTES}">
	<p id="calc-import-error" class="form-error" role="alert" hidden></p>
	<div class="dialog-actions"><button type="button" class="button plain" data-command="close">Cancel</button></div>"#
	)
}

pub fn save_review_dialog(
	game: &Game,
	run: &Run,
	save: &SaveSnapshot,
	review: &SaveReview,
) -> String {
	let mut rows = String::new();
	for proposal in &review.proposals {
		let sprite = match &proposal.kind {
			SaveProposalKind::Badge { entry } => match game.entry(entry).map(|e| &e.detail) {
				Some(Detail::Battle { badge, .. }) => battle_badge(badge.as_ref(), true),
				_ => String::new(),
			},
			_ => pokemon_sprite(game, &proposal.species),
		};
		let key = escape(&proposal.key);
		let (checked, detail) = match &proposal.kind {
			SaveProposalKind::Capture { suggested } => {
				let set = save
					.sets
					.iter()
					.find(|set| proposal.key == format!("capture:{}", set.save_id))
					.expect("review set");
				let mut options = String::new();
				for id in save_trade_options(game, run, save, set) {
					let Some(Encounter::Caught { caught }) = run.encounters.get(&id) else {
						continue;
					};
					let Some(entry) = game.entry(&id) else {
						continue;
					};
					let label = format!(
						"Trade for {} · {}",
						format_name(caught.current()),
						entry.name
					);
					options.push_str(&option(&format!("trade:{id}"), &label, false));
				}
				options.extend(
					save_encounter_options(game, run, save, set)
						.iter()
						.filter_map(|id| {
							let entry = game.entry(id)?;
							let label = match run.encounters.get(id) {
								Some(Encounter::Missed) => {
									format!("Replace missed · {}", entry.name)
								}
								Some(_) => format!("Link · {}", entry.name),
								None => format!("New catch · {}", entry.name),
							};
							Some(option(id, &label, suggested.as_ref() == Some(id)))
						}),
				);
				let different_ot = different_original_trainer(save, set);
				(
					suggested.is_some(),
					format!(
						r#"<small>Lv {} · {}{}{}</small><select class="field select" name="entry:{key}" aria-label="Encounter for {}"><option value="">Choose encounter…</option>{options}</select>"#,
						set.level,
						escape(&set.met_location),
						if set.hatched { " · Hatched" } else { "" },
						if different_ot {
							" · Possible trade (Different OT)"
						} else {
							""
						},
						escape(&proposal.label)
					),
				)
			}
			SaveProposalKind::Badge { entry } => (
				true,
				game.entry(entry)
					.and_then(|e| match &e.detail {
						Detail::Battle {
							badge: Some(badge), ..
						} => Some(format!("<small>{}</small>", escape(&badge.name))),
						_ => None,
					})
					.unwrap_or_default(),
			),
			SaveProposalKind::Species { entry, .. } | SaveProposalKind::Nickname { entry, .. } => (
				true,
				format!(
					"<small>{}</small>",
					escape(game.entry(entry).map_or("", |e| e.name.as_str()))
				),
			),
		};
		let dependency = match &proposal.kind {
			SaveProposalKind::Species { entry, .. } | SaveProposalKind::Nickname { entry, .. } => {
				let identity = proposal.key.split_once(':').map_or("", |(_, id)| id);
				if review
					.proposals
					.iter()
					.any(|p| p.key == format!("capture:{identity}"))
				{
					format!(
						r#" data-save-dependency="capture:{}" data-save-entry="{}""#,
						escape(identity),
						escape(entry)
					)
				} else {
					String::new()
				}
			}
			_ => String::new(),
		};
		let _ = write!(
			rows,
			r#"<li class="save-change"{dependency}><input type="checkbox" id="save-{key}" name="save:{key}"{}>{sprite}<div><label for="save-{key}">{}</label>{detail}</div></li>"#,
			if checked { " checked" } else { "" },
			escape(&proposal.label)
		);
	}
	if rows.is_empty() {
		rows.push_str(r#"<li class="empty">No tracker changes found.</li>"#);
	}
	let protected = if review.protected > 0 {
		format!(
			r#"<p class="save-note">{} manually edited Pokémon protected.</p>"#,
			review.protected
		)
	} else {
		String::new()
	};
	format!(
		r#"<h2 id="dialog-title">Review save changes</h2><p>{}{} Pokémon · {} {}</p>
	<form data-command="submit_save_import" class="save-review"><ul class="save-changes">{rows}</ul>{protected}
	<p class="form-error" role="alert" hidden></p><div class="dialog-actions">
	<button class="button plain" type="button" data-command="close">Cancel</button>
	<button class="button plain" type="submit" name="mode" value="sets_only" formnovalidate>Calculator sets only</button>
	<button class="button" type="submit">Apply selected</button></div></form>"#,
		if save.trainer_name.is_empty() {
			String::new()
		} else {
			format!("{} · ", escape(&save.trainer_name))
		},
		save.sets.len(),
		save.badges.count_ones(),
		if save.badges.count_ones() == 1 {
			"badge"
		} else {
			"badges"
		},
	)
}
