# Build and publish a runtime

The first release is [`data/1.0.1.2.2-1`](https://github.com/ackness/pobr-data/releases/tag/data%2F1.0.1.2.2-1). Every published revision is immutable. Increment the revision for a correction, including a text or image correction. Start at revision 1 for a new client patch. `ackness/pobr-data` is the sole active data producer; the legacy `ackness/repoe` and `ackness/poe2-zh-cn-stats` repositories have been migrated here and are retired (no longer used or maintained).

## Set up

Review the pinned [tools](mise.toml) and [Rust channel](rust-toolchain.toml) in a clean checkout. Use Linux with a native compiler, rustup, mise, Git and jq.

```sh
mise trust
mise install
mise exec -- rustup toolchain install --no-self-update
mise run setup
mise run check
mise exec -- actionlint .github/workflows/ci.yml
mise exec -- cargo build --locked --release -p pobr-pack
```

The offline checks exercise the binary layout, language joins and compiler with small synthetic inputs. They require no account or private capture.

## Assemble the source directory

Run `mise run data fetch .cache/source` once for a **new** directory. It fetches the locked GGG bundle ranges and the pinned tree export. It stops on redirects, access errors, challenge responses, range drift or a bad digest. Keep a verified offline copy because public sources change.

Complete the following inputs locally. The build rechecks every digest. A maintainer needs an authorized client capture for the Chinese text. GitHub Actions receives only the resulting runtime ZIP and checksums.

| Relative path | Origin |
| --- | --- |
| `international/Data/`, `international/Metadata/`, `tree.json` | Created by `fetch` |
| `china/Data/` | Paired default and Simplified Chinese tables, including `KeywordPopups.datc64`, plus stat descriptions listed in [china.json](inputs/china.json). Keep native relative paths. |
| `international/stats.json` | Anonymous snapshot of [GGG trade2 stats](https://www.pathofexile.com/api/trade2/data/stats) |
| `china/stats.json` | Anonymous snapshot of [Tencent trade2 stats](https://poe.game.qq.com/api/trade2/data/stats) |
| `art.zip` | For this patch use the frozen historical [verified atlas](https://github.com/ackness/repoe/releases/tag/art%2F1.0.1.2.2-1) pinned in [release.json](inputs/release.json) (from the retired, unmaintained `ackness/repoe` repository) |

Only use anonymous public static endpoints. Stop on HTTP 403, 429 or challenges. Never include requests, cookies, account identifiers, raw client files or acquisition paths in commits or release attachments.

For a new patch, review the official bundle index, resource offsets, column layouts and the GGG tree commit before updating the locks. Recheck the English text alongside the native ID when adding translations. If a saved item used an earlier spelling, bind it to a verified English selection in the decoder. Reject unknown or conflicting labels. Keep the display dictionary tied to the client. Keep combat rules in PoBR.

Check the English and localized keyword IDs and the paired English definitions. Verify every Affinity label, modifier tag and bonus against the corresponding international selection. For a variant ascendancy, check each exported `overridePairs` position and replacement against the passive graph.

## Reproduce and inspect

```sh
mise run data build .cache/source dist
mise run data verify --current dist/*.zip
(cd dist && sha256sum --check SHA256SUMS)
mise run data build .cache/source .cache/replay
diff -qr dist .cache/replay
```

Use `verify --current` for release candidates. The game pack must include valid transformed gem references in `base_skill_effects`, a positive `experience_mult` on every monster variety, per-mod `affinity_tags` and `alternate_quality_stats` on the applicable skill sets. The UI catalog must include passive anoint `recipe` entries whose emotion names are present in both localized display dictionaries. All three locales must include item help, `skill_csd` and `specific_skill_csd`. Plain `verify` also accepts older archives for this patch that predate optional fields.

The compiler writes a temporary projection and a complete runtime in private staging. It promotes only the verified ZIP and the checksum list to a new destination. Review the printed lock, compare the numerical game data, catalog and CLI results against the last supported application, and record the approved ZIP digest in `inputs/release.json` under `runtime_sha256`. Review the diff, test the application against the candidate and scan the expanded files for secrets before publication.

## Publish once

1. Merge the reviewed source and input locks to `main`. Wait for [Runtime data](.github/workflows/ci.yml) to pass at that exact commit.
2. With publication approval, stage a draft release targeting the full commit SHA. Use the tag and filename from `mise run data identity`. Attach exactly the named ZIP and `SHA256SUMS`. Add English and Simplified Chinese notes. Keep the tag absent until publication.
3. Run **Runtime data** on `main` with **publish** enabled. The Linux job reruns source checks, verifies the draft target, release digest, contents and current main SHA, and publishes only the reviewed draft. Inspect the published tag and re-download both assets in a fresh directory.
4. In PoBR run `mise run data:adopt -- data/1.0.1.2.2-2` with the new tag. Review the lock and run `mise run check`. Update the pinned Rust model only for a contract change. An authorized publisher can also send the `pobr-data-published` repository dispatch with `tag` and `sha256` to PoBR. The application owns the review and its separate release process.

If a run is interrupted, inspect the remote release and tag before retrying. Never overwrite an existing version. Keep prior data available for consumers that have pinned it.
