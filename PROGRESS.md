# Building and testing

What is done and what comes next is in [TODO.md](TODO.md), and only there. This page says how to build, run and test.

- A new page layout is a template and a style sheet in `src/site/look/`, a `Shape`, and a rule in `src/story/shape.rs`.
- First time: `./scripts/get_assets.sh`, then `npm ci && npm run build` in `ui/`. Linux needs `libheif-dev` and `libdbus-1-dev`.
- Try it: `cargo run -- samples /tmp/samples`, then `WAYLEAF_HOME=/tmp/wayleaf cargo run` and choose `/tmp/samples/Photos`.
- Tests: `cargo test`; in `ui/`, `npm run check`, `npm test`, and `npm run e2e` (real browser; needs `cargo build` and
  `npm run build` first; `CHROME` says where Chrome is).
- The real models: `cargo test --test real_models -- --ignored --nocapture`. The caption one needs huggingface.co, so
  `.github/workflows/models.yml` runs it.
- Publishing is tested against a stand-in (`tests/publish.rs`, `ui/e2e/publish.test.ts`). `WAYLEAF_VERCEL_API` points the
  app at one, on 127.0.0.1 only. The real Vercel hasn't been tried: that needs a person's token.
- The Windows zip is built and used from two drive letters by `.github/workflows/windows.yml`, on changes to the packing
  and by hand, where ticking "Draft a release" also makes a release (see AGENTS.md). It runs from an exFAT drive, which
  has no hard links. The same test on Linux: put a release build with `--features heic` in `<folder>/Wayleaf/` with `data/geonames.db` and `portable.txt`, then `node --experimental-strip-types
  e2e/portable.ts <folder>` in `ui/`. HEIC needs libheif's HEVC decoder plugin there.
- Before asking Itamar to merge: a demo that opens on a phone, with nothing to install. The page and its files are in the
  project files under `demo/`.
