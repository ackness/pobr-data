# pobr-data

[PoBR](https://github.com/ackness/pobr) reads one versioned runtime archive. The archive contains the calculated input tables, language packs, workbench catalogs and WebP sheets for one Path of Exile 2 patch. It has no executable code. A normal PoBR checkout needs neither a client installation nor this compiler.

[Runtime downloads](https://github.com/ackness/pobr-data/releases) · [Data contract](#runtime-contract) · [Build and release](RELEASING.md)

## Consume a release

From a PoBR checkout, run `mise run data:prepare`. The [data lock](https://github.com/ackness/pobr/blob/master/pipeline/data.lock.json) pins the archive digest. A standalone client can download the ZIP and `SHA256SUMS` from the same release, check the hash in an empty directory and read the named members directly.

```sh
sha256sum --check SHA256SUMS
unzip -p pobr-runtime-1.0.1.2.2-2.zip game-pack.json > game-pack.json
pobr doctor --pack game-pack.json
```

The [Rust model](crates/model) supplies the JSON types and validation used by both producer and consumer. Pin its Git revision in Cargo. The crate depends only on Serde and serde_json. The [compiler](crates/pack) stays on the producer side.

## Runtime contract

| Member | Reader | Purpose |
| --- | --- | --- |
| `game-pack.json` | CLI, WASM | International IDs, classes, skill levels, native stats, grants, support gem families/lineage, item classes, base tags/reqs/sockets/inherent skills, charm utility buffs, player buff templates, Tactician totem buffs, mod families/Affinity tags, passive graph/constraints/flags, jewel limits, alternate quality stats and full game constants, schema 18 |
| `locale-{en,zh-CN,zh-TW}.json` | CLI, WASM, Web | Localized names, clipboard descriptions, skill descriptions, keyword definitions and Affinity bonuses, schema 2 |
| `ui-catalog.json` | Web | Skills, classes, ascendancy variants, passive positions, unlock constraints, anoint recipes, base obtainability/sockets/grants and minions, schema 1 |
| `display-{zh-CN,zh-TW}.json` | Web | Labels, support text and indexed roll templates |
| `craft-mods.json`, `socketables.json` | Web | Crafting pools, runes and soul cores |
| `art/manifest.json`, `art/sheets/*.webp` | Web | Atlas regions, file hashes and images |

`meta.facts_sha256` identifies the verified compiler projection shared by the game pack, localized packs and catalog. It differs from the SHA-256 of the entire ZIP. Match the game patch, schema, realm and projection before combining files. Keep the release intact.

An ascendancy with a `variant` uses the coordinates and links of its `base`. Each `overrides` entry maps an original graph ID to a replacement effect ID and its display metadata. Selections keep the original position ID.

## Reading saved items

Revision 10 adds `base_skill_effects`, mapping a transformed gem’s primary effect to the original effect through `SkillGems.BaseSkillGem`. Each monster variety carries its native `experience_mult` with 100 representing 1×. Older archives omit both inputs. The application owns reservation rules and the selected monster.

The optional `keywords` dictionary maps client link IDs to a localized term and definition. Bind a link such as `[Resistances|Cold Resistance]` by its ID. Plain item text can recover the ID from an unambiguous description template. A missing definition leaves the original text readable.

Each `affinity_bonuses` entry contains the accepted labels, the matching modifier tag and the ordered bonuses for one Affinity. The first bonus requires one matching equipped item. These display strings use the international values and the locale's unit formatting. Calculations read the original choices from `game-pack.json`.

Revision 2 accepts [46 older Traditional Chinese Affinity labels](inputs/rc1-zh-TW.json) from [PoBR v0.2.0-rc.1](https://github.com/ackness/pobr/releases/tag/v0.2.0-rc.1) when decoding saved jewel text. For example, `獲得高階雷霆親和` and the client spelling `獲得高階雷鳴親和` select the same Greater Fulmination branch. Only the official client spelling appears in the display dictionary. The aliases carry no stat values.

The optional `skill_csd` array in each `locale-{en,zh-CN,zh-TW}.json` carries display-only skill and gem stat descriptions compiled from `meta_gem_stat_descriptions.csd`, `gem_stat_descriptions.csd`, `active_skill_gem_stat_descriptions.csd` and `skill_stat_descriptions.csd` in that contextual-to-general order. It uses the same record shape as `csd`, stays out of `game-pack.json` and clipboard decoding, and preserves native client template text including PoE2's `label@value` separator.

The optional `specific_skill_csd` object in each `locale-{en,zh-CN,zh-TW}.json` maps relative stems under `Data/StatDescriptions/specific_skill_stat_descriptions/` (such as `abyssal_pact` or `ball_lightning/statset_1`) to display-only per-skill `CsdRecord` arrays compiled with the same record shape and fail-closed unit rules, staying out of `game-pack.json` and clipboard decoding.

## Sources and boundaries

- [International client lock](inputs/international.json) pins byte ranges in GGG's patch CDN, a subset of DAT columns, native item and skill descriptions and the default passive graph. [GGG's tree export](https://github.com/grindinggear/poe2-skilltree-export) supplies coordinates and display metadata.
- [China text lock](inputs/china.json) pins local, same-version Tencent client text. Match native IDs and the corresponding English strings. Supplement missing stat descriptions only when the ordered stat IDs, source branches and units agree. The two official trade catalogs supply display labels by stat ID. Reject malformed or ambiguous joins. Missing labels use the application's language fallback.
- The international realm supplies every numerical value. The locale describes the player's language. A Simplified Chinese name cannot replace an international stat ID, numeric value or effect.
- `ackness/pobr-data` is the sole active data producer for PoBR. The earlier `ackness/repoe` and `ackness/poe2-zh-cn-stats` repositories have been migrated here and are retired (no longer used or maintained).
- The initial atlas is a frozen, checksum-pinned derivative of the official client and GGG tree export generated prior to retirement by the legacy [atlas extractor](https://github.com/ackness/repoe/tree/410a6c9ffbc68954500b19bd1014a106803f6af2) (now retired and unmaintained). Every sheet is verified and packaged here. This repository does not currently regenerate DDS sprite sheets.
- [Selected offsets](inputs/layout.json) use [dat-schema](https://github.com/poe-tool-dev/dat-schema/tree/36b7405d6d841c75913258cab0cc6a87aa6490d1) as a description of the binary layout. The client supplies the values. Community translations, PoB exports, Lua tables, private character data and site credentials are excluded.

The [MIT license](LICENSE) covers the project code. See [third-party notices](licenses) for the RePoE and layout contributions. Game data and artwork remain the property of their respective owners. This is an independent project.
