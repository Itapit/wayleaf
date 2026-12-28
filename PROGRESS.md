# Building and testing

What is done and what comes next is in [TODO.md](TODO.md), and only there. This page says how to build, run and test.

- A new page layout is a template and a style sheet in `src/site/look/`, a `Shape`, and a rule in `src/story/shape.rs`.
- First time: `./scripts/get_assets.sh`, then `npm ci && npm run build` in `ui/`. Linux needs `libheif-dev` and `libdbus-1-dev`.
- Try it: `cargo run -- samples /tmp/samples`, then `WAYLEAF_HOME=/tmp/wayleaf cargo run` and choose `/tmp/samples/Photos`.
- Tests: `cargo test`; in `ui/`, `npm run check`, `npm test`, and `npm run e2e` (real browser; needs `cargo build` and
  `npm run build` first; `CHROME` says where Chrome is).
- A new test file in `tests/` gets a line in `tests/all.rs`. Ask `common::app()` or `common::scanned()` for the samples already
  read; read a folder yourself only when reading is what you test. In `ui/e2e/`, `start()` gives them read and
  `start({ fresh: true })` unread.
- `tests/data/llama-server` plays the caption model, started like the real one: `tests/making.rs` and `installModel` in
  `ui/e2e/start.ts` put it in place.
- The real models: `cargo test --test all real_models -- --ignored --nocapture`. The caption one needs huggingface.co, so
  `.github/workflows/models.yml` runs it.
- Vercel publishing and the Claude API connection were removed on 28 December 2026. Wayleaf runs local models only and
  builds sites locally; a trip and its site are tested by `ui/e2e/trip_site.test.ts`.
- The Windows zip is built and used from two drive letters by `.github/workflows/windows.yml`, on changes to the packing
  and by hand, where ticking "Draft a release" also makes a release (see AGENTS.md). It runs from an exFAT drive, which
  has no hard links. The same test on Linux: put a release build with `--features heic` in `<folder>/Wayleaf/` with `data/geonames.db` and `portable.txt`, then `node --experimental-strip-types
  e2e/portable.ts <folder>` in `ui/`. HEIC needs libheif's HEVC decoder plugin there.
- Before asking Itamar to merge: a demo that opens on a phone, with nothing to install. The page and its files are in the
  project files under `demo/`.
