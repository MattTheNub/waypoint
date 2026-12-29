# Third-party notices

Waypoint's original source code is licensed under [GNU GPL version 3 or any later version](LICENSE). The upstream licenses and artwork terms below remain separate.

## Pokémon Showdown damage calculator

Waypoint's Rust damage calculator is adapted from the [Pokémon Showdown Damage Calculator](https://github.com/smogon/damage-calc) by Honko and contributors. The upstream project is MIT licensed; its copyright and permission notice is preserved in [`core/LICENSE.smogon-damage-calc`](core/LICENSE.smogon-damage-calc).

Ultra Sun and Ultra Moon use the bundled `@smogon/calc` 0.12.0 engine and its Gen 7 calculation data. The bundle includes the same MIT notice and runs locally, including offline.

## Pokémon Showdown learnsets

The TOML learnsets are generated from a pinned revision of [Pokémon Showdown](https://github.com/smogon/pokemon-showdown). The source revision is recorded in [`data/generate_learnsets.py`](data/generate_learnsets.py). The upstream MIT notice is preserved in [`data/learnsets/LICENSE.pokemon-showdown`](data/learnsets/LICENSE.pokemon-showdown).

## Pokémon artwork and sprites

The bundled Pokémon icon, badge, trainer portrait, and move category images and the Pokémon and item images fetched from PokeAPI are artwork, not MIT-licensed Showdown code. The move category images are from [Pokémon Showdown's category sprites](https://play.pokemonshowdown.com/sprites/categories/). Showdown custom trainer portraits identified in the bundled sheet are mapped to their artists in [`browser/trainer-credits.toml`](browser/trainer-credits.toml) and credited in the UI. The mapping was checked against [Pokémon Showdown's credited trainer sprite index](https://play.pokemonshowdown.com/sprites/trainers/?filter=credited). [Smogon's sprite repository](https://github.com/smogon/sprites#license) distinguishes its code license from sprite rights. The artwork is not covered by Waypoint's GPL license.

Additional Pokémon X and Y battle portraits are sourced from [WikiDex's sixth-generation trainer sprites](https://www.wikidex.net/wiki/Categoría:Sprites_de_otros_entrenadores_Pokémon_de_la_sexta_generación) and [Team Flare sprites](https://www.wikidex.net/wiki/Categoría:Sprites_de_miembros_del_Team_Flare).

## GitHub icon

The footer's GitHub mark comes from [Primer Octicons](https://github.com/primer/octicons/blob/main/icons/mark-github-16.svg). Its MIT notice is preserved in [`web/LICENSE.octicons`](web/LICENSE.octicons).

## Control icons

The control icons are from [Lucide](https://lucide.dev/) (`lucide-static` 0.468.0). Their ISC notice is preserved in [`browser/icons/LICENSE.lucide`](browser/icons/LICENSE.lucide).
