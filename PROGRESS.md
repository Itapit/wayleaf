# Building and testing

What is done and what comes next is in [TODO.md](TODO.md), and only there. This page says how to build, run and test.

- A new kind of page is a `Template` in `src/site/design.rs`, which says when it fits and which parts it may have, and a style
  sheet in `src/site/pages/`. The parts are in `page.html` there, and the order of photos in `src/story/plan.rs`.
- First time: `./scripts/get_assets.sh` and `./scripts/get_video_tool.sh` (ffmpeg, for the tests), then `npm ci && npm run build` in `ui/`. Linux needs `libheif-dev` only with `--features heic`.
- Try it: `cargo run -- samples /tmp/samples`, then `WAYLEAF_HOME=/tmp/wayleaf cargo run` and choose `/tmp/samples/Photos`.
- Tests: `cargo test --workspace` (runs Wayleaf and `smriti/` engine tests) and
  `cargo clippy --workspace --all-targets -- -D warnings`; in `ui/`, `npm run check`, `npm test`, and `npm run e2e`
  (real browser; needs `cargo build` and `npm run build` first; `CHROME` says where Chrome is).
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
- `./scripts/get_assets.sh` is a bash script: on Windows, run it in Git Bash. GitHub runs all the tests on Linux only, and on
  Windows only the zip's own test. If a test fails on a Windows computer, see whether it passes in the pull request's Test run.
- A plain `cargo build` can't open HEIC photos. `--features heic` can, and needs libheif: `windows.yml` shows how on Windows.
- Pictures for a pull request: at phone and desktop width, of the drawn samples only. This repository is public.
