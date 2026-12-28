# Progress

| Milestone | State |
| --- | --- |
| 1. Engine, scan, found trips, app shell | done |
| 2. Trip store and editor | done |
| 3. Story engine, GPX, collages, tickets | done |
| 4. Local AI, opt-in external AI | done |
| 5. Site generator and index site | done |
| 6. Preview and publish to Vercel | done |
| 7. Samples, tests, README, portable Windows build | done |
| 8. Design and speed polish, full verify pass | done |
| 9. Captions that fit the computer, Hebrew captions, page shapes | done |
| Clearer icons, automatic site design (PR 10) | done |
| Your photos page, Windows folder window (PR 11) | done |
| Hebrew sites all the way (PR 12) | done |
| Place names again, finer ones for Israel (PR 13) | done |
| Dates that are only a file time no longer count | done |
| Counts-only library report (PR 14) | done |
| Make a trip, add photos (PR 15) | done |
| Captions one at a time (PR 16) | done |
| Polish of every page (PR 17) | done |
| Task 7. People: finding faces, names, same person, birthdays | done |
| "Add photos" on every drive (exFAT too), and safe after a failure or a stop | done |
| Light only, and Claude put away: local models only (PR 19) | done |
| Better trips: each camera followed on its own, one-day trips, split at two empty days | done |

## Picking this up

- What comes next, in order, is in [TODO.md](TODO.md). New work goes on a branch from `main`, with one pull request at a time.
- A new page layout is a template and a style sheet in `src/site/look/`, a `Shape`, and a rule in `src/story/shape.rs`.
- First time: `./scripts/get_assets.sh`, then `npm ci && npm run build` in `ui/`. Linux needs `libheif-dev` and `libdbus-1-dev`.
- Try it: `cargo run -- samples /tmp/samples`, then `WAYLEAF_HOME=/tmp/wayleaf cargo run` and choose `/tmp/samples/Photos`.
- Tests: `cargo test`; in `ui/`, `npm run check`, `npm test`, and `npm run e2e` (real browser; needs `cargo build` and
  `npm run build` first; `CHROME` says where Chrome is).
- The real models: `cargo test --test real_models -- --ignored --nocapture`. The caption one needs huggingface.co, so
  `.github/workflows/models.yml` runs it.
- Publishing is tested against a stand-in (`tests/publish.rs`, `ui/e2e/publish.test.ts`). `WAYLEAF_VERCEL_API` points the
  app at one, on 127.0.0.1 only. The real Vercel hasn't been tried: that needs a person's token.
- The Windows zip is built and used from two drive letters by `.github/workflows/windows.yml`, on changes to the packing,
  by hand, and for a `v*` tag (which drafts a release). It runs from an exFAT drive, which
  has no hard links. The same test on Linux: put a release build with `--features heic` in `<folder>/Wayleaf/` with `data/geonames.db` and `portable.txt`, then `node --experimental-strip-types
  e2e/portable.ts <folder>` in `ui/`. HEIC needs libheif's HEVC decoder plugin there.
- Before asking Itamar to merge: a demo that opens on a phone, with nothing to install. The page and its files are in the
  project files under `demo/`.
