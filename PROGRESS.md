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
| Wave 1.1. Roadmap update, clearer icons, automatic site design | done |
| Wave 1.2. Your photos page, consistent Back nav, plain copy, Windows folder picker | done |
| Wave 1.3. Place names backfill, Israel villages, trip place refresh | done |
| Wave 1.4. Manual trips, library photo picker with No date, safe Add photos | done |
| Wave 2.5. Count-only library diagnostic report on Your photos | done |
| Wave 4.10. Hebrew sites all the way (RTL lightbox and Hebrew home site) | done |
| Light only, and Claude put away (local models only) | done |

## Picking this up

- Milestones 1 to 9, Wave 1 (tasks 1 to 4), Wave 2 task 5, and Wave 4 task 10 (Hebrew sites) are done. What comes next, in order, is in [TODO.md](TODO.md). New work goes on a
  branch from `main`, with one pull request at a time.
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
  by hand, and for a `v*` tag (which drafts a release). The same test on Linux: put a release build with `--features heic`
  in `<folder>/Wayleaf/` with `data/geonames.db` and `portable.txt`, then `node --experimental-strip-types
  e2e/portable.ts <folder>` in `ui/`. HEIC needs libheif's HEVC decoder plugin there.
- Before asking Itamar to merge: a demo that opens on a phone, with nothing to install. The page and its files are in the
  project files under `demo/`.
