# To do

Written on 27 December 2026, when `main` held everything up to pull request 8. For a coding agent that hasn't seen this
project: read [AGENTS.md](AGENTS.md) first.

**How to work through it.** Take the first task that isn't ticked. Read the code it names, check that what it says is still
true, and make a short plan. Build it with tests, look at the result in a browser yourself, then open one pull request that
also ticks the task here and updates PROGRESS.md. Stop there until it is merged, and start the next task in a new
conversation.

**Every task is done when** its own check below passes, and so do these, as in `.github/workflows/test.yml`:

```
cd ui && npm run check && npm test && npm run build && cd ..
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd ui && npm run e2e
```

## Part 1: Solid ground

### [ ] 1. Build and test on Windows

The tests have only ever run on Linux. The Windows workflow builds the app and uses it, but doesn't run `cargo test`.

- **Do:** get the build, `cargo test` and `npm run e2e` going on the owner's Windows computer, and write the exact steps for
  PowerShell in PROGRESS.md. `scripts/get_assets.sh` needs Git Bash. Fix tests that assume Linux paths or programs.
- **Leave alone:** what the tests check. iPhone photos need the `heic` feature and libheif, which the workflow sets up; day to
  day work doesn't need them.
- **Check:** a fresh clone passes everything by following only the written steps.

### [ ] 2. Hebrew sites, all the way

A trip with a Hebrew title gets Hebrew dates and labels, but these are still English or the wrong way round:

- the photo viewer's button names in `src/site/look/site.js` ("Previous photo", "Next photo", "Close");
- its arrows, arrow keys and swipes, which go left to right on a Hebrew page too;
- the site with all trips (`src/site/look/home.html`): always `lang="en"`, with "trips", "photos" and "Where" in English.
  Make it Hebrew when its own name (`home_title` in Settings) is.

**Check:** extend `a_hebrew_trip_speaks_hebrew` in `tests/sites.rs`, and add a browser test that the left arrow key goes to
the next photo on a Hebrew page and to the previous one on an English page.

### [ ] 3. A language for each trip

The language of captions is one setting for all trips, while a site's language follows its title. So a Hebrew trip gets
English captions unless Settings is changed first. The titles and day texts Wayleaf writes (`src/story/words.rs`) and
"Fill in places and times" (`from_facts` in `src/ai/captions.rs`) are always English.

- **Do:** give a trip a language, chosen in the editor. Unset, it follows the title as now. Use it for the site, the captions
  and the words made from facts, and write those in Hebrew too. Keep the setting as the default for new trips.
- **Leave alone:** place names, which stay as the index has them, and every word the person wrote.
- **Check:** tests for a Hebrew trip with an English title and the other way round, and that a `trip.json` from before still
  opens.

### [ ] 4. Captions you can steer

- **Do:** three things. Let one photo's caption be written again from the photo panel. Leave captions a model has already
  written alone unless asked: today "Write them on this computer" does them all again. And keep finished work when a Hebrew
  job is stopped: `with_local` in `src/ai/captions.rs` saves nothing until every photo is described in English, so stopping
  before the translation loses it all.
- **Leave alone:** only one model in memory at a time, and the person's own captions.
- **Check:** `tests/ai.rs` has a stand-in for the model. Test a job stopped halfway, a second run, and one photo.

### [ ] 5. Try the parts of the AI nobody has run

Hebrew captions have never run on Windows. The medium and large caption models have never run inside the app.

- **Do:** add Hebrew to `ui/e2e/portable.ts`, and let `tests/real_models.rs` take a size. Run each size on the drawn samples
  where there is memory for it (the large one wants 24 GB). The downloads are 4.3, 6.1 and 7.2 GB, plus 2.5 or 7.3 GB for
  Hebrew: **ask first** before downloading them to the owner's computer.
- **Check:** a table in PROGRESS.md with size, computer, seconds for each caption, and how many of the captions were usable.

## Part 2: The real world, with the owner

These need Itamar at the computer. Prepare them, then hand over short steps.

### [ ] 6. The real photo library

Wayleaf has only seen drawn samples, and 12,000 made-up photos for speed.

- **Do:** add a "Copy a report" button to Settings: photo count, how long each scan step took, how many photos have no date or
  no place, how many couldn't be opened and of what file type, how many trips were found. Numbers only: no file names, places,
  dates or pictures. Itamar then runs the scan and pastes the report to you.
- **Check:** a test that the report holds no path, place name or date from the samples. Then fix what the first real report
  shows, each as its own pull request.

### [ ] 7. The real Vercel

Publishing has only been tested against a stand-in (`tests/publish.rs`).

- **Do:** write Itamar a five-step list that publishes a **sample** trip: make a token, paste it in Settings, publish, change a
  caption and publish again, take it down. Fix whatever differs from the stand-in, and correct the stand-in to match.
- **Leave alone:** the token. It goes from Itamar into Settings and nowhere else, never into a chat, a file or a log.
- **Check:** Itamar opens the published sample on a phone, and it is gone after taking it down.

### [ ] 8. Version 1.0

- **Do:** once 6 and 7 are done, set the version, write release notes in plain words, and check the README against the app.
- **Ask first:** pushing the `v1.0.0` tag, which builds the Windows zip and drafts a release for Itamar to publish.

## Part 3: New features

### [ ] 9. People: who the trip is about, and who stays off

Smriti finds faces, groups them by person and keeps names, all on the computer. Wayleaf doesn't start that scan or use names.
It does already prefer sharp faces and small groups if Smriti scanned the folder. Make this three pull requests:

1. **Read what is there.** Show the people Smriti already knows in the trip's options. Tables `faces` and `face_clusters`.
2. **Use it.** "This trip is about": each chosen person appears if there is a good photo. "Keep off the site": no photo with
   that person's recognised face gets on, and the preview says that a face can be missed, so look before publishing. Prefer
   photos without strangers. `choose` in `src/story/mod.rs` does the picking.
3. **Scan from Wayleaf**, for a library Smriti hasn't scanned: `FaceProcessor::process_photos`. The models become an optional,
   pinned and checked download like the others in `src/ai/files.rs`.

- **Leave alone:** Smriti's names and groups. Never put a name on a site in this task. Never use Smriti's cloud GPU bridge.
- **Note in DECISIONS.md:** the face finder comes from InsightFace, whose ready-made models are for non-commercial use. That is
  fine for a personal app and must be settled before Wayleaf is ever sold.
- **Check:** tests with faces put in the index by hand, including that a person kept off is also not the cover, the shared
  picture, or on the site with all trips.

### [ ] 10. Names in captions

After 9. "Dana at the harbour", using only names the person typed.

- **Do:** a switch for each trip, off by default, that says anyone with the link can read the names.
- **Leave alone:** Claude never gets a name. Add that to `claude_sees_only_approved_photos` in `tests/ai.rs`.
- **Check:** with the switch off, no name is anywhere in the site's files.

### [ ] 11. Two new page shapes: magazine and diary

Four of about eight planned shapes exist. **Magazine** has large openings, pull quotes from the day texts and uneven columns.
**Diary** is quiet and led by words, with few photos on a page. Two pull requests.

- **Where:** a template and a style sheet in `src/site/look/`, a `Shape` in `src/trips/mod.rs`, `build_of` in
  `src/site/mod.rs`, a rule in `src/story/shape.rs`, and its name in `ui/src/lib/words.ts` and `ui/src/lib/api.ts`.
- **Aim:** someone who sees two shapes side by side takes them for two designers' work, not one page in two colours.
- **Check:** `every_shape_shows_the_whole_trip` covers it. Look at it yourself with 3 photos and with 70, all upright, no
  captions, very long titles, in Hebrew, and on a phone.

### [ ] 12. Colours from the cover

Let a site take its accent colour from its cover photo, as a choice beside each style's own colours. Work it out when the
site is made, and keep text readable (contrast of at least 4.5 to 1).

**Check:** a test for contrast with very light, very dark, grey and strongly coloured covers.

### [ ] 13. Learn the owner's taste

Smriti can learn which photos someone likes from favourites and deleted photos (`services::taste`), and its picking already
counts that score. Wayleaf never asks it to learn.

- **Do:** first call `taste::learn` after the visual model has run. Then, as a second pull request, let the photos swapped in
  and out in the editor count as well, kept in Wayleaf's own data. Settings gets a switch and a way to forget it all.
- **Leave alone:** picks in trips that already exist. Only new picks change.
- **Check:** with the same photos and a taste for one kind, the picks move towards it, and without a taste they are as before.

### [ ] 14. A cover suggested by the large model

In a test, Gemma 4 12B chose the same cover with the photos in three different orders, while the smaller E4B took whichever
photo came first. So offer this only with the large model, as a suggestion among the best ten, never as an automatic change.

**Check:** ask in three different orders, and suggest only when at least two answers agree.

### [ ] 15. Photos with no date, and cameras with the wrong clock

Photos without a date can't be added to a trip, because the picker lists photos by day. A camera set to the wrong time puts
its photos in the wrong place in the story.

- **Do:** a "No date" list in the picker, for adding a photo to a chosen day. And for each camera in a trip, a time shift with
  a preview, kept in the trip.
- **Leave alone:** the photo files and Smriti's dates.
- **Check:** a shift moves photos between days correctly and can be undone.

### [ ] 16. Use the graphics card when there is one

The caption models run on the processor only. Wayleaf should fit the computer it is on, and a card can be several times
faster.

- **Do:** offer llama.cpp's Vulkan build for Windows as an optional, pinned and checked download. Detect the card and its
  memory, pick the size to match (`Computer` in `src/ai/local.rs`), and fall back to the processor if the card fails.
- **Check:** tests for choosing with no card, a small one and a large one, and that a failing start falls back.

## Ideas that need Itamar's yes

Suggestions, not agreed plans. Don't start one without asking.

- **A password on a site.** Lock the pages and photos before they are uploaded, so that the address alone isn't enough.
- **Short clips.** A few silent seconds of video in a story. Videos were left out because one clip outweighs a site.
- **A printed book.** The same trip as a PDF for a photo book.

## Not now

- Another stack, or a phone app. Itamar decided on 27 December 2026 to keep Rust with a web page.
- Opening Wayleaf from a phone over the home network. Same decision.
- A signed Windows app: the certificate costs money every year.
- Letting a model design pages. It was tried, and the page looked generic.
