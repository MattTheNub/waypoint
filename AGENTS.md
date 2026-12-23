## Project shape

- Waypoint is a Rust workspace: `core` owns catalog types, run actions, rules, save parsing, damage calculation, and sync semantics; `browser` is the Rust/WebAssembly client; `web` serves catalogs, runs, static assets, pairing, and the overlay. Keep behavior that both client and server need in `core`.
- Game data is TOML. Bundled versions are in `data/games/`; learnsets in `data/learnsets/` come from `data/generate_learnsets.py`. Update the generator when changing generated learnset data. Preserve distinct species such as Nidoran♀ and Nidoran♂. Save locations and HGSS calculator data have their own TOML files.
- The Black/White catalogs are the model for game data structure and detail. Validate every bundled game against the same data relationships.
- Complete area lock coverage for every supported game. Walk the actual story and optional trainer paths, including applicable postgame paths, and account for every route, cave, Gym, trial, and story gauntlet where the Area Lock rule applies. Do not leave gaps between healing points or use a passing test or a lock count as evidence that coverage is complete. Verify each endpoint is a real healing point, and check trainer order and whether each battle is required or optional against the game.
- Source trainer teams from the correct game and version. Verify species, levels, moves, items, abilities, natures, IVs, EVs, and final stats against ROM data or reliable game-specific references wherever those fields are available. Cross-check final stats against base stats, level, nature, IVs, and EVs. Resolve conflicting sources before shipping data. Never fill an unknown field with a guessed value, a later generation's value, or a calculator default presented as fact; keep unverified values explicitly unknown and do not call the catalog complete.
- The browser is Rust, not a JavaScript application. Small JavaScript modules provide browser APIs such as IndexedDB, file handles, service workers, and the WebAssembly bridge.
- ROM backups, local saves, downloaded audits, and private deployment details are local reference material. Do not commit them or put server addresses, keys, or personal save data in documentation.

## Nuzlocke rules context

- The baseline run is continuous: no resetting to an earlier save, RNG manipulation, or deliberate glitch abuse. The first eligible non-duplicate encounter or a gift may be taken in each in-game met location. Starters and in-game trades have exceptions. A fainted Pokémon is dead, and losing all usable party Pokémon loses the run.
- Battle rules prohibit bag items other than Poké Balls during valid encounters, require Set mode or declining free switches, and cap party levels at the next undefeated Gym leader or other applicable boss. The Elite Four cap uses its highest-level member and stops applying once the challenge begins. Overleveled and dead Pokémon cannot fight; narrow progression-only HM exceptions exist.
- Some rules are optional or game-specific. Team Size limits the party used for major battles to the opponent's team size. Area Lock prevents leaving, free healing, and replacing party members after the first trainer is challenged until the defined goal is reached; its endpoints are healing points rather than route names. Gym and Alola trial locks have their own endpoints. Do not apply optional clauses or version-specific exceptions to every run.
- The rules also cover banned high-stat Pokémon, non-battle shiny catches, limited grinding cheats, held-item limits, and contingencies for accidental violations or game crashes. Model only rules that the selected game and run actually use; keep tracker actions correctable when the player needs to resolve an exception.

## Product behavior to preserve

- Keep the dark UI minimal, flat, and quick to use. Put Pokémon, trainer, item, move type, and badge imagery where it helps recognition; avoid decorative icons and excessive borders. Keep the level cap, badges, caught, and deaths visible in the header. Make narrow layouts readable without awkward route arrows or shifting controls.
- Do not convey state through color alone. Pair state colors with visible text, symbols, or shape changes; run-setting toggles must show whether they are on or off without relying on text color.
- Keep user-facing copy concise. Do not add helper text that restates a heading, label, control, or visible empty state. For example, avoid a game-name subtitle under Box or Planner when the run header already names the game, “No living Pokémon recorded” under “Living Pokémon,” and “Link this device to the runs from your other device” under “Link this device.” Keep text that explains a non-obvious consequence or constraint, such as a pairing link's expiry or what deleting a run removes.
- Tracker and Planner use the same story sequence. Encounters are editable in place, without a permanent confirmation step. Provide undo or a clear correction path for catches, faints, wins, and locks. **Jump to next** means the next battle or area lock, not the next encounter.
- Area locks use named game locations as endpoints; Gym locks use the Gym's name. Include story gauntlets as locks when the rules call for them, with required and optional trainers in actual order. Keep trainers individually collapsible, with compact team icons when enabled. Show forced heals inside expanded locks. Do not treat the Elite Four as an area lock.
- An isolated optional trainer in a side area does not establish an area lock. Check how that area is actually reached before assigning healing endpoints; a trainer list alone is not evidence of a lock.
- Start a route lock at the first trainer challenge after leaving town. A town battle before departure has its own win control.
- Mark a double battle as required if the only way to skip it is to have one usable Pokémon in the party.
- `warning_before = "No party change"` belongs on the second or later battle in a continuous sequence with no opportunity to open the party menu. An area lock alone does not justify this warning. Do not substitute a no-boxing rule. Place the warning in the same quiet visual style as Forced heal.
- A lock can remain Pending before story actions are available. The user starts and clears it; do not encode one-off route assumptions as universal rules. Wins inside locks are recorded on the lock. Standalone story battles and Gym battles have their own win controls.
- The HGSS Kanto sequence is a per-run display/progression toggle affecting badges and caps. The **Show area locks**, **Show team caps**, and **Show trainer teams** options are per-run view controls, not creation-time rules.
- Save import is reviewed by the user. It may propose captures, evolutions, nicknames, and badges, but manual tracker changes stay protected. Do not show a review when there are no proposed changes. File-change detection can offer **Check save**; it must not import or apply changes in the background. Imported calculator sets and the comparison baseline belong to the run.
- Direct emulator or live game-state integration is future work. Keep the shared Rust model suitable for it without treating current save-file review as background live sync.

## Completing changes

- Implement requested features in full by default. If any part would be omitted or left incomplete, account for every gap and get the user's agreement before proceeding with a reduced scope. Documenting gaps does not substitute for completing the feature or getting that agreement.
- Sign every commit and verify its signature before pushing. Never create or push an unsigned commit.

## Verification

- Do not hardcode assertions about mutable data, including record counts, ordering, or incidental values. Validate documented invariants and relationships instead. Use logging for observational properties and reserve exact-value assertions for fixed specifications and test fixtures.
- Run `cargo test`, build `waypoint-browser` for `wasm32-unknown-unknown`, and run `node browser/tests/wasm-smoke.mjs` for relevant browser or shared-core changes. For data changes, inspect the affected game catalog and validate relationships rather than snapshotting mutable counts.
- If a user-visible change is intended for the existing hosted Waypoint, follow the active session's deployment authorization and verify the live result. Keep deployment coordinates and credentials outside this repository.
