# To do

Reordered on 28 December 2026 after a review of pull requests 10 to 17. Claude does the work from here on. Read
[AGENTS.md](AGENTS.md) first.

**The order, and why.** First what can go wrong with the owner's own photos, then the dates and trips that the whole app
rests on, then people, then how special each site feels. Extras for the models come after that.

**Photos can always be read again** (Itamar, 28 December 2026). When Wayleaf or its models get better, the photos are read
again, all or in part (task 3). Write nothing that repairs or carries over what an older Smriti tagged. **Local models only for
now:** Claude and Vercel wait in part 6.

**How to work through it.** Take the first task that isn't ticked and has no open pull request or thread working on it. Read
the code it names, check that what it says is still true, and make a short plan. Build it with tests, look at the result in a
browser yourself, then open one pull request that also ticks the task here and updates PROGRESS.md.

**Every task is done when** its own check below passes, and so do these, as in `.github/workflows/test.yml`:

```
cd ui && npm run check && npm test && npm run build && cd ..
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd ui && npm run e2e
```

## Done

Icons and no style or shape choices (PR 10), "Your photos" and the Windows folder window (11), Hebrew sites all the way (12),
place names again and finer ones for Israel (13), the counts-only report (14), making a trip and adding photos (15), captions
one at a time (16), and a polish of every page (17). What the review found in them is in tasks 1 and 4.

## Part 1: Safe with a real library

### [ ] 1. "Add photos" on every drive, and after a failure

Found by trying it, not by the tests. All in `src/import.rs` and `ui/src/parts/AddPhotos.svelte`.

- **It can fail on an external drive.** The last step of a copy is `fs::hard_link`, and drives formatted as exFAT have no hard
  links. The way around it only runs for `ErrorKind::Unsupported`, but Windows answers "Incorrect function" (error 1), which
  Rust doesn't map to that, and Linux answers `EPERM`. With links refused, every import stops at its first new photo. Fall back
  for any error that isn't "already exists" or a full drive, and still never replace a file: claim the name with `create_new`,
  or on Windows use a move that refuses to replace. `fs::rename` replaces silently, so checking first isn't enough.
- **A failure or Stop strands photos.** With 40 photos of which the last can't be read, 39 were in the photo folder and none
  in the trip. Adding the 40 again made 39 second copies. Keep what was copied: scan and attach it even when the job ends
  early, and say how many are in and how many aren't. Check a file already at its destination by content before numbering it.
- **A photo without a date gets today's.** Smriti dates it by the file's time, which is when it was copied. The trip shows the
  chosen day, but the library says today, so it can turn up in a trip found today. Send the browser's `lastModified`, and set
  the copy's file time to the chosen day (or to `lastModified` when no day was asked for). Only ever on Wayleaf's own new copy.
- **The wrong reason.** Any error while reading files says "not supported photos", also a full drive or a file over 256 MB.
  Say what happened.
- **Check:** a test for each, with links refused (put the claim behind a small function that a test can make fail). Add
  adding a photo to `ui/e2e/portable.ts` and `src/import.rs` to the paths in `.github/workflows/windows.yml`, so it runs on
  Windows.

### [ ] 2. Light only, and Claude put away

- **No dark mode in the app.** Take out both `prefers-color-scheme: dark` blocks in `ui/src/app.css`, and set `color-scheme`
  to `light` there and in `ui/index.html`. Look for colours that only made sense in the dark. The trip sites are light already.
- **Claude out of sight.** Hide everything about Claude: the key in Settings, "Let Claude help with this trip" and its photo
  approval in `Captions.svelte`, and "Write with Claude" in `PhotoPanel.svelte`. Keep the code behind one switch that is off,
  which the server checks too, so nothing can be sent. A trip that already allowed Claude sends nothing either. The tests turn
  the switch on and keep running. Task 17 brings it back.
- **Check:** a computer set to dark shows the same light pages. With the switch off, no page says "Claude" and asking the
  server for Claude captions is refused.

### [ ] 3. Read photos again, in part or from the start

To stay: Itamar wants to use it from time to time, whenever the app or a local model gets better. On "Your photos", under one
heading, each with what it does, how long it may take, progress and Stop. A stopped one carries on later.

- **Look at the photos again:** what the visual model sees (scenes, likeness), done anew for every photo. Until now
  `Library::look` only does photos it hasn't done. Dates and places again and place names again are there already.
- **Faces again** joins with task 7, and **captions again** exists per trip. Give the page a list these can be added to.
- **Know what is out of date.** Keep in `library_meta`, under a `wayleaf.` key, which version of each step and model last went
  over the library. After an update that changes one, say "Wayleaf has learned to do this better" beside that choice, with a
  button. Never start hours of work unasked.
- **Start fresh:** everything from zero. Close the index, move `.photovault` whole to `.photovault-old-<date>` beside it, and
  read all photos again. Ask first, and say what is lost here and in the Smriti app: names given to faces, favourites and
  albums. "Go back" puts the old one in place again. Keep only the newest old one, after asking before removing another: it
  can hold an original that Smriti was in the middle of deleting, so look for `delete-*/original` and never remove those. If
  the folder can't be moved because the Smriti app has it open, change nothing and say so.
- **Trips stay as they are**, with their words, choices and covers. Every photo gets a new number, and `relink` in
  `src/trips/store.rs` swaps the cover and the approved photos one number at a time, so 1 to 2 and then 2 to 3 leaves the wrong
  photo: look each one up once instead. `caption-drafts.json` goes by number too: move the drafts along or drop them.
- **Check:** each choice on a small library, stopped halfway and carried on. Reading in part keeps favourites and named
  people. After a fresh start, wrong places are right, old small copies don't turn up as photos, a trip keeps its cover while
  the numbers overlap, and going back brings back the names.

### [x] 4. Dates that are only a guess

When a photo has no date of its own, Smriti uses the file's time (`date_taken_source` is `mtime`), often the day it was copied
or backed up. So "No date" is nearly always 0, the "No date" list is empty, and such photos land in whatever trip was going on
that day. This is a likely cause of the unrelated photos in the owner's trips. The tests missed it because they set
`date_taken` to NULL by hand, which a real scan hardly ever does.

- **Do:** treat `mtime` as no date in Wayleaf: in `Library::stats`, `photo_months`, `undated_photos`, `photos_between`, the day
  question when adding photos, and the photos of a found trip. `file_meta` (a date the camera or an editor wrote last) counts
  as a date, but a weak one. When the folder says year and month (`2019/07`), show that as a hint and offer it first when
  asking for a day. If the file's time falls in the folder's month, trust it.
- **The report:** `count_date_sources` in `src/report.rs` counts `exif_digitized` and `file_meta` as "none". Give
  each its own count, and add per trip how many photos only have a file time.
- **Leave alone:** Smriti's columns. Wayleaf reads them differently, it doesn't rewrite them.
- **Check:** a library made by a real scan of files without dates, not by editing the database. The two sample trips
  are still found.

## Part 2: Trips that are really trips

If Itamar has pasted a library report, its numbers are in PROGRESS.md: fit the limits below to them. If not, don't wait.

### [ ] 5. Better trips

After 4. Smriti's `journeys` joins unlocated photos for up to 14 days, bridges 4 to 10 empty days, treats 40 km as home and 80
km as a day trip, and assumes one traveller's camera.

- **Do:** a Wayleaf layer over Smriti's journeys, in a new module that everything reads (`Library::journeys`, `/found`, the
  report). Split a trip at two or more empty days in a row. Leave out unlocated photos unless they come from a camera seen on
  the trip that day. Find single days out closer to home (about 30 km in Israel) when there are enough photos.
- **Also:** a day without photos, words or tickets doesn't appear on a site, in any layout.
- **Leave alone:** Smriti's code, and trips already made.
- **Check:** a made-up library for each cause (unlocated photos, empty days, a hike 30 km away, two relatives in two places at
  once). Both sample trips are still found.

### [ ] 6. "Is this a trip?", and a home page for many

After 5. The first page lists every found trip as if it were certain, with no way to say no.

- **Do:** show them as suggestions, with "Make this trip" and "Not a trip", plus split and join. Remember the answers by the
  photos in them, so a dismissed one stays away after a new scan, and let the person see and bring back dismissed ones. Put
  the surest first. With years of trips, add search and a jump to a year.
- **A site feels made for its trip:** the found trip's name should say more than one town when it covers several.
- **Then look at everything with 24,000 photos:** a script that fills a library with that many messy photos (drawn small, not
  committed). Time the first page, "By month", the report and a scan with nothing new. Fix what takes over a second without
  showing progress, list the rest here as tasks.
- **Check:** an answer survives a new scan and a restart. Every page works with the keyboard and at phone width.

## Part 3: People

Smriti's fork (`Itapit/photovault`) already has face recognition (`FaceProcessor`), close-people scoring (`circle`), "Same
person?" (`same_person`), "Is this you?" (`circle::you_candidate`) and birthdays from photos (`circle::birthday_candidates`,
stored in `person_marks.birthday`), all in `<photos>/.photovault`.

### [ ] 7. People tab, face scanning, and birthdays from photos

Two pull requests, finding faces first:

1. **Find faces:** "Find faces" and "Look for faces again" on "Your photos", and on the People tab while it is empty, through
   `FaceProcessor::process_photos`, with the InsightFace models as an optional, pinned and checked download in
   `src/ai/files.rs`. Show progress, let it be stopped, and carry on where it stopped.
   Looking again sets `photos.face_rescan` to 1, Smriti's own way to look anew and keep every name and answer. Add it to the
   list from task 3, so that a better face model says so there.
2. **People tab:** everyone recognized, from `faces`, `face_clusters`, `person_marks` and `circle::standings`. The person can
   name or rename them, answer "Is this you?", "Same person?" and "Is <name>'s birthday <date>?" (saved through `face_repo`
   and `circle`), and see confirmed birthdays.

- **Leave alone:** names and groups the person confirmed, also when looking again (only a fresh start clears them). Never put a name on a site in this task,
  and never use Smriti's cloud GPU bridge.
- **Note in DECISIONS.md:** InsightFace's ready-made models are non-commercial; fine for a personal app, must be settled
  before Wayleaf is ever sold.
- **Check:** tests with made-up faces and birthday patterns: answers survive a restart and looking again.

### [ ] 8. People in trips, and optional names in captions

After 7. Use recognized people to make better trip stories.

- **In trip options:** "This trip is about" (ensure each chosen person appears if there is a good photo) and "Keep off the
  site" (exclude any photo with that person's recognised face, including cover, share image and home site, with a preview note
  that a face can be missed so check before publishing). Prefer photos without strangers in `choose` (`src/story/mod.rs`).
- **Optional names in captions:** per-trip switch, off by default, warning that anyone with the link can read the names.
  Uses only names the person typed (e.g. "Dana at the harbour"). Claude never gets a name, also once task 17 is done
  (extend `claude_sees_only_approved_photos` in `tests/ai.rs`).
- **Check:** tests that a kept-off person never appears anywhere in the trip or home site, and with the name switch off no
  name appears in any site file.

## Part 4: Sites that feel made for one trip

### [ ] 9. Colours from the cover

Derive a site's accent colour from its cover photo automatically, maintaining at least 4.5:1 text contrast. Test with very
light, very dark, grey and saturated covers.

### [ ] 10. Two new page layouts: magazine and diary

Two pull requests adding **Magazine** (large openings, pull quotes from day texts, uneven columns) and **Diary** (quiet,
word-led, few photos per page) to `src/site/look/`, `Shape`, `build_of`, and `src/story/shape.rs`. Check with 3 and 70
photos, all upright, no captions, long titles, Hebrew, and phone width.

### [ ] 11. A language for each trip

Give each trip a language setting in the editor (defaulting to the global setting for new trips, or following the title when
unset). Use it for the generated site, captions, auto-generated titles/day texts (`src/story/words.rs`), and "Fill in places
and times" (`from_facts` in `src/ai/captions.rs`), writing those in Hebrew too. Leave place names and user-written words
alone.

**Check:** tests for a Hebrew trip with an English title and vice versa, and backward compatibility with older `trip.json`.

## Part 5: Smarter, when the rest is right

### [ ] 12. Cameras with the wrong clock

For each camera in a trip, add a per-trip time shift with a preview, without touching photo files or Smriti's dates. Test
shifting across midnight and undoing it.

### [ ] 13. Learn the owner's taste

Call Smriti's `taste::learn` after the visual model runs, then (second PR) learn from photos swapped in and out in the editor
with a Settings switch and reset button. Only affects new picks.

### [ ] 14. Use the graphics card when there is one

Offer llama.cpp's Windows Vulkan build as an optional, pinned and checked download. Detect GPU and VRAM, pick the model size
to match (`Computer` in `src/ai/local.rs`), and fall back cleanly to CPU if GPU start fails.

### [ ] 15. Try the medium and large caption models

Add Hebrew to `ui/e2e/portable.ts` and let `tests/real_models.rs` take a size. **Ask first** before downloading the 4.3 to
7.2 GB models and translators to the owner's computer. Record timing and quality in `PROGRESS.md`.

### [ ] 16. A cover suggested by the large model

Offer a cover suggestion only with the large model (Gemma 4 12B), querying in three photo orders and suggesting only when at
least two agree. Never change the cover automatically.

## Part 6: Parked, don't start

Keep Wayleaf local and Windows-first until the app itself is right. Start these only when Itamar says so.

### [ ] 17. The Claude connection

Turn on what task 2 put away: captions by Claude, off by default, per trip, and only for photos approved one by one. Before
that, go through it once with a real key, and check that Settings says what it costs and what is sent.

### [ ] 18. The real Vercel

Write a five-step walkthrough to publish a sample trip, verify against real Vercel, fix any differences from `tests/publish.rs`,
and never log or copy the token.

### [ ] 19. Version 1.0

Set the version, write plain release notes, check `README.md`, and **ask first** before pushing the `v1.0.0` tag.

### [ ] 20. Linux and macOS support

Deferred while focusing on Windows. Revisit native folder dialogs, packaging and local-dev PowerShell/Linux instructions
once the Windows app is ready.

## Ideas that need Itamar's yes

Suggestions, not agreed plans. Don't start one without asking.

- **A password on a site.** Lock the pages and photos before they are uploaded, so that the address alone isn't enough.
- **"Try another look".** One button that makes the site again with the next best design, without naming templates.
- **Short clips.** A few silent seconds of video in a story. Videos were left out because one clip outweighs a site.
- **A printed book.** The same trip as a PDF for a photo book.

## Not now

- Dark mode in the app. Itamar decided on 28 December 2026 that it isn't needed as of now.
- App interface in Hebrew. Itamar confirmed on 27 December 2026 that Wayleaf's own app stays English only, while generated
  sites support English and Hebrew.
- Another stack, or a phone app. Itamar decided on 27 December 2026 to keep Rust with a web page.
- Opening Wayleaf from a phone over the home network. Same decision.
- A signed Windows app: the certificate costs money every year.
- Letting a model design pages. It was tried, and the page looked generic.
