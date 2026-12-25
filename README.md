# Waypoint

Waypoint is an installable Nuzlocke tracker built primarily in Rust. A shared rules library powers the Rust web server and the Rust browser client compiled to WebAssembly. Game catalogs, learnsets, and supporting data are TOML. The app is designed around the [Nuzlocke rules](https://mattthenub.dev/nuzlocke) used by this project; it helps track the run without pretending to enforce every in-game condition automatically.

## Run locally

From the repository root, with a current stable Rust toolchain:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release -p waypoint-browser --target wasm32-unknown-unknown
cargo run -p waypoint
```

Open `http://127.0.0.1:3000`. The first launch creates an empty Emerald run. **New run** offers the bundled traditional main-series games through Scarlet and Violet, including remakes and Let's Go. Catalog detail varies by game.

The server saves runs to `state/runs.toml` by default. Use one server per state file. `WAYPOINT_STATE` changes that path, `WAYPOINT_ADDRESS` changes the bind address, `WAYPOINT_WASM` selects a browser build, and `WAYPOINT_GAMES` loads additional TOML catalogs from a directory. Keep save files, ROM backups, private server details, and recovery keys outside the repository.

## Runs and views

- **Tracker** keeps encounters, area locks, Gym leaders, story battles, trials, and other milestones in story order. Type or choose a Pokémon in an encounter row; catches, misses, faints, evolutions, battle wins, and lock states can be corrected or undone. **Jump to next** skips to the next battle or area lock. Level cap, badges, caught, and deaths stay visible in the header.
- **Box** is a compact overview of living and fainted Pokémon. Editing is available on request rather than through controls on every card.
- **Planner** expands entries from the same progression to show ordered required and optional trainers, teams, moves, items, forced heals, and battle details. Trainer rows and optional groups are individually collapsible. Area locks show their endpoint route and can move from Pending to Active to Cleared.
- **Pokédex** shows species details, learnsets, and move compatibility with living Pokémon in your box. Level-up moves above the current cap are dimmed. Egg and event moves are hidden from obtainable move listings; tutor moves remain visible.
- **Damage calculator** is available where calculator data is bundled, including Emerald, HeartGold, SoulSilver, Black, White, Ultra Sun, and Ultra Moon. It uses imported or tracked sets, temporary set and move edits, stat stages, a configurable level override, and the Pokémon Showdown damage engine for each game's generation. Ultra Sun and Ultra Moon include preset Totem auras and damage rolls for individual hits when they differ. Open the calculator from a battle or the planner.
- **Stream overlay** is at `/overlay/<run-id>` for an OBS browser source. It shows the latest server-synced run state.

The per-run **Show area locks**, **Show team caps**, and **Show trainer teams** controls affect the tracker and planner presentation. HeartGold and SoulSilver also have an **Include Kanto** control for progression, badge display, and level caps. Area locks cover the main campaign. Postgame paths, including HGSS Kanto and Black/White Eastern Unova, and the Elite Four do not have area locks.

## Save import

The pinned **Import save** control accepts battery saves (`.sav` and supported DeSmuME `.dsv` files) for Emerald, HeartGold, SoulSilver, Black, and White. HGSS import reads party and boxes and both Johto and Kanto badges. A review lets you select proposed new catches, trades, evolutions, nicknames, and badges, or import calculator sets only. A file with no new proposals does not open an empty review.

Record an egg under the encounter location where it hatched and select **Hatched**. Save import detects hatched Pokémon from their stored met level in Emerald and egg receipt location in HGSS and Black/White, then uses the hatch location for its suggested encounter. A hatch can replace a missed encounter. Unhatched eggs are excluded.

To log a trade manually, use **Trade** on the living Pokémon you gave away. Save review flags new Pokémon whose original trainer differs from the save's trainer and offers **Trade for** choices for the living encounters they may replace. Choose the Pokémon you gave away to preserve its original encounter location and link the received Pokémon to it. A different original trainer may also indicate a gift, so the review requires your choice.

Imported sets and their comparison baseline are stored with the run. Later imports can propose changes without overwriting manual tracker edits. You can stop save sync or resume it for an individual Pokémon whose manual edits paused it. On browsers that support the File System Access API, Waypoint can remember a chosen save file handle and show **Check save** when the file changes. Reading a changed file and applying tracker changes still require user action and review.

## Offline use and pairing

Open Waypoint online once, then install it from the browser's **Install** or **Add to Home Screen** menu. The service worker caches the app, catalogs, and bundled art. The Rust browser client stores each run edit and its pending sync operation together in IndexedDB before showing it as saved on the device. The tracker, box, planner, Pokédex, and calculator remain usable offline.

There are no accounts. To sync devices, serve the same Waypoint workspace over HTTPS, start the server with `WAYPOINT_PAIRING=1`, and install `qrencode` on the server for pairing QR codes. The first start in pairing mode prints a recovery key for linking the first device. Use **Devices** to link another device with a one-time QR code, unlink a lost device, or rotate the recovery key. Keep the key somewhere safe.

Edits to separate entries merge when devices reconnect. If both devices change the same entry, **Review edits** presents the conflict. Offline run creation and deletion are queued too. The server hosts one shared workspace. `WAYPOINT_OVERLAY_KEY` can protect the overlay in pairing mode; pass it as the `key` query parameter.

## Game data and rules

Each game has its own catalog in [`data/games/`](data/games). The browser and server share the typed catalog and run actions in [`nuzlocke-core`](core/src/lib.rs). Learnsets live in [`data/learnsets/`](data/learnsets) and are generated by [`data/generate_learnsets.py`](data/generate_learnsets.py) from a pinned source revision. The generator preserves gender symbols in species IDs, so Nidoran♀ and Nidoran♂ have separate data. HGSS calculator data is in [`data/calc/hgss.toml`](data/calc/hgss.toml). Save location names are in [`data/save-locations.toml`](data/save-locations.toml).

Catalog progression has stable entry IDs. Encounter entries carry named game locations and suggestions. Area locks use named game locations as endpoints, or a Gym's name for a Gym lock; steps order required trainers, optional trainers, forced wild battles, and forced heals. A lock can stay Pending while story actions are unavailable. **No party change** is a warning before a specific consecutive battle where the player cannot open the party menu; the existence of an area lock alone does not imply it. Wins for battles inside an area lock are recorded on the lock, while standalone story and Gym battles can be marked individually.

Additional catalogs can be loaded with `WAYPOINT_GAMES`. Give games and progression entries stable IDs and keep encounter suggestions, species IDs, moves, sprites, and trainer teams consistent with their version. See [third-party notices](THIRD_PARTY_NOTICES.md) for Showdown and artwork attribution. Local rule notes, ROM backups, and downloaded research files are not part of the repository.

## License

Waypoint's original source code is licensed under [GNU GPL version 3 or any later version](LICENSE). Third-party material retains its own licenses and notices; see [third-party notices](THIRD_PARTY_NOTICES.md). The GPL license for Waypoint's code does not grant rights to the bundled Pokémon artwork or sprites.

## Checks

```sh
cargo test
cargo build --release -p waypoint-browser --target wasm32-unknown-unknown
node browser/tests/wasm-smoke.mjs
```

The Node smoke test uses the release WebAssembly build. When changing game data, check the relevant catalog in the running app as well as the core and server tests.
