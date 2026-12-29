# pobr-data

- Use English for code and guides. Publish English and Simplified Chinese release notes.
- Review `README.md` and `RELEASING.md`. Run tools through mise, Python in isolated mode, and keep both dependency locks. Preserve the Cargo minimum publish age.
- Keep this repository as the sole active data producer upstream of PoBR (the legacy `ackness/repoe` and `ackness/poe2-zh-cn-stats` repositories have been migrated here and are retired and unmaintained). Only add fields used by a reader. Extend the existing projection, join or formatter and keep one authoritative source per value.
- Use only verified GGG international numerical inputs. Translation and atlas sources may affect display and parsing only. Reject unknown layouts, mismatched source identities and incomplete grants.
- Keep raw resources, client paths, credentials, private builds and all generated files outside Git. Use a fresh directory for each download. Stop on challenges, HTTP 403 or HTTP 429.
- Test the changed behavior and run `mise run check` with actionlint. For a runtime change, build twice, compare the results, validate the archive and test it in PoBR.
- Push, PR, merge and publication require explicit authorization. Never move a published tag or overwrite a release.
