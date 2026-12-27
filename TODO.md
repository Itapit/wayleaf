# To do

Reordered on 27 December 2026 around Itamar's real-library priorities: Windows first, an English-only app that makes English
or Hebrew sites, cleaner UI, better trip suggestions that ask instead of declaring, and Smriti's people, face scanning and
birthday detection. For a coding agent that hasn't seen this project: read [AGENTS.md](AGENTS.md) first.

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

## Wave 1: Immediate UI polish, Windows first, and manual trips

### [x] 1. Clearer icons, and no style or page shape pickers

- **Icons:** replaced the sun-like `gear` icon in `ui/src/parts/Icon.svelte` with a real cogwheel, gave Undo and Redo their
  own icons instead of flipped `refresh`, and audited every other icon at 18 px, 22 px and large size in light and dark mode.
- **No template pickers:** removed "Style" and "Page shape" from `ui/src/parts/TripPanel.svelte` and the "Page shape"
  button and previews from `ui/src/pages/Preview.svelte`. Stopped building extra `shapes/` previews in `src/site/mod.rs` and
  removed `/api/trips/{id}/shapes` and the words "style", "template" and "page shape" from the app UI. Kept automatic
  choosing (`src/story/style.rs`, `src/story/shape.rs`) and preserved any style or shape already saved in older trips.

### [ ] 2. "Your photos" page, way back, plain words, and Windows folder window

The photo count at the top opens the first-run folder page, which has no way back at the top, only a Cancel under the list.
And on Windows, choosing a folder should open Windows' own File Explorer folder picker.

- **Your photos page:** make a page called "Your photos" (`App.svelte`, `Home.svelte`, `Setup.svelte`, `src/api/library.rs`).
  Show the folder, how many photos there are, how many have no date or no place, and when Wayleaf last looked. Buttons: look
  for new photos, name the places again, read dates and places from all photos again, and choose another folder. Each says
  what it does and how long it may take, shows progress and can be stopped. Every page gets the same way back in the same
  corner.
- **Windows folder picker:** a main "Choose a folder" button that opens the Windows folder window (`IFileOpenDialog` with
  `FOS_PICKFOLDERS`) in front of the browser. Cancelling changes nothing, and a second click doesn't open a second window.
  Keep the in-app folder list as a fallback for automated tests.
- **Say it kindly:** "Already indexed by Smriti" becomes "Ready to open in Wayleaf". No page says "index", "scan" or
  "Smriti"; check every user-facing string in `ui/src` and job steps in `src/engine.rs`. Licences and the README keep
  crediting Smriti.
- **Leave alone:** named people, favourites and trips, whatever is read again. Reading again clears `metadata_extracted` for
  photos whose files are currently present.
- **Check:** browser tests opening "Your photos" from the count and returning, reading all again while keeping a favourite
  and a named person, plus Windows CI run for the native picker (try Hebrew folder names and a whole drive).

### [ ] 3. Place names done again, and the finer ones for Israel

Itamar's library was indexed by the older Smriti, and still has its wrong countries and big-city names. Wayleaf already pins
Itamar's fork (`Itapit/photovault`), which fixes them, but two parts live in Smriti's desktop app rather than the library:

- naming every photo again when the rules changed (`backfill_if_needed` in `src-tauri/src/commands/geocoding.rs`);
- fetching the list of villages for Israel (`ensure_detailed_country` in `src-tauri/src/commands/places.rs`). Without it
  `Library::name_places` leaves Israel to the index, so nothing corrects them.

- **Do:** port both to `src/engine.rs` with Smriti's public functions (`GEOCODING_VERSION`, `places::fetch_country`,
  `GeocodingService::with_places`). Use the same `geocoding.version` key and value in `library_meta`, so both apps agree. Run
  by itself after a scan, once, with progress, and resume after a stop. Refresh auto-generated place names and titles on
  existing trips too (including `Library::find` and `relink`), never overwriting words the person wrote.
- **Leave alone:** dates, coordinates, favourites and people. Back up the index first, as `Library::open` does.
- **Check:** a test library with wrong names and an old version gets the right ones, once. Add the GeoNames download to the
  table in `README.md` of what leaves the computer: it asks for a whole country's list and sends nothing about the photos.

### [ ] 4. Make a trip yourself, and add photos to it

- **Do:** a "New trip" button on the first page that asks only for a name. Then choose photos already in Wayleaf, or add new
  ones by dragging them in or picking files. Copied in the background into the photo folder by year and month, matching the
  library's existing naming (`2026/07` or `2026/July`, asking once with an example if unclear). Days follow from the photos;
  for photos without a date, ask for a day (and let the picker show a "No date" list so undated photos can be added cleanly).
  "Trip from dates" becomes one of the ways in here.
- **Leave alone:** nothing already there is overwritten, moved or changed. A photo already present by content hash is reused
  and not copied. A half-copied file never keeps its final name. Say "Add photos", not "Upload".
- **Note in DECISIONS.md:** until now Wayleaf only read the photo folder. Now it may add new files to it, and only this way.
- **Check:** 500 files at once, an interrupted copy, a full drive, two files with one name, iPhone photos, and undated photos.

## Wave 2: Better trip recognition that asks instead of assuming

### [ ] 5. Library diagnostic report on "Your photos"

Before tuning trip clustering blindly on a 24,000-photo family library, collect safe counts from the real library.

- **Do:** a "Copy a report" button on the "Your photos" page. Counts only: photos, those without date or place, files that
  couldn't be opened by type, minutes for each step, and for each found trip its number, days, days without photos, photos
  with and without a location, and cameras. No names, places, dates, paths or pictures. Itamar pastes it back.
- **Check:** unit and browser test verifying the copied report contains only counts and never leaks paths, dates, places or
  names.

### [ ] 6. Trips that are really trips, and asking "Is this a trip?"

In a real family library, found trips hold unrelated photos, span empty days, and miss short outings. Smriti's `journeys`
module joins unlocated photos for up to 14 days, bridges 4 to 10 empty days, treats 40 km as home and 80 km as a day trip,
and assumes one traveller's camera.

- **Better detection:** add a Wayleaf layer over Smriti's journeys in a new module. Split a trip at two or more empty days in
  a row. Leave out unlocated photos unless they come from a camera seen on the trip that day. Find single-day outings closer
  to home (e.g. 30 km in Israel) when there are enough photos.
- **Ask instead of declaring:** borrow Smriti's "suggest and ask" approach. Present found candidates clearly as suggestions
  ("Is this a trip?" with Yes / Not a trip, plus Split and Join), remembering the person's choices so dismissed non-trips stay
  hidden and uncertain candidates aren't declared as trips prematurely.
- **Also:** a day without photos, words or tickets doesn't appear on a generated site, in any layout.
- **Leave alone:** Smriti's code, and trips already made.
- **Check:** synthetic libraries for each cause (unlocated bleed, empty gaps, 30 km day hike, two relatives in two places at
  once) plus verifying the two sample trips are still found and empty days stay off sites.

### [ ] 7. A walk through the whole app

Go through the app as someone who has never seen it, on the samples and on a synthetic library of 24,000 photos with messy
dates and places.

- **Look for:** pages without a way back, buttons with no visible effect, waits without progress, empty pages that don't say
  what to do, long lists that need search or year jumps, and technical words.
- **Do:** write the list in the pull request with screenshots, fix the small ones there, and add any larger ones to this
  file as tasks.
- **Check:** from every page, the first page is one click away, and everything works with the keyboard.

## Wave 3: Smriti's People, Faces, and Birthdays

Smriti's fork (`Itapit/photovault`) already includes face recognition (`FaceProcessor`), close-people scoring (`circle`),
"Same person?" suggestions (`same_person`), "Is this you?" (`circle::you_candidate`), and birthday detection from photos
(`circle::birthday_candidates`, stored in `person_marks.birthday`). All shared safely via `<photos>/.photovault`.

### [ ] 8. People tab, face scanning, and birthdays from photos

Two pull requests:

1. **People tab and birthday / merge prompts:** add a People tab to Wayleaf reading `faces`, `face_clusters`, `person_marks`
   and Smriti's `circle::standings` / `same_person` / `birthday_candidates`. Let the person browse recognized people, name or
   rename them, answer "Is this you?", "Same person?" and "Is <name>'s birthday <date>?" questions (saving through Smriti's
   own `face_repo` / `circle` functions so Smriti stays in sync), and see confirmed birthdays.
2. **Scan and rescan faces from Wayleaf:** add "Find faces" / "Scan faces again" controls on "Your photos" (and link from the
   People tab when no faces are scanned yet), powered by `FaceProcessor::process_photos`, with optional pinned and checked
   InsightFace model downloads in `src/ai/files.rs`.

- **Leave alone:** never overwrite existing Smriti names or groups unasked, never put a name on a site in this task, and never
  use Smriti's cloud GPU bridge.
- **Note in DECISIONS.md:** InsightFace's ready-made models are non-commercial; fine for a personal app, must be settled
  before Wayleaf is ever sold.
- **Check:** tests with faces and birthday patterns seeded into the index, verifying confirmations persist in `.photovault`
  and round-trip cleanly through Smriti's own functions.

### [ ] 9. People in trips, and optional names in captions

After 8. Use recognized people to make better trip stories.

- **In trip options:** "This trip is about" (ensure each chosen person appears if there is a good photo) and "Keep off the
  site" (exclude any photo with that person's recognised face, including cover, share image and home site, with a preview note
  that a face can be missed so check before publishing). Prefer photos without strangers in `choose` (`src/story/mod.rs`).
- **Optional names in captions:** per-trip switch, off by default, warning that anyone with the link can read the names.
  Uses only names the person typed (e.g. "Dana at the harbour"). Claude never gets a name (extend
  `claude_sees_only_approved_photos` in `tests/ai.rs`).
- **Check:** tests that a kept-off person never appears anywhere in the trip or home site, and with the name switch off no
  name appears in any site file.

## Wave 4: Hebrew sites, steerable captions, and visual/hardware upgrades

### [x] 10. Hebrew sites, all the way

A trip with a Hebrew title gets Hebrew dates and labels, but these are still English or backwards:

- the photo viewer's button names in `src/site/look/site.js` ("Previous photo", "Next photo", "Close");
- its arrows, arrow keys and swipes, which go left to right on a Hebrew page too;
- the home site (`src/site/look/home.html`): always `lang="en"`, with "trips", "photos" and "Where" in English. Make it
  Hebrew when `home_title` in Settings is Hebrew.

**Check:** extend `a_hebrew_trip_speaks_hebrew` in `tests/sites.rs`, and add a browser test that Left arrow goes to the next
photo on a Hebrew page and to the previous one on an English page.

### [ ] 11. A language for each trip

Give each trip a language setting in the editor (defaulting to the global setting for new trips, or following the title when
unset). Use it for the generated site, captions, auto-generated titles/day texts (`src/story/words.rs`), and "Fill in places
and times" (`from_facts` in `src/ai/captions.rs`), writing those in Hebrew too. Leave place names and user-written words
alone.

**Check:** tests for a Hebrew trip with an English title and vice versa, and backward compatibility with older `trip.json`.

### [ ] 12. Captions you can steer

- **Do:** let one photo's caption be written again from the photo panel. Skip photos that already have a model-written
  caption unless asked. Keep finished work when a Hebrew caption job is stopped (`with_local` in `src/ai/captions.rs`
  currently holds all English captions in memory until the end).
- **Leave alone:** only one model in memory at a time, and the person's own captions.
- **Check:** tests in `tests/ai.rs` for stopping halfway, a second run, and regenerating one photo.

### [ ] 13. Two new page layouts: magazine and diary

Two pull requests adding **Magazine** (large openings, pull quotes from day texts, uneven columns) and **Diary** (quiet,
word-led, few photos per page) to `src/site/look/`, `Shape`, `build_of`, and `src/story/shape.rs`. Check with 3 and 70
photos, all upright, no captions, long titles, Hebrew, and phone width.

### [ ] 14. Colours from the cover

Derive a site's accent colour from its cover photo automatically, maintaining at least 4.5:1 text contrast. Test with very
light, very dark, grey and saturated covers.

### [ ] 15. Learn the owner's taste

Call Smriti's `taste::learn` after the visual model runs, then (second PR) learn from photos swapped in and out in the editor
with a Settings switch and reset button. Only affects new picks.

### [ ] 16. A cover suggested by the large model

Offer a cover suggestion only with the large model (Gemma 4 12B), querying in three photo orders and suggesting only when at
least two agree. Never change the cover automatically.

### [ ] 17. Cameras with the wrong clock

For each camera in a trip, add a per-trip time shift with a preview, without touching photo files or Smriti's dates. Test
shifting across midnight and undoing it.

### [ ] 18. Use the graphics card when there is one

Offer llama.cpp's Windows Vulkan build as an optional, pinned and checked download. Detect GPU and VRAM, pick the model size
to match (`Computer` in `src/ai/local.rs`), and fall back cleanly to CPU if GPU start fails.

### [ ] 19. Try the medium and large caption models

Add Hebrew to `ui/e2e/portable.ts` and let `tests/real_models.rs` take a size. **Ask first** before downloading the 4.3 to
7.2 GB models and translators to the owner's computer. Record timing and quality in `PROGRESS.md`.

## Part 5: Parked, don't start

Keep Wayleaf local and Windows-first until the app itself is right. Start these only when Itamar says so.

### [ ] 20. The real Vercel

Write a five-step walkthrough to publish a sample trip, verify against real Vercel, fix any differences from `tests/publish.rs`,
and never log or copy the token.

### [ ] 21. Version 1.0

Set the version, write plain release notes, check `README.md`, and **ask first** before pushing the `v1.0.0` tag.

### [ ] 22. Linux and macOS support

Deferred while focusing on Windows. Revisit native folder dialogs, packaging and local-dev PowerShell/Linux instructions
once the Windows app is ready.

## Ideas that need Itamar's yes

Suggestions, not agreed plans. Don't start one without asking.

- **A password on a site.** Lock the pages and photos before they are uploaded, so that the address alone isn't enough.
- **"Try another look".** One button that makes the site again with the next best design, without naming templates.
- **Short clips.** A few silent seconds of video in a story. Videos were left out because one clip outweighs a site.
- **A printed book.** The same trip as a PDF for a photo book.

## Not now

- App interface in Hebrew. Itamar confirmed on 27 December 2026 that Wayleaf's own app stays English only, while generated
  sites support English and Hebrew.
- Another stack, or a phone app. Itamar decided on 27 December 2026 to keep Rust with a web page.
- Opening Wayleaf from a phone over the home network. Same decision.
- A signed Windows app: the certificate costs money every year.
- Letting a model design pages. It was tried, and the page looked generic.
