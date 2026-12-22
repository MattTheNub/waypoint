use super::*;
use axum::{
	body::{to_bytes, Body},
	http::Request,
};
use tower::ServiceExt;

// Catalogs whose area-lock lineups have moved beyond placeholders.
const POPULATED_LOCK_CATALOGS: &[&str] = &["black", "white", "heartgold", "soulsilver"];

#[test]
fn locked_battles_follow_the_lock_and_driftveil_bianca_stays_standalone() {
	use nuzlocke_core::{Action, Detail, LockStatus};

	let games = bundled_games().unwrap();
	for version in ["black", "white"] {
		let game = &games[version];
		assert!(game.containing_lock("bianca-driftveil").is_none());
		let Detail::AreaLock { .. } = &game.entry("driftveil-to-mistralton").unwrap().detail else {
			unreachable!()
		};
		let mut run = Run::new(game);
		run.apply(
			game,
			Action::Defeat {
				id: "bianca-driftveil".into(),
			},
		)
		.unwrap();
	}
	let game = &games["heartgold"];
	let (battle, lock) = game
		.entries()
		.filter(|entry| matches!(entry.detail, Detail::Battle { .. }))
		.find_map(|entry| {
			game.containing_lock(&entry.id)
				.map(|lock| (entry.id.clone(), lock.to_owned()))
		})
		.unwrap();
	let mut run = Run::new(game);
	assert!(run
		.apply(game, Action::Defeat { id: battle.clone() })
		.is_err());
	assert!(!run.battle_completed(game, &battle));
	run.apply(
		game,
		Action::SetLock {
			id: lock,
			status: LockStatus::Cleared,
		},
	)
	.unwrap();
	assert!(run.battle_completed(game, &battle));
}

#[test]
fn azalea_rival_win_is_separate_from_the_route_34_lock() {
	use nuzlocke_core::{Action, Detail, LockStatus};

	const RIVAL: &str = "silver-2";
	const LOCK: &str = "ilex-route34-lock";
	let games = bundled_games().unwrap();
	for version in ["heartgold", "soulsilver"] {
		let game = &games[version];
		let position = |id| game.entries().position(|entry| entry.id == id).unwrap();
		assert!(position(RIVAL) < position("ilex-forest"));
		assert!(position("route-34") < position(LOCK));
		assert!(position(LOCK) < position("goldenrod-city"));
		assert!(game.containing_lock(RIVAL).is_none());
		let Detail::AreaLock { route, .. } = &game.entry(LOCK).unwrap().detail else {
			panic!("Missing the Route 34 lock");
		};
		assert!(route.stops().iter().all(|stop| stop.name == "Route 34"));

		let mut run = Run::new(game);
		run.apply(
			game,
			Action::SetLock {
				id: LOCK.into(),
				status: LockStatus::Cleared,
			},
		)
		.unwrap();
		assert!(!run.battle_completed(game, RIVAL));
		run.apply(game, Action::Defeat { id: RIVAL.into() })
			.unwrap();
		assert!(run.battle_completed(game, RIVAL));

		let mut old_run = Run::new(game);
		old_run.locks.insert(LOCK.into(), LockStatus::Cleared);
		assert!(old_run.battle_completed(game, RIVAL));
		let mut reopen_rival = old_run.clone();
		reopen_rival
			.apply(game, Action::ReopenBattle { id: RIVAL.into() })
			.unwrap();
		assert!(!reopen_rival.battle_completed(game, RIVAL));
		assert_eq!(reopen_rival.lock_status(LOCK), LockStatus::Cleared);

		old_run
			.apply(game, Action::ReopenLock { id: LOCK.into() })
			.unwrap();
		assert!(old_run.battle_completed(game, RIVAL));
		assert_eq!(old_run.lock_status(LOCK), LockStatus::Pending);
	}
}

fn test_app(path: PathBuf) -> Router {
	let games = bundled_games().unwrap();
	let run = Run::new(&games["emerald"]);
	router(App {
		games,
		store: Store::open(path, run).unwrap(),
		browser: axum::body::Bytes::from_static(b"test module"),
		overlay_key: None,
	})
}

#[test]
fn bundled_learnsets_reference_catalog_moves_and_the_game_generation() {
	for game in bundled_games().unwrap().into_values() {
		assert!(
			!game.learnsets.is_empty(),
			"{} has no learnset data",
			game.id
		);
		for (species, moves) in &game.learnsets {
			assert!(game.pokedex.contains_key(species));
			for (name, methods) in moves {
				assert!(game.moves.contains_key(name));
				assert!(methods
					.iter()
					.all(|source| source.starts_with(char::from(b'0' + game.generation))));
			}
		}
	}
}

#[test]
fn gendered_species_keep_their_own_learnsets() {
	for game in bundled_games().unwrap().into_values() {
		for species in ["Nidoran♀", "Nidoran♂"] {
			if game.pokedex.contains_key(species) {
				assert!(
					game.learnsets.get(species).is_some_and(|moves| !moves.is_empty()),
					"{} is missing {species} learnset data",
					game.id
				);
			}
		}
	}
}

async fn call(app: &Router, path: &str, input: Option<Value>) -> (StatusCode, Value) {
	let request = if let Some(input) = input {
		Request::post(path)
			.header(header::CONTENT_TYPE, "application/json")
			.body(Body::from(input.to_string()))
	} else {
		Request::get(path).body(Body::empty())
	}
	.unwrap();
	let response = app.clone().oneshot(request).await.unwrap();
	let status = response.status();
	let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
	(status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn deleting_runs_persists_and_preserves_unique_ids() {
	let path = env::temp_dir().join(format!("waypoint-delete-test-{}.toml", std::process::id()));
	let app = test_app(path.clone());
	let (status, new_run) = call(&app, "/api/runs", Some(json!({"game_id": "white", "view_options": {
		"show_area_locks": false, "show_team_caps": true, "show_trainer_teams": true
	}}))).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(new_run["id"], 2);
	assert_eq!(new_run["run"]["view_options"]["show_area_locks"], false);
	assert_eq!(new_run["run"]["view_options"]["show_team_caps"], true);
	assert_eq!(new_run["run"]["view_options"]["show_trainer_teams"], true);
	assert_eq!(
		call(&app, "/api/runs/2/delete", Some(json!({"revision": 1})))
			.await
			.0,
		StatusCode::CONFLICT
	);
	assert_eq!(
		call(&app, "/api/runs/2/delete", Some(json!({"revision": 0}))).await,
		(StatusCode::OK, json!([{"id": 1, "game_id": "emerald"}]))
	);
	assert_eq!(
		call(&app, "/api/runs/2/overview", None).await.0,
		StatusCode::NOT_FOUND
	);
	assert_eq!(
		call(&app, "/api/runs/1/delete", Some(json!({"revision": 0}))).await,
		(StatusCode::OK, json!([]))
	);
	drop(app);

	let app = test_app(path.clone());
	assert_eq!(
		call(&app, "/api/runs", None).await,
		(StatusCode::OK, json!([]))
	);
	let (status, new_run) = call(&app, "/api/runs", Some(json!({"game_id": "white"}))).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(new_run["id"], 3);
	fs::remove_file(path).unwrap();
}

#[test]
fn saved_story_waits_restore_as_pending_locks() {
	use nuzlocke_core::LockStatus;

	let games = bundled_games().unwrap();
	let game = &games["white"];
	let run: Run = toml::from_str(
		r#"
game_id = "white"
revision = 7
defeated = []
league_started = false
encounters = {}
locks = { accumula-to-striaton = "waiting_for_story", striaton-gym-lock = "cleared" }
"#,
	)
	.unwrap();
	assert!(!run.locks.contains_key("accumula-to-striaton"));
	assert_eq!(run.lock_status("striaton-gym-lock"), LockStatus::Cleared);
	assert_eq!(
		run.summary(game).unwrap().next_lock.as_deref(),
		Some("accumula-to-striaton")
	);
}

#[test]
fn alola_story_gauntlets_are_in_progression_order() {
	use nuzlocke_core::{Detail, LockScope};

	let games = bundled_games().unwrap();
	for version in ["sun", "moon", "ultra-sun", "ultra-moon"] {
		let game = &games[version];
		let position = |id| game.entries().position(|entry| entry.id == id).unwrap();
		let po_town = position("po-town-shady-house-lock");
		let aether = position("malie-city-aether-paradise-lock");
		assert!(po_town < position("guzma-2"));
		assert!(position("island-kahuna-nanu") < aether);
		assert!(aether < position("faba"));
		assert!(position("lusamine") < position("seafolk-village"));

		let Detail::AreaLock {
			scope: LockScope::Route { start, end },
			route,
		} = &game
			.entry("malie-city-aether-paradise-lock")
			.unwrap()
			.detail
		else {
			panic!("Missing Aether Paradise route lock in {version}");
		};
		assert_eq!(start, "Malie City Pokémon Center");
		assert_eq!(end, "Seafolk Village Pokémon Center");
		assert_eq!(route.stops()[0].name, "Aether Paradise");

		if version.starts_with("ultra-") {
			assert!(position("lusamine") < position("giovanni"));
			assert_eq!(
				game.containing_lock("lusamine"),
				Some("malie-city-aether-paradise-lock")
			);
			assert_eq!(game.containing_lock("necrozma"), Some("altar-necrozma"));
			for (employee, _) in route
				.entries()
				.filter(|(trainer, _)| trainer.name.starts_with("Aether Foundation Employee"))
			{
				assert_eq!(employee.name, "Aether Foundation Employee");
				assert!(!employee.team.is_empty());
				assert!(employee.sprite.is_some());
			}
		}
	}
}

#[test]
fn postgame_stages_have_no_area_locks() {
	use nuzlocke_core::Detail;

	for game in bundled_games().unwrap().values() {
		for stage in &game.stages {
			if stage.name.eq_ignore_ascii_case("postgame") {
				assert!(
					stage.entries.iter().all(|entry| !matches!(entry.detail, Detail::AreaLock { .. })),
					"{} has a postgame area lock",
					game.id
				);
			}
		}
	}
}

#[test]
fn hgss_area_locks_cover_both_regions_and_keep_leaders_after_gym_goals() {
	use nuzlocke_core::{BattleKind, Detail, LockScope};

	let games = bundled_games().unwrap();
	for version in ["heartgold", "soulsilver"] {
		let game = &games[version];
		let entries: Vec<_> = game.entries().collect();
		let locks: Vec<_> = entries
			.iter()
			.filter(|e| matches!(e.detail, Detail::AreaLock { .. }))
			.collect();
		assert!(!locks.is_empty());
		for lock in &locks {
			let Detail::AreaLock { scope, route } = &lock.detail else {
				unreachable!()
			};
			let places: Vec<_> = match scope {
				LockScope::Location { location } => vec![location.as_str()],
				LockScope::Route { start, end } => {
					assert!([start, end].iter().all(|place| {
						place.contains("Pokémon Center") || place.contains("player's house")
					}));
					vec![start.as_str(), end.as_str()]
				}
			};
			assert!(places.iter().all(|place| !place.contains("after ")
				&& !place.contains("defeated")
				&& !place.contains("stand before")));
			for (trainer, _) in route.entries() {
				assert!(
					!trainer.team.is_empty(),
					"{version}/{}: {}",
					lock.id,
					trainer.name
				);
				assert!(trainer
					.sprite
					.as_ref()
					.is_some_and(|sprite| sprite.starts_with("/trainer-portraits.png#")));
				assert!(!trainer.name.contains('('));
				for mon in trainer
					.team
					.iter()
					.chain(trainer.starter_teams.values().flatten())
				{
					assert!(game.pokemon(&mon.species).is_some());
					assert!(mon.ability.is_some());
					assert!(!mon.moves.is_empty());
					assert!(mon.moves.iter().all(|m| game.moves.contains_key(m)));
				}
			}
		}
		assert!(game.entry("first-rival-lock").is_none());
		assert!(game.containing_lock("silver").is_none());
		for gym in entries.iter().filter(|e| {
			matches!(
				e.detail,
				Detail::Battle {
					kind: BattleKind::Gym,
					..
				}
			)
		}) {
			assert!(game.containing_lock(&gym.id).is_none());
			let lock = if gym.id == "lt-surge" {
				"surge-lock".into()
			} else {
				format!("{}-lock", gym.id)
			};
			let gym_pos = entries.iter().position(|e| e.id == gym.id).unwrap();
			if let Some(lock_pos) = entries.iter().position(|e| e.id == lock) {
				assert!(lock_pos < gym_pos);
			}
		}
		let Detail::AreaLock { route, .. } = &game
			.entry("mahogany-town-rocket-hideout-lock")
			.unwrap()
			.detail
		else {
			unreachable!()
		};
		assert!(route.stops().iter().any(|stop| stop.forced_heal.is_some()));
		let electrodes: Vec<_> = route
			.stops()
			.iter()
			.flat_map(|stop| stop.forced_wild)
			.collect();
		assert_eq!(electrodes.len(), 3);
		assert!(electrodes
			.iter()
			.all(|wild| wild.team.len() == 1 && wild.team[0].species == "Electrode"));
		let Detail::AreaLock { route, .. } =
			&game.entry("violet-city-sprout-tower-lock").unwrap().detail
		else {
			unreachable!()
		};
		assert_eq!(route.entries().filter(|(_, required)| *required).count(), 6);
		assert!(route
			.entries()
			.any(|(trainer, required)| trainer.name == "Sage Troy" && !required));
		for id in ["will", "koga", "bruno", "karen", "lance"] {
			assert!(game.containing_lock(id).is_none());
		}
		assert!(game.entry("elite-four-lock").is_none());
		let mut run = Run::new(game);
		assert_eq!(run.summary(game).unwrap().total_badges, 16);
		run.apply(game, nuzlocke_core::Action::ToggleKantoSequence)
			.unwrap();
		assert_eq!(run.summary(game).unwrap().total_badges, 8);
		let mascot = if version == "heartgold" {
			("bell-tower-lock", "Ho-Oh")
		} else {
			("whirl-islands-lock", "Lugia")
		};
		let Detail::AreaLock { route, .. } = &game.entry(mascot.0).unwrap().detail else {
			unreachable!()
		};
		assert!(route
			.stops()
			.iter()
			.flat_map(|stop| stop.forced_wild)
			.any(|wild| wild.team[0].species == mascot.1 && wild.team[0].level == 45));
		for (id, badge_name) in [
			("lt-surge", "Thunder Badge"),
			("sabrina", "Marsh Badge"),
			("brock", "Boulder Badge"),
			("misty", "Cascade Badge"),
		] {
			let Detail::Battle {
				badge: Some(badge), ..
			} = &game.entry(id).unwrap().detail
			else {
				unreachable!()
			};
			assert_eq!(badge.name, badge_name);
		}
	}
}

#[test]
fn populated_area_locks_require_a_trainer_or_forced_wild_battle() {
	use nuzlocke_core::Detail;

	let games = bundled_games().unwrap();
	for &version in POPULATED_LOCK_CATALOGS {
		for entry in games[version].entries() {
			let Detail::AreaLock { route, .. } = &entry.detail else {
				continue;
			};
			assert!(
				route
					.stops()
					.iter()
					.any(|stop| !stop.trainers.is_empty() || !stop.forced_wild.is_empty()),
				"{version}/{} has neither trainers nor forced wild battles",
				entry.id
			);
		}
	}
}

#[test]
fn audited_area_locks_include_battle_lineups() {
	use nuzlocke_core::Detail;

	let games = bundled_games().unwrap();
	for version in ["black-2", "white-2", "ultra-sun", "ultra-moon"] {
		for entry in games[version].entries() {
			let Detail::AreaLock { route, .. } = &entry.detail else {
				continue;
			};
			let stops = route.stops();
			assert!(
				stops
					.iter()
					.any(|stop| !stop.trainers.is_empty() || !stop.forced_wild.is_empty()),
				"{version}/{} has no battles",
				entry.id
			);
			for (trainer, _) in route.entries() {
				assert!(
					!trainer.team.is_empty(),
					"{version}/{} is missing the team for {}",
					entry.id,
					trainer.name
				);
			}
		}
	}
}

#[test]
fn bundled_wild_battles_have_plain_headings_and_opponents() {
	use nuzlocke_core::Detail;

	for game in bundled_games().unwrap().values() {
		for entry in game.entries() {
			if let Detail::AreaLock { route, .. } = &entry.detail {
				for battle in route.stops().into_iter().flat_map(|stop| stop.forced_wild) {
					assert!(
						!battle.name.contains(['(', ')']),
						"{}/{} has a parenthetical in {}",
						game.id,
						entry.id,
						battle.name
					);
					assert!(
						!battle.team.is_empty(),
						"{}/{}: {}",
						game.id,
						entry.id,
						battle.name
					);
				}
			}
		}
	}
}

#[test]
fn battle_royal_presets_keep_the_fixed_opponents_and_add_haus_starter() {
	use nuzlocke_core::{BattleKind, Detail};
	use std::collections::BTreeSet;

	let games = bundled_games().unwrap();
	for id in ["ultra-sun", "ultra-moon"] {
		let game = &games[id];
		let royal = game.entry("battle-royal-story").unwrap();
		let base = royal.battle(None).unwrap();
		assert_eq!(base.kind, BattleKind::Participation);
		let Detail::Battle { starter_teams, .. } = &royal.detail else {
			unreachable!()
		};
		assert_eq!(
			starter_teams.keys().collect::<BTreeSet<_>>(),
			game.starter_families.keys().collect::<BTreeSet<_>>(),
		);
		for starter in starter_teams.keys() {
			let plan = royal.battle(Some(starter)).unwrap();
			assert!(base
				.team
				.iter()
				.all(|fixed| plan.team.iter().any(|mon| mon.species == fixed.species)));
			assert!(plan.team.iter().any(|mon| {
				mon.item.as_deref() == Some("Normalium Z")
					&& !base.team.iter().any(|fixed| fixed.species == mon.species)
			}));
			for mon in plan.team {
				assert!(game.pokemon(&mon.species).is_some());
				assert!(
					!mon.moves.is_empty()
						&& mon.moves.iter().all(|name| game.moves.contains_key(name))
				);
			}
		}
	}
}

#[test]
fn usum_lock_lineups_have_moves_and_calculator_species() {
	use nuzlocke_core::Detail;

	let games = bundled_games().unwrap();
	for version in ["ultra-sun", "ultra-moon"] {
		let game = &games[version];
		let calc = game.calc.as_ref().unwrap();
		for entry in game.entries() {
			let Detail::AreaLock { route, .. } = &entry.detail else {
				continue;
			};
			let verify_team = |name: &str, team: &[nuzlocke_core::Opponent]| {
				assert!(!team.is_empty(), "{version}/{}: {name}", entry.id);
				for mon in team {
					assert!(
						calc.species.contains_key(&mon.species),
						"{version}/{name}: {}",
						mon.species
					);
					assert!(!mon.moves.is_empty(), "{version}/{name}: {}", mon.species);
					assert!(
						mon.moves.iter().all(|name| game.moves.contains_key(name)),
						"{version}/{name}: {:?}",
						mon.moves
					);
				}
			};
			for (trainer, _) in route.entries() {
				verify_team(&trainer.name, &trainer.team);
			}
			for stop in route.stops() {
				for wild in stop.forced_wild {
					verify_team(&wild.name, &wild.team);
				}
			}
		}
	}
}

#[test]
fn alola_totem_auras_only_boost_battle_stats() {
	use nuzlocke_core::{BattleKind, Detail};
	let games = bundled_games().unwrap();
	for id in ["sun", "moon", "ultra-sun", "ultra-moon"] {
		let game = &games[id];
		for entry in game.entries() {
			if let Some(plan) = entry.battle(None)
				&& plan.kind == BattleKind::Totem
			{
				let aura = plan
					.team
					.iter()
					.find_map(|mon| mon.aura)
					.unwrap_or_else(|| panic!("{id}/{} is missing its aura", entry.id));
				let [hp, stats @ ..] = aura.stages();
				assert_eq!(hp, 0);
				assert!(stats.iter().any(|&stage| stage > 0));
				assert!(stats.iter().all(|stage| (0..=6).contains(stage)));
			}
		}
		if id.starts_with("ultra-") {
			let Detail::AreaLock { route, .. } = &game.entry("altar-necrozma").unwrap().detail
			else {
				panic!("{id} should have an Altar lock");
			};
			let nested = route
				.stops()
				.into_iter()
				.flat_map(|stop| stop.forced_wild)
				.find(|wild| wild.name == "Ultra Necrozma")
				.unwrap();
			let plan = game.entry("necrozma").unwrap().battle(None).unwrap();
			let standalone = plan
				.team
				.iter()
				.find(|mon| mon.species == nested.team[0].species)
				.unwrap();
			assert_eq!(
				standalone.aura.unwrap().stages(),
				nested.team[0].aura.unwrap().stages()
			);
		}
	}
}

#[test]
fn sinnoh_locks_follow_each_versions_story() {
	use nuzlocke_core::{BattleKind, Detail};

	let games = bundled_games().unwrap();
	for (version, route_204, required_eterna) in [
		("diamond", "dp-route-204-floaroma", 4),
		("pearl", "dp-route-204-floaroma", 4),
		("platinum", "pt-route-204-floaroma", 3),
	] {
		let game = &games[version];
		let route = |id| {
			let Detail::AreaLock { route, .. } = &game.entry(id).unwrap().detail else {
				panic!("Missing {version} area lock {id}");
			};
			route
		};
		let position = |id| game.entries().position(|entry| entry.id == id).unwrap();
		assert_eq!(
			route("gardenia-lock").required_trainer_count(),
			required_eterna
		);
		assert_eq!(route(route_204).required_trainer_count(), 0);
		assert_eq!(route(route_204).entries().count(), 6);
		assert!(position("mars-2") < position("route-216"));
		assert_eq!(
			game.containing_lock("mars"),
			Some("floaroma-town-valley-windworks-lock")
		);
		for entry in game.entries() {
			match &entry.detail {
				Detail::Battle {
					kind: BattleKind::Story,
					..
				} => {
					assert!(game.containing_lock(&entry.id).is_some(), "{}", entry.id);
				}
				Detail::Battle {
					kind: BattleKind::EliteFour | BattleKind::Champion,
					..
				} => {
					assert!(game.containing_lock(&entry.id).is_none(), "{}", entry.id);
				}
				_ => {}
			}
		}
		if version == "platinum" {
			assert!(position("fantina") < position("maylene"));
			assert!(position("barry-4") < position("crasher-wake"));
			assert_eq!(
				game.containing_lock("cyrus-3"),
				Some("oreburgh-city-spear-pillar-lock")
			);
		} else {
			assert!(position("crasher-wake") < position("barry-3"));
			assert!(position("maylene") < position("fantina"));
		}
	}
}

#[test]
fn hoenn_remake_locks_follow_the_main_story() {
	use nuzlocke_core::Detail;

	let games = bundled_games().unwrap();
	for (version, prefix, grunt, museum_lead, primal) in [
		(
			"omega-ruby",
			"or",
			"Team Magma Grunt",
			"Numel",
			"Primal Groudon",
		),
		(
			"alpha-sapphire",
			"as",
			"Team Aqua Grunt",
			"Carvanha",
			"Primal Kyogre",
		),
	] {
		let game = &games[version];
		let route = |id: &str| {
			let Detail::AreaLock { route, .. } = &game.entry(id).unwrap().detail else {
				panic!("Missing {version} area lock {id}");
			};
			route
		};
		let position = |id| game.entries().position(|entry| entry.id == id).unwrap();
		let devon_scope = format!("{prefix}-devon-scope");
		let cave = format!("{prefix}-cave-of-origin");
		assert!(position("rival") < position("route-102"));
		assert!(position(&devon_scope) < position("route-120"));
		assert!(position("route-120") < position("winona"));
		assert!(position(&cave) < position("wallace"));
		assert_eq!(game.containing_lock("rival-3"), Some("mauville-to-fortree"));
		assert_eq!(
			game.containing_lock("wally-2"),
			Some("ever-grande-to-league")
		);
		assert_eq!(route("norman-lock").required_trainer_count(), 3);
		assert_eq!(
			route(&format!("{prefix}-elite-four")).required_trainer_count(),
			5
		);
		assert_eq!(
			route(&cave).stops()[0].forced_wild[0].team[0].species,
			primal
		);
		let museum = route("oceanic-museum");
		let trainers: Vec<_> = museum.entries().map(|(trainer, _)| trainer).collect();
		assert_eq!(museum.required_trainer_count(), 2);
		assert_eq!(trainers[0].name, grunt);
		assert_eq!(trainers[0].team[0].species, museum_lead);
		assert!(trainers.iter().all(|trainer| trainer.sprite.is_some()));
		let fortree = route("mauville-to-fortree");
		assert!(fortree
			.stops()
			.iter()
			.any(|stop| { stop.name == "Southern Island" && stop.forced_heal.is_some() }));
	}
}

#[test]
fn traditional_game_catalogs_supply_encounters_and_level_caps() {
	use nuzlocke_core::Detail;

	let games = bundled_games().unwrap();
	assert_eq!(games.len(), 36);
	for game in games.values() {
		let run = Run::new(game);
		assert!(
			run.summary(game).unwrap().level_cap.is_some(),
			"{}",
			game.name
		);
		assert!(
			game.entries()
				.any(|entry| matches!(&entry.detail, Detail::Encounter {
			starter: true, suggestions, ..
		} if !suggestions.is_empty())),
			"{}",
			game.name
		);
		assert!(
			game.entries()
				.any(|entry| matches!(entry.detail, Detail::AreaLock { .. })),
			"{}",
			game.name
		);
	}

	for (id, first_cap) in [
		("red", 14),
		("yellow", 12),
		("black-2", 13),
		("heartgold", 13),
		("platinum", 14),
		("x", 12),
		("ultra-moon", 12),
		("lets-go-eevee", 12),
		("shield", 20),
		("scarlet", 15),
	] {
		assert_eq!(
			Run::new(&games[id]).summary(&games[id]).unwrap().level_cap,
			Some(first_cap),
			"{id}"
		);
	}
	assert!(games["sword"].entry("bea").is_some());
	assert!(games["sword"].entry("allister").is_none());
	assert!(games["shield"].entry("allister").is_some());
	assert!(games["scarlet"].entry("ai-sada").is_some());
	assert!(games["violet"].entry("ai-turo").is_some());

	for id in ["black-2", "white-2"] {
		let game = &games[id];
		for gym in [
			"cheren", "roxie", "burgh", "elesa", "clay", "skyla", "drayden", "marlon",
		] {
			assert!(game.entry(&format!("{gym}-lock")).is_some());
		}
		let Detail::AreaLock { route, .. } = &game.entry("drayden-lock").unwrap().detail else {
			panic!("Missing Opelucid Gym lock");
		};
		assert_eq!(route.required_trainer_count(), 3);
		assert_eq!(
			route.stops().iter().filter(|stop| stop.choose_one).count(),
			2
		);
		let Detail::AreaLock { route, .. } = &game
			.entry("floccesy-town-to-floccesy-town-route-20")
			.unwrap()
			.detail
		else {
			panic!("Missing Floccesy Ranch lock");
		};
		assert_eq!(
			route
				.entries()
				.filter(|(_, required)| *required)
				.map(|(trainer, _)| trainer.name.as_str())
				.collect::<Vec<_>>(),
			["Youngster Terrell", "Lass Isabel", "Hugh"]
		);
	}
	for id in ["firered", "leafgreen"] {
		let Detail::AreaLock { route, .. } = &games[id]
			.entry("pewter-city-to-route-4-route-3")
			.unwrap()
			.detail
		else {
			panic!("Missing Route 3 lock");
		};
		assert_eq!(route.required_trainer_count(), 3);
		let choice = route
			.stops()
			.into_iter()
			.find(|stop| stop.choose_one)
			.unwrap();
		assert_eq!(
			choice
				.trainers
				.iter()
				.map(|(trainer, _)| trainer.name.as_str())
				.collect::<Vec<_>>(),
			["Bug Catcher Greg", "Lass Sally"]
		);
	}
	for id in ["scarlet", "violet"] {
		for (entry, required) in [
			("katy-lock", 0),
			("iono-lock", 2),
			("kofu-lock", 1),
			("ryme-lock", 3),
			("tulip-lock", 2),
		] {
			let Detail::AreaLock { route, .. } = &games[id].entry(entry).unwrap().detail else {
				panic!("Missing {entry}");
			};
			assert_eq!(route.required_trainer_count(), required);
		}
	}
}

#[test]
fn emerald_and_original_unova_gym_locks_lead_to_their_gym_battles() {
	use nuzlocke_core::{BattleKind, Detail, LockScope};

	let games = bundled_games().unwrap();
	for game in [&games["emerald"], &games["black"], &games["white"]] {
		let entries: Vec<_> = game.entries().collect();
		let mut count = 0;
		for (lock, leader) in entries.iter().zip(entries.iter().skip(1)) {
			let Detail::Battle {
				kind: BattleKind::Gym,
				location,
				bag_items,
				..
			} = &leader.detail
			else {
				continue;
			};
			let Detail::AreaLock {
				scope: LockScope::Location { location: gym },
				route,
			} = &lock.detail
			else {
				panic!("{} is missing a lock in {}", leader.id, game.id);
			};
			assert_eq!(lock.id, format!("{}-lock", leader.id));
			assert_eq!(gym, location);
			assert_eq!(lock.label(), location.as_str());
			assert!(!bag_items.is_empty(), "{} is missing bag items", leader.id);
			assert!(route.entries().next().is_some());
			for (trainer, _) in route.entries() {
				assert!(trainer.sprite.is_some());
				for pokemon in &trainer.team {
					assert!(game.pokemon(&pokemon.species).is_some());
					assert!(pokemon.ability(&game.id).is_some());
					assert!(!pokemon.moves.is_empty());
					assert!(pokemon
						.moves
						.iter()
						.all(|name| game.moves.contains_key(name)));
				}
			}
			if leader.id == "norman" {
				let stops = route.stops();
				assert_eq!(stops.len(), 3);
				assert!(stops.iter().all(|stop| stop.choose_one));
				assert_eq!(route.required_trainer_count(), 3);
			}
			count += 1;
		}
		assert_eq!(count, 8, "{}", game.id);
	}
}

#[tokio::test]
async fn encounter_death_and_lock_persist_and_feed_the_overlay() {
	let root = env::temp_dir().join(format!("waypoint-test-{}", std::process::id()));
	let path = root.join("runs.toml");
	let app = test_app(path.clone());
	let run = "/api/runs/1";
	let (status, catalog) = call(&app, "/api/games/emerald", None).await;
	assert_eq!(status, StatusCode::OK);
	let game: Game = serde_json::from_value(catalog).unwrap();
	assert_eq!(game.pokemon("Mudkip").unwrap().types(), ["Water"]);
	assert_eq!(game.pokemon("Geodude").unwrap().types(), ["Rock", "Ground"]);
	let nuzlocke_core::Detail::Encounter { suggestions, .. } =
		&game.entry("route-101").unwrap().detail
	else {
		panic!("Route 101 is an encounter");
	};
	assert_eq!(suggestions, &["Wurmple", "Poochyena", "Zigzagoon"]);
	assert_eq!(game.pokemon_id("mudkip"), Some(258));
	assert_eq!(game.pokemon("mudkip").unwrap().types(), ["Water"]);
	assert!(game.pokemon("mudkip").unwrap().icon().is_some());
	let rock_tomb = &game.moves["Rock Tomb"];
	assert_eq!(rock_tomb.element, "Rock");
	assert_eq!(rock_tomb.power, Some(50));
	assert!(matches!(
		rock_tomb.category,
		nuzlocke_core::MoveCategory::Physical
	));
	for asset in [
		"/pokemon-icons-v6.png",
		"/badges-v2.png",
		"/trainer-portraits.png",
	] {
		let icons = app
			.clone()
			.oneshot(Request::get(asset).body(Body::empty()).unwrap())
			.await
			.unwrap();
		assert_eq!(icons.status(), StatusCode::OK);
		assert_eq!(icons.headers()[header::CONTENT_TYPE], "image/png");
		let image = to_bytes(icons.into_body(), 2_000_000).await.unwrap();
		assert!(image.starts_with(b"\x89PNG\r\n\x1a\n"));
	}
	let nuzlocke_core::Detail::AreaLock { route, .. } =
		&game.entry("petalburg-to-rustboro").unwrap().detail
	else {
		panic!("Petalburg to Rustboro is an area lock");
	};
	let woods: Vec<_> = route.entries().collect();
	let cindy = woods
		.iter()
		.find(|(trainer, _)| trainer.name == "Lady Cindy")
		.unwrap()
		.0;
	assert_eq!(cindy.bag_items[0].name, "Full Restore");
	assert_eq!(cindy.bag_items[0].count.get(), 1);
	assert_eq!(
		(woods[3].0.name.as_str(), woods[3].1),
		("Bug Catcher Lyle", false)
	);
	assert_eq!(
		(woods[4].0.name.as_str(), woods[4].1),
		("Team Aqua Grunt", true)
	);
	assert_eq!(woods[4].0.team[0].moves, ["Tackle", "Howl", "Sand Attack"]);
	assert_eq!(
		(woods[5].0.name.as_str(), woods[5].1),
		("Bug Catcher James", false)
	);
	let setup = [
		json!({"revision": 0, "action": "catch", "id": "starter", "method": "starter",
            "pokemon": {"species": "Mudkip", "nickname": "Marsh"}}),
		json!({"revision": 1, "action": "catch", "id": "route-101", "method": "gift",
            "pokemon": {"species": "Zigzagoon"}}),
		json!({"revision": 2, "action": "death", "id": "starter", "cause": "Aqua Grunt"}),
		json!({"revision": 3, "action": "set_lock", "id": "petalburg-to-rustboro", "status": "active"}),
	];
	for update in setup {
		assert_eq!(call(&app, run, Some(update)).await.0, StatusCode::OK);
	}

	let stale = json!({"revision": 2, "action": "defeat", "id": "roxanne"});
	assert_eq!(call(&app, run, Some(stale)).await.0, StatusCode::CONFLICT);
	let replacement = json!({"revision": 4, "action": "catch", "id": "starter", "method": "starter",
        "pokemon": {"species": "Treecko"}});
	assert_eq!(
		call(&app, run, Some(replacement)).await.0,
		StatusCode::BAD_REQUEST
	);

	drop(app);
	let saved = fs::read_to_string(&path)
		.unwrap()
		.replace(
			"[runs.1]\n",
			"[runs.1]\ntitle = \"Legacy custom run name\"\n",
		)
		.replace("[runs.1.view_options]", "[runs.1.rules]")
		.replace("show_area_locks = true", "area_locks = true")
		.replace("show_team_caps = false", "team_size = true");
	fs::write(&path, saved).unwrap();
	let app = test_app(path);
	let (status, overview) = call(&app, "/api/runs/1/overview", None).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(overview["summary"]["level_cap"], 15);
	assert_eq!(overview["summary"]["living"], 1);
	assert_eq!(overview["summary"]["death_count"], 1);
	assert_eq!(
		overview["summary"]["recent_deaths"][0]["pokemon"]["nickname"],
		"Marsh"
	);
	assert_eq!(
		overview["active_lock_name"],
		"Petalburg City Pokémon Center → Rustboro City Pokémon Center"
	);
	assert_eq!(overview["next_battle_name"], "Roxanne");
	assert!(overview.get("run").is_none());
	assert_eq!(overview["game"], "Pokémon Emerald");
	assert!(overview.get("title").is_none());

	let (status, snapshot) = call(
		&app,
		run,
		Some(json!({
			"revision": 4, "action": "toggle_view_option", "option": "area_locks"
		})),
	)
	.await;
	assert_eq!(status, StatusCode::OK);
	assert!(snapshot["run"].get("title").is_none());
	let restored: Run = serde_json::from_value(snapshot["run"].clone()).unwrap();
	assert_eq!(
		restored
			.duplicate_species(&game, "")
			.into_iter()
			.collect::<Vec<_>>(),
		[258, 259, 260, 263, 264]
	);
	assert_eq!(
		restored
			.duplicate_species(&game, "starter")
			.into_iter()
			.collect::<Vec<_>>(),
		[263, 264]
	);
	assert_eq!(
		snapshot["run"]["view_options"],
		json!({"show_area_locks": false, "show_team_caps": true, "show_trainer_teams": false})
	);
	assert_eq!(snapshot["run"]["locks"]["petalburg-to-rustboro"], "active");
	let (_, overview) = call(&app, "/api/runs/1/overview", None).await;
	assert!(overview["active_lock_name"].is_null());

	let (status, new_run) = call(&app, "/api/runs", Some(json!({"game_id": "emerald"}))).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(new_run["id"], 2);
	assert_eq!(
		new_run["run"]["view_options"],
		json!({"show_area_locks": true, "show_team_caps": false, "show_trainer_teams": false})
	);
	let (_, runs) = call(&app, "/api/runs", None).await;
	assert_eq!(
		runs,
		json!([{"id": 1, "game_id": "emerald"}, {"id": 2, "game_id": "emerald"}])
	);
	fs::remove_dir_all(root).unwrap();
}

#[test]
fn cap_checks_all_eligible_milestones_and_stops_when_the_league_is_challenged() {
	let game = Game::from_toml(include_str!("../../data/games/emerald.toml")).unwrap();
	let mut run = Run::new(&game);
	run.apply(
		&game,
		Action::Defeat {
			id: "brawly".into(),
		},
	)
	.unwrap();
	assert_eq!(run.summary(&game).unwrap().level_cap, Some(15));
	run.apply(
		&game,
		Action::Defeat {
			id: "roxanne".into(),
		},
	)
	.unwrap();
	assert_eq!(run.summary(&game).unwrap().level_cap, Some(24));
	for id in [
		"wally-mauville",
		"wattson",
		"flannery",
		"norman",
		"winona",
		"tate-liza",
		"juan",
	] {
		run.apply(&game, Action::Defeat { id: id.into() }).unwrap();
	}
	let league = run.summary(&game).unwrap();
	assert_eq!(league.level_cap, Some(55));
	assert_eq!(league.cap_source.as_deref(), Some("Drake"));
	assert_eq!(league.next_battle.as_deref(), Some("sidney"));
	run.apply(&game, Action::StartLeague).unwrap();
	assert_eq!(run.summary(&game).unwrap().level_cap, None);
}

#[test]
fn correcting_an_encounter_preserves_trades_and_updates_the_death_count() {
	use nuzlocke_core::{Encounter, EncounterState, Method, Pokemon};

	let game = Game::from_toml(include_str!("../../data/games/emerald.toml")).unwrap();
	let mut run = Run::new(&game);
	let id = "route-101";
	let pokemon = |species: &str| Pokemon {
		species: species.into(),
		nickname: String::new(),
	};
	let edit = |pokemon: Option<Pokemon>, state| Action::EditEncounter {
		id: id.into(),
		pokemon,
		method: Method::Wild,
		state,
	};

	run.apply(&game, edit(None, EncounterState::Missed))
		.unwrap();
	run.apply(
		&game,
		edit(Some(pokemon("Zigzagoon")), EncounterState::Alive),
	)
	.unwrap();
	run.apply(
		&game,
		Action::Trade {
			id: id.into(),
			pokemon: pokemon("Seedot"),
		},
	)
	.unwrap();
	run.apply(
		&game,
		edit(Some(pokemon("Seedot")), EncounterState::Fainted),
	)
	.unwrap();
	run.apply(
		&game,
		Action::Death {
			id: id.into(),
			cause: "Optional note".into(),
		},
	)
	.unwrap();
	run.apply(
		&game,
		edit(
			Some(Pokemon {
				nickname: "Oak".into(),
				..pokemon("Seedot")
			}),
			EncounterState::Fainted,
		),
	)
	.unwrap();
	let Encounter::Dead {
		caught,
		cause,
		sequence,
	} = &run.encounters[id]
	else {
		panic!("Expected a faint")
	};
	assert_eq!(caught.original.species, "Zigzagoon");
	assert_eq!(caught.current().nickname, "Oak");
	assert_eq!(cause, "Optional note");
	assert_eq!(*sequence, 4);
	assert_eq!(run.summary(&game).unwrap().death_count, 1);

	run.apply(&game, Action::RestoreEncounter { id: id.into() })
		.unwrap();
	let summary = run.summary(&game).unwrap();
	assert_eq!(summary.living, 1);
	assert_eq!(summary.death_count, 0);
	run.apply(&game, edit(None, EncounterState::Open)).unwrap();
	assert!(!run.encounters.contains_key(id));
}

#[test]
fn evolution_preserves_the_catch_and_can_be_undone_after_reload() {
	use nuzlocke_core::sync::Change;
	use nuzlocke_core::{Encounter, Method, Pokemon};

	let game = Game::from_toml(include_str!("../../data/games/emerald.toml")).unwrap();
	let mut run = Run::new(&game);
	let id = "starter";
	run.apply(
		&game,
		Action::Catch {
			id: id.into(),
			pokemon: Pokemon {
				species: "Mudkip".into(),
				nickname: "Marsh".into(),
			},
			method: Method::Starter,
		},
	)
	.unwrap();
	let evolve = |species: &str| Action::Evolve {
		id: id.into(),
		species: species.into(),
	};
	assert!(run.apply(&game, evolve("Swampert")).is_err());
	let change = Change::Update {
		action: evolve("Marshtomp"),
	};
	assert_eq!(change.target(), "encounter:starter");
	let before = change.value(Some(&run));
	let mut evolved = change.apply(&game, Some(run)).unwrap().unwrap();
	assert_ne!(change.value(Some(&evolved)), before);
	assert_eq!(evolved.starter(&game), Some("Mudkip"));
	evolved = toml::from_str(&toml::to_string(&evolved).unwrap()).unwrap();
	let Encounter::Caught { caught } = &evolved.encounters[id] else {
		panic!("Expected the starter to remain alive");
	};
	assert_eq!(caught.original.species, "Mudkip");
	assert_eq!(caught.current().species, "Marshtomp");
	assert_eq!(caught.current().nickname, "Marsh");
	assert!(caught.trades.is_empty());
	assert!(evolved.duplicate_species(&game, "route-101").contains(&260));
	evolved
		.apply(&game, Action::UndoEvolution { id: id.into() })
		.unwrap();
	assert!(evolved
		.apply(&game, Action::UndoEvolution { id: id.into() })
		.is_err());
	evolved
		.apply(
			&game,
			Action::Death {
				id: id.into(),
				cause: String::new(),
			},
		)
		.unwrap();
	assert!(evolved.apply(&game, evolve("Marshtomp")).is_err());
}

#[test]
fn evolution_choices_use_the_games_species_and_regional_forms() {
	let games = bundled_games().unwrap();
	for (id, from, to) in [
		("red", "eevee", &["Vaporeon", "Jolteon", "Flareon"][..]),
		("white", "Oshawott", &["Dewott"]),
		("moon", "Pikachu", &["Alolan Raichu"]),
		("sword", "Koffing", &["Galarian Weezing"]),
		("scarlet", "Scyther", &["Scizor"]),
	] {
		assert_eq!(games[id].evolution_options(from), to, "{id}/{from}");
	}
}

#[test]
fn reopening_a_milestone_restores_its_effect_on_the_run() {
	use nuzlocke_core::LockStatus;

	let game = Game::from_toml(include_str!("../../data/games/emerald.toml")).unwrap();
	let mut run = Run::new(&game);
	run.apply(
		&game,
		Action::Defeat {
			id: "roxanne".into(),
		},
	)
	.unwrap();
	assert_eq!(run.summary(&game).unwrap().level_cap, Some(19));
	run.apply(
		&game,
		Action::ReopenBattle {
			id: "roxanne".into(),
		},
	)
	.unwrap();
	assert_eq!(run.summary(&game).unwrap().level_cap, Some(15));

	let lock = "oldale-route-103";
	run.apply(
		&game,
		Action::SetLock {
			id: lock.into(),
			status: LockStatus::Cleared,
		},
	)
	.unwrap();
	run.apply(&game, Action::ReopenLock { id: lock.into() })
		.unwrap();
	assert_eq!(run.summary(&game).unwrap().next_lock.as_deref(), Some(lock));
}

#[tokio::test]
async fn black_and_white_runs_use_their_own_encounters_teams_and_locks() {
	use nuzlocke_core::Detail;

	let root = env::temp_dir().join(format!("waypoint-unova-test-{}", std::process::id()));
	let app = test_app(root.join("runs.toml"));
	let (status, listing) = call(&app, "/api/games", None).await;
	assert_eq!(status, StatusCode::OK);
	for (
		index,
		(version, starter, leader, monkey, dragon_leader, n_dragon, exclusive, other, city),
	) in [
		(
			"black",
			"Snivy",
			"Chili",
			"Pansear",
			"Drayden",
			"Zekrom",
			"Cottonee",
			"Petilil",
			"Black City",
		),
		(
			"white",
			"Oshawott",
			"Cilan",
			"Pansage",
			"Iris",
			"Reshiram",
			"Petilil",
			"Cottonee",
			"White Forest",
		),
	]
	.into_iter()
	.enumerate()
	{
		assert!(listing
			.as_array()
			.unwrap()
			.iter()
			.any(|game| game["id"] == version));
		let (status, catalog) = call(&app, &format!("/api/games/{version}"), None).await;
		assert_eq!(status, StatusCode::OK);
		let game: Game = serde_json::from_value(catalog).unwrap();
		let Detail::Encounter { suggestions, .. } = &game.entry("pinwheel-forest").unwrap().detail
		else {
			panic!("Expected a Pinwheel Forest encounter");
		};
		assert!(suggestions.contains(&exclusive.to_string()));
		assert!(!suggestions.contains(&other.to_string()));
		assert_eq!(game.entry("opelucid-gym").unwrap().name, dragon_leader);
		assert_eq!(
			game.entry("n-castle").unwrap().battle(None).unwrap().team[0].species,
			n_dragon
		);
		let Detail::AreaLock { route, .. } = &game.entry("driftveil-to-mistralton").unwrap().detail
		else {
			panic!("Expected the Driftveil to Mistralton area lock");
		};
		assert!(route
			.entries()
			.all(|(trainer, _)| trainer.battle.as_deref() != Some("bianca-driftveil")));
		assert_eq!(game.containing_lock("bianca-driftveil"), None);
		let mut journey = Run::new(&game);
		journey
			.apply(&game, Action::Defeat { id: "clay".into() })
			.unwrap();
		assert_eq!(
			journey.next_milestone(&game).unwrap().id,
			"bianca-driftveil"
		);
		journey
			.apply(
				&game,
				Action::Defeat {
					id: "bianca-driftveil".into(),
				},
			)
			.unwrap();
		assert_eq!(
			journey.next_milestone(&game).unwrap().id,
			"driftveil-to-mistralton"
		);
		journey.view_options.show_area_locks = false;
		assert_ne!(
			journey.next_milestone(&game).unwrap().id,
			"driftveil-to-mistralton"
		);
		for starter in ["Snivy", "Tepig", "Oshawott"] {
			let battle = game
				.entry("bianca-driftveil")
				.unwrap()
				.battle(Some(starter))
				.unwrap();
			assert!(!battle.team.is_empty());
		}
		let Detail::AreaLock { route, .. } =
			&game.entry("mistralton-celestial-tower").unwrap().detail
		else {
			panic!("Expected the Celestial Tower area lock");
		};
		let (elmer, _) = route
			.entries()
			.find(|(trainer, _)| trainer.name == "Ace Trainer Elmer")
			.unwrap();
		let abilities = elmer
			.team
			.iter()
			.map(|mon| mon.ability.as_deref().unwrap())
			.collect::<Vec<_>>();
		let expected = if version == "black" {
			["Unburden", "Klutz", "Keen Eye"]
		} else {
			["Limber", "Unaware", "Illuminate"]
		};
		assert_eq!(abilities, expected);
		assert!(game
			.entry("undella-to-eastern-city")
			.unwrap()
			.label()
			.ends_with(&format!("{city} Pokémon Center")));
		assert_eq!(game.moves["Incinerate"].power, Some(30));

		let (status, snapshot) = call(&app, "/api/runs", Some(json!({"game_id": version}))).await;
		assert_eq!(status, StatusCode::OK);
		assert_eq!(snapshot["run"]["game_id"], version);
		assert_eq!(snapshot["summary"]["level_cap"], 14);
		assert_eq!(snapshot["summary"]["total_badges"], 8);
		assert_eq!(snapshot["summary"]["next_lock"], "accumula-to-striaton");
		let run_path = format!("/api/runs/{}", index + 2);
		let (status, snapshot) = call(
			&app,
			&run_path,
			Some(json!({
				"revision": 0, "action": "edit_encounter", "id": "starter", "method": "starter",
				"state": "alive", "pokemon": {"species": starter}
			})),
		)
		.await;
		assert_eq!(status, StatusCode::OK);
		assert_eq!(snapshot["summary"]["cap_source"], leader);
		let run: Run = serde_json::from_value(snapshot["run"].clone()).unwrap();
		let gym = game
			.entry("striaton-gym")
			.unwrap()
			.battle(run.starter(&game))
			.unwrap();
		assert_eq!(gym.team[1].species, monkey);
		assert_eq!(gym.bag_items[0].name, "Potion");
		assert_eq!(gym.bag_items[0].count.get(), 1);
		assert_eq!(gym.team[0].ability(version), Some("Pickup"));
		assert!(game.entry("league-to-nuvema").is_none());
		assert!(game.containing_lock("n-castle").is_none());
		assert!(game.containing_lock("ghetsis").is_none());
		let entries: Vec<_> = game.entries().map(|entry| entry.id.as_str()).collect();
		let order = |id| entries.iter().position(|key| *key == id).unwrap();
		assert!(order("marshal") < order("n-castle"));
		assert!(order("n-castle") < order("ghetsis"));
		assert!(order("dreamyard") < order("striaton-gym"));
		assert!(order("striaton-gym") < order("striaton-dreamyard"));
		let Detail::AreaLock { route, .. } = &game.entry("nacrene-to-castelia").unwrap().detail
		else {
			panic!("Expected a Nacrene to Castelia lock");
		};
		assert_eq!(
			route
				.stops()
				.iter()
				.map(|stop| stop.name)
				.collect::<Vec<_>>(),
			["Pinwheel Forest", "Skyarrow Bridge"]
		);
		assert!(route.stops()[1].trainers.is_empty());

		let (status, snapshot) = call(
			&app,
			&run_path,
			Some(json!({
				"revision": 1, "action": "set_lock", "id": "striaton-dreamyard", "status": "waiting_for_story"
			})),
		)
		.await;
		assert_eq!(status, StatusCode::OK);
		assert!(snapshot["run"]["locks"].get("striaton-dreamyard").is_none());
		let (_, pending_overlay) = call(&app, &format!("{run_path}/overview"), None).await;
		assert!(pending_overlay["active_lock_name"].is_null());

		let (status, _) = call(
			&app,
			&run_path,
			Some(json!({
				"revision": 2, "action": "set_lock", "id": "striaton-to-nacrene", "status": "active"
			})),
		)
		.await;
		assert_eq!(status, StatusCode::OK);
		let (_, overlay) = call(&app, &format!("{run_path}/overview"), None).await;
		assert_eq!(
			overlay["active_lock_name"],
			"Striaton City Pokémon Center → Nacrene City Pokémon Center"
		);
		let (status, snapshot) = call(
			&app,
			&run_path,
			Some(json!({"revision": 3, "action": "defeat", "id": "striaton-gym"})),
		)
		.await;
		assert_eq!(status, StatusCode::OK);
		assert!(snapshot["run"]["locks"].get("striaton-dreamyard").is_none());
		let (status, snapshot) = call(
			&app,
			&run_path,
			Some(json!({
				"revision": 4, "action": "set_lock", "id": "striaton-dreamyard", "status": "active"
			})),
		)
		.await;
		assert_eq!(status, StatusCode::OK);
		assert_eq!(snapshot["run"]["locks"]["striaton-dreamyard"], "active");
	}
	fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn paired_devices_merge_retry_and_resolve_offline_edits() {
	use nuzlocke_core::sync::{Change, Edit};

	let path = env::temp_dir().join(format!("waypoint-pairing-test-{}.toml", std::process::id()));
	let games = bundled_games().unwrap();
	let store = Store::open(path.clone(), Run::new(&games["emerald"])).unwrap();
	let recovery_key = sync::enable(&store).unwrap().unwrap();
	let app = router(App {
		games,
		store,
		browser: axum::body::Bytes::new(),
		overlay_key: Some("read-only-test-key".into()),
	});

	assert_eq!(
		call(&app, "/api/runs", None).await.0,
		StatusCode::UNAUTHORIZED
	);
	assert_eq!(
		call(&app, "/api/runs/1/overview?key=read-only-test-key", None)
			.await
			.0,
		StatusCode::OK
	);
	let (status, computer) = call(
		&app,
		"/api/devices/pair",
		Some(json!({
			"code": recovery_key, "label": "Computer"
		})),
	)
	.await;
	assert_eq!(status, StatusCode::OK);
	let computer = computer["token"].as_str().unwrap();
	let (status, invitation) = call_device(
		&app,
		"/api/devices/invite",
		&json!({
			"origin": "https://waypoint.example"
		}),
		Some(computer),
	)
	.await;
	assert_eq!(status, StatusCode::OK);
	let code = invitation["link"]
		.as_str()
		.unwrap()
		.split_once("#pair=")
		.unwrap()
		.1;
	let (status, phone) = call(
		&app,
		"/api/devices/pair",
		Some(json!({
			"code": code, "label": "Phone"
		})),
	)
	.await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(
		call(
			&app,
			"/api/devices/pair",
			Some(json!({
				"code": code, "label": "Duplicate"
			}))
		)
		.await
		.0,
		StatusCode::BAD_REQUEST
	);
	let phone_id = phone["device"]["id"].as_str().unwrap();
	let phone = phone["token"].as_str().unwrap();

	let catch = |id: u32, area: &str, species: &str| {
		let pokemon = nuzlocke_core::Pokemon {
			species: species.into(),
			nickname: String::new(),
		};
		Edit {
			id: format!("{id:032x}"),
			run_id: 1,
			before: json!({"encounter": null}),
			after: json!({
				"encounter": {"status": "caught", "caught": {"original": pokemon, "method": "wild"}}
			}),
			change: Change::Update {
				action: Action::EditEncounter {
					id: area.into(),
					pokemon: Some(pokemon),
					method: nuzlocke_core::Method::Wild,
					state: nuzlocke_core::EncounterState::Alive,
				},
			},
		}
	};
	let first = catch(1, "route-102", "Poochyena");
	let (_, result) = call_device(
		&app,
		"/api/sync",
		&json!({"edits": [&first]}),
		Some(computer),
	)
	.await;
	assert_eq!(result["cursor"], 1);
	let (_, retried) = call_device(
		&app,
		"/api/sync",
		&json!({
			"cursor": result["cursor"], "edits": [&first]
		}),
		Some(computer),
	)
	.await;
	assert_eq!(retried["cursor"], 1);
	assert_eq!(retried["applied"], json!([first.id]));
	assert!(retried.get("runs").is_none());

	let mut competing = catch(2, "route-102", "Lotad");
	let disjoint = catch(3, "route-103", "Wingull");
	let (_, result) = call_device(
		&app,
		"/api/sync",
		&json!({
			"cursor": 0, "edits": [&competing, &disjoint]
		}),
		Some(phone),
	)
	.await;
	assert_eq!(result["cursor"], 2);
	assert_eq!(result["conflicts"][0]["id"], competing.id);
	assert_eq!(result["applied"], json!([disjoint.id]));
	assert_eq!(
		result["runs"]["1"]["encounters"]["route-103"]["caught"]["original"]["species"],
		"Wingull"
	);
	competing.before = result["conflicts"][0]["remote"].clone();
	let created = Edit {
		id: format!("{:032x}", 4),
		run_id: sync::CLIENT_IDS_START,
		before: Value::Null,
		after: json!("white"),
		change: Change::Create {
			game_id: "white".into(),
			view_options: Default::default(),
		},
	};
	let deleted = Edit {
		id: format!("{:032x}", 5),
		run_id: created.run_id,
		before: json!(0),
		after: Value::Null,
		change: Change::Delete,
	};
	let (_, result) = call_device(
		&app,
		"/api/sync",
		&json!({
			"cursor": 2, "edits": [&competing, &created, &deleted]
		}),
		Some(phone),
	)
	.await;
	assert_eq!(result["cursor"], 5);
	assert_eq!(result["runs"].as_object().unwrap().len(), 1);
	assert_eq!(
		result["runs"]["1"]["encounters"]["route-102"]["caught"]["original"]["species"],
		"Lotad"
	);
	drop(app);

	let games = bundled_games().unwrap();
	let store = Store::open(path.clone(), Run::new(&games["emerald"])).unwrap();
	let app = router(App {
		games,
		store,
		browser: axum::body::Bytes::new(),
		overlay_key: None,
	});
	let (_, result) = call_device(
		&app,
		"/api/sync",
		&json!({
			"edits": [&first, &created, &deleted]
		}),
		Some(computer),
	)
	.await;
	assert_eq!(result["cursor"], 5);
	assert_eq!(result["runs"].as_object().unwrap().len(), 1);
	assert_eq!(result["applied"].as_array().unwrap().len(), 3);
	assert_eq!(
		call_device(
			&app,
			&format!("/api/devices/{phone_id}/unlink"),
			&json!({}),
			Some(computer)
		)
		.await
		.0,
		StatusCode::OK
	);
	assert_eq!(
		call_device(&app, "/api/sync", &json!({"edits": []}), Some(phone))
			.await
			.0,
		StatusCode::UNAUTHORIZED
	);
	fs::remove_file(path).unwrap();
}

async fn call_device(
	app: &Router,
	path: &str,
	body: &Value,
	token: Option<&str>,
) -> (StatusCode, Value) {
	let mut request = Request::post(path).header(header::CONTENT_TYPE, "application/json");
	if let Some(token) = token {
		request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
	}
	let response = app
		.clone()
		.oneshot(request.body(Body::from(body.to_string())).unwrap())
		.await
		.unwrap();
	let status = response.status();
	let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
	(status, serde_json::from_slice(&bytes).unwrap())
}
