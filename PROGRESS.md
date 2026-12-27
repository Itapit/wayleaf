# Progress

| Milestone | State |
| --- | --- |
| 1. Engine, scan, found trips, app shell | done |
| 2. Trip store and editor | next |
| 3. Story engine, GPX, collages, tickets | |
| 4. Local AI, opt-in external AI | |
| 5. Site generator and index site | |
| 6. Preview and publish to Vercel | |
| 7. Samples, tests, README, portable Windows build | |
| 8. Design and speed polish, full verify pass | |

## Picking this up

- Each milestone is a branch (`milestone/N-…`) with a pull request on the one before it.
- First time: `./scripts/get_assets.sh`, then `npm ci && npm run build` in `ui/`. Linux needs `libheif-dev` and `libdbus-1-dev`.
- Try it: `cargo run -- samples /tmp/samples`, then `WAYLEAF_HOME=/tmp/wayleaf cargo run` and choose `/tmp/samples/Photos`.
- Tests: `cargo test`, and `npm run check` in `ui/`.
