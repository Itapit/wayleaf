# To do

Written on 27 December 2026, when `main` held everything up to pull request 8, and reordered the same evening after Itamar
tried the app on a family library of 24,000 photos. For a coding agent that hasn't seen this project: read
[AGENTS.md](AGENTS.md) first.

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

## Part 1: What Itamar found first

One setup task, then what Itamar noted while using the app on 27 December 2026. These come before everything else.

### [ ] 1. Build and test on Windows

First, because the tasks after it need it. The tests have only ever run on Linux. The Windows workflow builds the app and
uses it, but doesn't run `cargo test`.

- **Do:** get the build, `cargo test` and `npm run e2e` going on the owner's Windows computer, and write the exact steps for
  PowerShell in PROGRESS.md. `scripts/get_assets.sh` needs Git Bash. Fix tests that assume Linux paths or programs.
- **Leave alone:** what the tests check. iPhone photos need the `heic` feature and libheif, which the workflow sets up; day to
  day work doesn't need them.
- **Check:** a fresh clone passes everything by following only the written steps.

### [ ] 2. Place names done again, and the finer ones for Israel

Itamar's library was indexed by the older Smriti, and still has its wrong countries and big-city names. Smriti 0.7.0 fixes
them, but two parts of that fix live in Smriti's desktop app, not in the library Wayleaf uses, so here they never run:

- naming every photo again when the rules changed (`backfill_if_needed` in `src-tauri/src/commands/geocoding.rs`);
- fetching the list of villages for Israel (`ensure_detailed_country` in `src-tauri/src/commands/places.rs`). Without it
  photos there are named after bigger towns. `Library::name_places` leaves Israel to the index, so nothing corrects them.

**Do:** port both to `src/engine.rs` with Smriti's public functions (`GEOCODING_VERSION`, `places::fetch_country`,
`GeocodingService::with_places`). Use the same `geocoding.version` key and value in `library_meta`, so the two apps agree. Run
it by itself after a scan, once, with progress, and carry on after a stop. Trips already made get the new names too, except in
words the person wrote.

**Leave alone:** dates, coordinates, favourites and people. Back up the index first, as `Library::open` does.

**Check:** a test library with wrong names and an old version gets the right ones, once. Add the GeoNames download to the
table in the README of what leaves the computer: it asks for a whole country's list and sends nothing about the photos.

### [ ] 3. A page for the photos, with a way back

The photo count at the top opens the first-run folder page, which has no way back at the top, only a Cancel under the list.

- **Do:** make a page called "Your photos". It shows the folder, how many photos there are, how many have no date or no place,
  and when Wayleaf last looked. Its buttons: look for new photos, name the places again, read dates and places from all photos
  again, and choose another folder. Each says what it does and how long it may take, shows progress and can be stopped. Every
  page gets the same way back in the same corner.
- **Where:** `ui/src/pages/Setup.svelte`, `Home.svelte` and `App.svelte`, and `src/api/library.rs`. Reading again means
  clearing `metadata_extracted` in the index for photos whose files are there now.
- **Leave alone:** named people, favourites and trips, whatever is read again.
- **Check:** a browser test that opens the page from the count and comes back, and one that reads all again and still has a
  favourite and a named person.

### [ ] 4. Choose the folder with Windows' own window

- **Do:** a main button, "Choose a folder", that opens the Windows folder window, in front of the browser. The program runs on
  the same computer, so it can. Keep the list inside the app as a second way, and for Linux.
- **Say it kindly:** the label "Already indexed by Smriti" becomes "Ready to open in Wayleaf". No page says "index", "scan" or
  "Smriti"; look through every text in `ui/src` and the job steps in `src/engine.rs`. The licences and the README keep
  crediting Smriti.
- **Check:** cancelling the window changes nothing, and a second click doesn't open a second one. Try Hebrew folder names and
  a whole drive.

### [ ] 5. A settings button that looks like settings

The `gear` in `ui/src/parts/Icon.svelte` is a circle with eight rays, which is a sun. Draw a real gear. Then look at every
other icon at the size it is used, light and dark, and fix any that could be taken for something else. Undo and redo use the
`refresh` arrow, so give them their own.

**Check:** screenshots of all icons, large and at their real size, in the pull request.

### [ ] 6. Take the style and page shape choices away

Itamar wants a site to feel made for its trip, not picked from templates.

- **Do:** remove "Style" and "Page shape" from the trip's options (`ui/src/parts/TripPanel.svelte`) and the "Page shape"
  button and its previews from the preview page. Wayleaf goes on choosing both by itself. Stop making the previews in
  `site::build`, which also makes sites quicker, and remove what only they used. Take the words "template", "style" and "page
  shape" out of the app and the README's description of it.
- **Leave alone:** the choosing itself (`src/story/style.rs`, `src/story/shape.rs`), and what an older trip has saved, which
  still counts. Don't claim that an AI designed the page.
- **Check:** no page of the app offers or names either one. Update the browser tests that used them.

### [ ] 7. Trips that are really trips

In a real family library, found trips hold photos that have nothing to do with each other, run across days with no photos, and
miss short outings. Place names are not the cause: Smriti's `journeys` module uses only times and coordinates. From reading
its code, these are the likely causes, still to be confirmed with the report below:

- photos **without a location** join any trip that is going on, for up to 14 days after the last located one, so pictures
  received in a chat or taken by relatives at home get in;
- a trip survives up to 4 days without located photos, or 10 when the same people are on both sides;
- a day trip counts only from 80 km, and "home" reaches 40 km, which is a lot in Israel;
- a family backup mixes several people's cameras, and the code expects one traveller.

Two pull requests:

1. **A report.** A "Copy a report" button on the photos page. Counts only: photos, those without date or place, files that
   couldn't be opened by type, minutes for each step, and for each found trip its number, days, days without photos, photos
   with and without a location, and cameras. No names, places, dates, paths or pictures. Itamar pastes it to you.
2. **Better trips.** A layer of Wayleaf's own over Smriti's journeys, in a new file. Split a trip at two or more days in a row without photos.
   Leave out photos with no location unless they come from a camera that was on the trip that day. Find outings of a single
   day, also closer to home, when there are enough photos. On the page of found trips, let the person hide one that isn't a
   trip, join two, or split one, and remember it.

**Also:** a day without photos, words or tickets doesn't appear on the site, in any shape. Today it is an empty section.

**Leave alone:** Smriti's code, and trips already made.

**Check:** made-up libraries for each cause above, a day hike 30 km from home, and two relatives in two places at once. The
two sample trips are still found.

### [ ] 8. Make a trip yourself, and add photos to it

- **Do:** a "New trip" button on the first page that asks only for a name. Then choose photos already in Wayleaf, or add new
  ones by dragging them in or picking files. They are copied in the background into the photo folder by year and month, like
  the rest, and join the trip. The days follow from the photos; for photos without a date, ask for a day. "Trip from dates"
  becomes one of the ways in here.
- **Where the copies go:** match the folder names the library already uses (`2026/07` or `2026/July`). Ask once and show an
  example if that isn't clear.
- **Leave alone:** nothing that is already there is overwritten, moved or changed. A photo that is there already, by content,
  is used and not copied. A half-copied file never keeps its final name. Nothing goes to the internet: the page and the
  program are on the same computer, so say "Add photos", not "Upload".
- **Note in DECISIONS.md:** until now Wayleaf only read the photo folder. Now it may add new files to it, and only this way.
- **Check:** 500 files at once, a cable pulled halfway, a full drive, two files with one name, iPhone photos, no date.

### [ ] 9. A walk through the whole app

Itamar's words: the interface is "missing tons of stuff". Go through it as someone who has never seen it, on the samples and
on a made-up library of 24,000 photos with poor dates and places.

- **Look for:** pages without a way back, buttons with no effect you can see, waits without progress, empty pages that don't
  say what to do, lists too long to use (search and years for found trips), and words a grandparent wouldn't know.
- **Do:** write the list in the pull request with a screenshot of each, fix the small ones there, and add the larger ones to
  this file as tasks.
- **Check:** from every page, the first page is one click away, and everything also works with the keyboard.

## Part 2: Words and languages

### [ ] 10. Hebrew sites, all the way

A trip with a Hebrew title gets Hebrew dates and labels, but these are still English or the wrong way round:

- the photo viewer's button names in `src/site/look/site.js` ("Previous photo", "Next photo", "Close");
- its arrows, arrow keys and swipes, which go left to right on a Hebrew page too;
- the site with all trips (`src/site/look/home.html`): always `lang="en"`, with "trips", "photos" and "Where" in English.
  Make it Hebrew when its own name (`home_title` in Settings) is.

**Check:** extend `a_hebrew_trip_speaks_hebrew` in `tests/sites.rs`, and add a browser test that the left arrow key goes to
the next photo on a Hebrew page and to the previous one on an English page.

### [ ] 11. A language for each trip

The language of captions is one setting for all trips, while a site's language follows its title. So a Hebrew trip gets
English captions unless Settings is changed first. The titles and day texts Wayleaf writes (`src/story/words.rs`) and
"Fill in places and times" (`from_facts` in `src/ai/captions.rs`) are always English.

- **Do:** give a trip a language, chosen in the editor. Unset, it follows the title as now. Use it for the site, the captions
  and the words made from facts, and write those in Hebrew too. Keep the setting as the default for new trips.
- **Leave alone:** place names, which stay as the index has them, and every word the person wrote.
- **Check:** tests for a Hebrew trip with an English title and the other way round, and that a `trip.json` from before still
  opens.

### [ ] 12. Captions you can steer

- **Do:** three things. Let one photo's caption be written again from the photo panel. Leave captions a model has already
  written alone unless asked: today "Write them on this computer" does them all again. And keep finished work when a Hebrew
  job is stopped: `with_local` in `src/ai/captions.rs` saves nothing until every photo is described in English, so stopping
  before the translation loses it all.
- **Leave alone:** only one model in memory at a time, and the person's own captions.
- **Check:** `tests/ai.rs` has a stand-in for the model. Test a job stopped halfway, a second run, and one photo.

### [ ] 13. Try the parts of the AI nobody has run

Hebrew captions have never run on Windows. The medium and large caption models have never run inside the app.

- **Do:** add Hebrew to `ui/e2e/portable.ts`, and let `tests/real_models.rs` take a size. Run each size on the drawn samples
  where there is memory for it (the large one wants 24 GB). The downloads are 4.3, 6.1 and 7.2 GB, plus 2.5 or 7.3 GB for
  Hebrew: **ask first** before downloading them to the owner's computer.
- **Check:** a table in PROGRESS.md with size, computer, seconds for each caption, and how many of the captions were usable.

## Part 3: New features

### [ ] 14. People: who the trip is about, and who stays off

Smriti finds faces, groups them by person and keeps names, all on the computer. Wayleaf doesn't start that scan or use names.
It does already prefer sharp faces and small groups if Smriti scanned the folder. Make this three pull requests:

1. **Read what is there.** Show the people Smriti already knows in the trip's options. Tables `faces` and `face_clusters`.
2. **Use it.** "This trip is about": each chosen person appears if there is a good photo. "Keep off the site": no photo with
   that person's recognised face gets on, and the preview says that a face can be missed, so look before publishing. Prefer
   photos without strangers. `choose` in `src/story/mod.rs` does the picking.
3. **Find faces from Wayleaf**, started from the photos page, for a library Smriti hasn't gone through:
   `FaceProcessor::process_photos`. The models become an optional, pinned and checked download like the others in
   `src/ai/files.rs`.

- **Leave alone:** Smriti's names and groups. Never put a name on a site in this task. Never use Smriti's cloud GPU bridge.
- **Note in DECISIONS.md:** the face finder comes from InsightFace, whose ready-made models are for non-commercial use. That
  is fine for a personal app and must be settled before Wayleaf is ever sold.
- **Check:** tests with faces put in the index by hand, including that a person kept off is also not the cover, the shared
  picture, or on the site with all trips.

### [ ] 15. Names in captions

After 14. "Dana at the harbour", using only names the person typed.

- **Do:** a switch for each trip, off by default, that says anyone with the link can read the names.
- **Leave alone:** Claude never gets a name. Add that to `claude_sees_only_approved_photos` in `tests/ai.rs`.
- **Check:** with the switch off, no name is anywhere in the site's files.

### [ ] 16. Two new page shapes: magazine and diary

Four of about eight planned shapes exist. **Magazine** has large openings, pull quotes from the day texts and uneven columns.
**Diary** is quiet and led by words, with few photos on a page. Two pull requests.

- **Where:** a template and a style sheet in `src/site/look/`, a `Shape` in `src/trips/mod.rs`, `build_of` in
  `src/site/mod.rs`, a rule in `src/story/shape.rs`, and its name in `ui/src/lib/api.ts`.
- **Aim:** someone who sees two shapes side by side takes them for two designers' work, not one page in two colours.
- **Check:** `every_shape_shows_the_whole_trip` covers it. Look at it yourself with 3 photos and with 70, all upright, no
  captions, very long titles, in Hebrew, and on a phone.

### [ ] 17. Colours from the cover

A site takes its accent colour from its cover photo, by itself, so that no two trips look alike. Work it out when the site is
made, and keep text readable (contrast of at least 4.5 to 1).

**Check:** a test for contrast with very light, very dark, grey and strongly coloured covers.

### [ ] 18. Learn the owner's taste

Smriti can learn which photos someone likes from favourites and deleted photos (`services::taste`), and its picking already
counts that score. Wayleaf never asks it to learn.

- **Do:** first call `taste::learn` after the visual model has run. Then, as a second pull request, let the photos swapped in
  and out in the editor count as well, kept in Wayleaf's own data. Settings gets a switch and a way to forget it all.
- **Leave alone:** picks in trips that already exist. Only new picks change.
- **Check:** with the same photos and a taste for one kind, the picks move towards it, and without a taste they are as before.

### [ ] 19. A cover suggested by the large model

In a test, Gemma 4 12B chose the same cover with the photos in three different orders, while the smaller E4B took whichever
photo came first. So offer this only with the large model, as a suggestion among the best ten, never as an automatic change.

**Check:** ask in three different orders, and suggest only when at least two answers agree.

### [ ] 20. Photos with no date, and cameras with the wrong clock

Photos without a date can't be added to a trip, because the picker lists photos by day. A camera set to the wrong time puts
its photos in the wrong place in the story.

- **Do:** a "No date" list in the picker, for adding a photo to a chosen day. And for each camera in a trip, a time shift with
  a preview, kept in the trip.
- **Leave alone:** the photo files and Smriti's dates.
- **Check:** a shift moves photos between days correctly and can be undone.

### [ ] 21. Use the graphics card when there is one

The caption models run on the processor only. Wayleaf should fit the computer it is on, and a card can be several times
faster.

- **Do:** offer llama.cpp's Vulkan build for Windows as an optional, pinned and checked download. Detect the card and its
  memory, pick the size to match (`Computer` in `src/ai/local.rs`), and fall back to the processor if the card fails.
- **Check:** tests for choosing with no card, a small one and a large one, and that a failing start falls back.

## Part 4: Parked, don't start

Itamar wants to keep Wayleaf on the computer only, until the app itself is right. Don't work on publishing or test it, and
don't remove it either. Start these only when Itamar says so.

### [ ] 22. The real Vercel

Publishing has only been tested against a stand-in (`tests/publish.rs`).

- **Do:** write Itamar a five-step list that publishes a **sample** trip: make a token, paste it in Settings, publish,
  change a caption and publish again, take it down. Fix whatever differs from the stand-in, and correct the stand-in to
  match.
- **Leave alone:** the token. It goes from Itamar into Settings and nowhere else, never into a chat, a file or a log.
- **Check:** Itamar opens the published sample on a phone, and it is gone after taking it down.

### [ ] 23. Version 1.0

- **Do:** once Itamar likes the app and publishing works, set the version, write release notes in plain words, and check the
  README against the app.
- **Ask first:** pushing the `v1.0.0` tag, which builds the Windows zip and drafts a release for Itamar to publish.

## Ideas that need Itamar's yes

Suggestions, not agreed plans. Don't start one without asking.

- **A password on a site.** Lock the pages and photos before they are uploaded, so that the address alone isn't enough.
- **"Try another look".** One button that makes the site again with the next best design, without naming templates.
- **Short clips.** A few silent seconds of video in a story. Videos were left out because one clip outweighs a site.
- **A printed book.** The same trip as a PDF for a photo book.

## Not now

- Another stack, or a phone app. Itamar decided on 27 December 2026 to keep Rust with a web page.
- Opening Wayleaf from a phone over the home network. Same decision.
- A signed Windows app: the certificate costs money every year.
- Letting a model design pages. It was tried, and the page looked generic.
