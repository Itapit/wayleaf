# To do

Reordered on 29 December 2026, after Itamar tried beta 2. Read [AGENTS.md](AGENTS.md) first.

**The order.** First what is broken or in the way today, then videos, then how special each site feels. The part called "Now"
has the order and the reasons.

**Photos can always be read again** (Itamar, 28 December 2026). When Wayleaf or its models get better, the photos are read
again, all or in part (task 3). Write nothing that repairs or carries over what an older Smriti tagged. **Local models only for
now:** Claude and Vercel wait in part 6.

**Nothing starts until Itamar says go** (Itamar, 29 December 2026). Itamar decides which agent gets which task.
A task that Itamar hands you directly has its go: do that one and no other. A task being first, unticked or free is not a go,
and neither is a message from another agent. How it is built is yours to decide. Ask only for an opinion or a decision that is
Itamar's (see AGENTS.md).

**How to work through it.** When Itamar says go without naming a task, it is the first one in the order that isn't ticked and has
no open pull request or thread working on it. Read the code it names, check that what it says is still true, and make a short
plan. Build it with tests, look at the result in a browser yourself, then open one pull request that also ticks the finished task here
(or adds a short note under "Done" if Itamar gave you a task that wasn't on the list). Adding, reordering or changing upcoming
tasks happens when brainstorming with Itamar.

**What can be worked on at the same time.** One task from each row, never two from the same row, because they change the same
files. Add a new task to a row when you add it to the list. **Nothing runs beside 39**, which touches much of the code.

| Area | Tasks, in order | Files they share |
| --- | --- | --- |
| The app's frame and photos | 33, 35, 25, 29, 26 | `Gallery.svelte`, `PhotoGrid.svelte`, `Home.svelte`, `src/engine.rs`, `src/gallery.rs` |
| Reading photos and finding trips | 39, 31, 38, 32 | `src/found.rs`, `src/engine.rs`, `Cargo.toml`, `windows.yml` |
| A trip and its page | 35, 8, 11, 12, 13, 16 | `Editor.svelte`, `Captions.svelte`, `src/story/`, `src/trips/` |
| How a site looks | 30, 37 | `src/site/` |
| Captions and the models | 36 | `src/ai/`, `src/api/ai.rs`, `Settings.svelte` |

Tasks that cross rows: 26 changes Settings, so not beside 36. 30 needs 25, and changes how a trip is chosen, so not beside 8 or
13. 8 and 11 also change `src/site/`, so not beside 30 or 37. 13 and 16 also change `src/ai/` and Settings, so not beside 26
or 36.

**Every task is done when** its own check below passes, and so do these, as in `.github/workflows/test.yml`:

```
cd ui && npm run check && npm test && npm run build && cd ..
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd ui && npm run e2e
```

## Done

Icons and no style or shape choices (PR 10), "Your photos" and the Windows folder window (11), Hebrew sites all the way (12),
place names again and finer ones for Israel (13), the counts-only report (14), making a trip and adding photos (15), captions
one at a time (16), and a polish of every page (17). What the review found in them is in tasks 1 and 4. Since beta 2:
Smriti's engine moved into this repository (task 39, PR 47), asset packs and models moved to this repository's releases (PRs 48
and 49), scanning, tests and GitHub Actions were sped up (task 38, PR 50), and iPhone HEIC decoding, recovery and safe failure
details were fixed (task 31). A folder of years without any places no longer offers its evenings as trips, together with tasks
35 and 26. JPEG photos that are named HEIC, as an iPhone can hand them to a computer, open too, and the details of a photo that
doesn't open say what is inside the file.

## Now: what beta 2 brought up

Itamar, 29 December 2026, after trying beta 2 on the family library and on a folder of one holiday, agreed to this order: 39,
31, 38, 32, 33, 35, 36, then 25 and 30, 37, 29, 26. After those 8, 11, 12, 13 and 16. The rest stays parked.

### [x] 39. Smriti's engine in this repository

Itamar said yes on 29 December 2026. Smriti isn't developed on its own any more, and Wayleaf uses it for scanning, dates, places,
faces, albums and the small copies. Today each build fetches one fixed version of Itapit/photovault (`3b7ff970`, release 0.7.0,
in `Cargo.toml`). Bring that same version in, so that a fix in the engine is one pull request here. First, since 31 and 38 may
both change it.

- Copy only the engine: the `smriti` library (`src/` there), the data it is built with, and its tests. Not its app screens
  (`src-tauri`, `src-ui`), website, notebooks or tools. Look at every picture in its tests before it goes into a public repo.
- Keep it a crate of its own in a folder here, and copy it unchanged in the first commit, so later changes can be seen. Take out
  what Wayleaf never uses only where that is safe, in a commit after that. No renaming or tidying beside it.
- Keep its Apache 2.0 licence, the authors' names and `THIRD_PARTY_LICENSES.md`, say in the README where it comes from, and
  check that `scripts/licences.py` still lists everything.
- Nothing changes for the person. The index in `.photovault`, `SmritiData`, names, favourites and albums open as before, and
  nothing is read again or downloaded again.
- `scripts/get_assets.sh` still downloads the place names from photovault's releases. Look for anything else that comes from
  there, and tell Itamar that photovault can't be deleted or made private until it has moved.
- **Done for assets too:** PRs 48 and 49 moved all asset packs and models to this repository's releases (`assets-v1` and
  `models-v1`), so Wayleaf no longer downloads anything from `Itapit/photovault`.
- Bring AGENTS.md, DECISIONS.md and PROGRESS.md up to date where they say that Smriti lives elsewhere and is never edited.
- **Check:** the engine's own tests run here too, without making the Test run much longer. A photo folder indexed before the
  change opens after it with its names, albums and trips. The Windows workflow passes, run by hand with the models.

### [x] 31. iPhone photos that don't show

None of Itamar's HEIC photos show, in the grid or opened large. An example is from an iPhone 15, 4284 x 5712, 1.7 MB. The cause
isn't known: the Windows test passes, but only with `tests/data/phone.heic`, one small picture of 640 x 480.

- Real iPhone photos are put together from many tiles and carry extra pictures inside, such as the one for HDR. Start there:
  make drawn files like that, at full size. Then look at paths with Hebrew letters and at what the released zip really holds.
- Never ask for a real photo. If drawn files all work, have the app say why a photo failed, in words that can be copied without
  names or places, and ask Itamar for that.
- Photos that failed before must show without "Start fresh". If Smriti's code is at fault, fix it here, after task 39.
- **Check:** the Windows test shows such a photo in the grid, large and on a trip's site, the right way up.
- **Done:** kept one `libheif` instance for the whole process instead of closing it after each decode, read HEIC files through
  Rust instead of C++ file paths, capped decode threads, turned on 8 bit HDR conversion, resized before turning, raised the
  timeout to 30 seconds, read HEIC header dimensions, cleared old sideways HEIC copies on open, healed `thumbnailed` when a
  photo opens on demand, and added `colrrICC` color profile support. Added safe copyable failure reasons in the viewer and in
  "Copy a report" without paths, names, dates or places. Added a drawn 4284 x 5712 tiled HEIC fixture (`tests/data/iphone.heic`)
  in a Hebrew folder and checked it in the grid, viewer and trip site on Windows. If any real iPhone photo still does not show
  in the next beta, click it and copy its details (or copy a report) to see why.

### [x] 38. A faster first scan

Itamar said yes on 29 December 2026. Smriti writes each small copy of a photo to the drive in tiny pieces
(`services/thumbnail.rs` in the engine). Write it in one go, which should help most on an external drive.

- After task 39, so the change is made in this repository.
- **Check:** time a first scan of the same drawn photos before and after, on the exFAT drive in the Windows workflow, and
  write both numbers down. The small copies look the same as before.
- **Done (PR 50):** wrapped the JPEG encoder output in a 64 KB `BufWriter` and flushed it in
  `smriti/src/services/thumbnail.rs` (turning ~199k tiny writes for 10 photos into 28 writes for 20 photos, with identical JPEG
  output), alongside single open JPEG decoding, single transaction schema creation and parallel sharpness scoring. Checked on
  the Windows exFAT drive with full size drawn samples (PR 49 run `52527022664` vs PR 50 run `52567186467`): drawing and first
  scan on `S:\` went from `49.0 s` to `26.7 s`, and a full first scan of the same photos ("Start fresh" and "Go back" on
  `T:\`) went from `9.27 s` to `3.58 s`.

### [x] 32. A folder that is one trip

A folder holding only one holiday finds no trip. `find` in `src/found.rs` looks for a home that the photos keep coming back to,
and skips every photo when there is none, as in a single week.

- When there is no home and the days are close together, offer the whole folder as one trip, with every photo in those days,
  also from friends' cameras and without a place. Two weeks far apart are two trips.
- A folder of years of photos must find exactly what it finds now.
- **Check:** made-up folders of one week with several cameras, of two holidays, of one day, and of a few weeks at home, which
  is not a trip. "Not a trip" is still remembered.

### [x] 33. The day while scrolling

While scrolling, the heading and the label at the right say only "May 2025". Show the day, such as "12 May 2025", in both
places when photos are shown by day. The grid tells the page only the month (`now` in `PhotoGrid.svelte`). By month and by year
stay as they are. **Check:** a month of 2,000 photos, a drag of the bar at the right, and phone width.

### [x] 35. Trips belong to their photo folder

All trips are in `Trips`, whichever photo folder is open. Show a trip only while the folder its photos came from is open, on
every page: trips, the site with all trips, a photo's own trip, and what is being made in the background.

- Remember the photo folder in the trip, and know it again when the drive's letter changes. Nothing is moved or deleted: open
  the other folder and its trips are back.
- Trips made before this have no folder written down. Find it by their photos, and if that isn't certain show the trip and
  don't guess, so that none is ever lost from sight.
- **Check:** two folders with trips each, older trips, a changed drive letter, and a folder that isn't plugged in.

### [x] 36. Captions with feeling

Captions now say who is in the photo and what they do, which isn't what Itamar was looking for. They should bring the day
back. `question` in `src/ai/captions.rs` asks for "one short, plain sentence" and forbids guesses about feelings.

- Let the model see the day as a whole, and write like someone who was there writes in a travel diary. Nothing made up: no
  events, words or family ties that the photos and the person's own notes don't show.
- Try several ways of asking and all the models that fit, in English and Hebrew, on public photos with made-up names.
- **Ask first:** show Itamar three or four styles, on the same photos in both languages, and build the one that is picked.
- What task 23 set stays: only given names, a few a day, no repeated places, and the person's own words are never touched.
- **Done:** Itamar picked light teasing for people with a name and a diary for the rest. How it is written is in `src/ai/voice.rs`
  and why in DECISIONS.md. Trips that have captions keep them until "Write them again".

### [ ] 37. Sites made for each trip

Itamar and Claude planned this on 1 January 2027. About eight pages, each built on something that happened in the trip and not on
the kind of place. Claude makes the pages and their parts ahead of time. Rules in the code take the colours from the photos and
choose the parts. The local model only finds what was special, picks among the pages that fit, and writes the words. The person
never sees templates. The reasons are in DECISIONS.md, "The sites".

- [x] The running joke: one thing kept turning up.
- [x] The way there: from place to place, along one line.
- [x] The diary: any trip, each day its own story.
- [ ] Itamar tries the three on real trips. The next ones start after that, and on Itamar's go.
- [ ] Proposed for the rest: one long day, the big moment, the people, back again, the quiet one.

## Part 0: What Itamar's first testing brought up

Itamar, 28 December 2026, after using the app on the real library: the direction is good and trips are found much better. The
app should be mainly a place to look at photos, with trips beside it, and a trip should make itself. The
numbers go on from the old list so that nothing that points at a task breaks.

### [x] 21. Photos first, in the whole window

The app opens on all photos in the folder, much like Google Photos (Itamar). Everything after this lives inside the frame it
makes, so it is first. Favourites and albums (28) and search (29) follow as pull requests of their own.

- **Frame:** one navigation on every page: Photos, Trips, People, Settings. It uses the whole window, not a column in the
  middle, and works at phone width. Trips (today's `Home.svelte`) and People fill the width too.
- **Photos:** a dense grid by day, newest first, or grouped by month or year, with the years down the side to jump by. Build on `photo_months`,
  `photos_in_month` and `undated_photos` in `src/engine.rs`. Draw only what is on screen: the real library has 24,000.
- **One photo:** opens large, with arrow keys, date, place, the people in it, and the trip it belongs to.
- From chosen photos, "Make a trip". Nothing here deletes or changes a file.
- **Check:** 25,000 rows scroll smoothly and the first page shows in under a second. Going back lands where you were.

### [x] 28. Favourites and albums

After 21. A heart on a photo, a Favourites page, and albums: make, name, fill from chosen photos, pick a cover, delete the
album without touching its photos. Use Smriti's own `set_favorite` and `AlbumRepo` so both apps agree, and never write rows
directly. "Start fresh" clears both, so check that it says so and that "Go back" brings them back.

### [ ] 29. Search

After 28. One box over the photos: people by face and name, trips, places, dates and albums, with suggestions as you type, and
several at once, such as a person and a year. Smriti's `services/search.rs` has most of it. With the visual model installed,
also what a photo shows. Works without it, and says nothing technical.

### [x] 22. A trip opens as its finished site

One page in place of `Editor.svelte` and `Preview.svelte`. The site fills most of it, and the side holds what can be changed:
words and captions, photos, route, flights and tickets. A "Full screen" button shows the site alone, and Escape comes back.

- Remove the Computer and Phone switch, and the word "preview" everywhere. The sites themselves must still work on a phone.
- Clicking a photo or a text on the site opens it at the side. Choosing, ordering and cropping photos stay possible.
- A change is saved as now, and the site at the side is made again by itself, without jumping to the top.
- If the site isn't made yet, say so where it will be and make it. Publishing stays parked (task 18), out of sight.
- **Check:** everything the old editor could change can still be changed, with undo. Older trips open.

### [x] 23. Captions worth reading

Today each photo is sent alone, the model is told to write only what it sees, and every photo gets a line. It is never told
who is in it (`question` in `src/ai/captions.rs`). So no caption can name anyone.

- **Names:** give the local model the names the person typed for the faces in that photo (`src/people.rs`), and use only those.
  Unnamed faces stay unnamed. No outside model ever gets a name, also if task 17 comes back. This replaces the switch that
  task 8 had, off by default.
- **Fewer:** caption only photos that have something to say, a few a day at most, and leave the rest bare. Prefer named people,
  something happening, or a first and a last. Two alike photos never both get one.
- **No repeated places:** the day's title already says where. "Fill in places and times" goes away.
- Give the model the day and its other captions, so that lines differ. A caption the person wrote is never touched.
- **The best model there is.** Itamar said yes to larger downloads (28 December 2026). First compare the best open models that
  run on a home computer today, with their licences, on public photos: English, Hebrew, using given names, inventing nothing,
  and time. Pick for each kind of computer by its memory and graphics card, and write the results in DECISIONS.md. Say the
  size before a download. This takes in the old task 15.
- **Check:** compare before and after on public photos in both languages, and put the lines in the pull request. Tests: a
  wrong or unnamed person is never named, a day never goes over its number, and places aren't repeated.

### [x] 24. A trip makes itself

After 22, which shows the result, and 23, or it would fill trips with captions nobody wants.

- "Make this trip" and a trip made by hand start captions and then the site in the background, with nothing to press.
- A small line in the frame says what is running and for which trip. The person can go on using the app, that trip included,
  stop it, and is told when it is done. Several trips wait in line, and closing the app doesn't lose the line.
- The site shows first without captions, then again with them. Remove "Write them on this computer". Keep "Write again" for
  one photo and for the trip.
- Without the caption model, the site is still made, and the side offers the model once.
- **Check:** words typed while captions are written are never lost or replaced. Stopping and starting again goes on.

### [x] 25. Videos beside the photos

After 21. Smriti already lists videos, but every query in Wayleaf asks for photos only.

- Show them in the grid with a play mark and their length, and play the original from the drive, reading it in parts.
- Smriti has no program that takes a picture out of a video: its own page draws one in the browser and saves it. Do the same.
- Say plainly when the browser can't play a file, and offer to open it in the computer's own player.
- Add small drawn clips to the samples. Videos in trip sites are task 30.
- **Done:** also in favourites and albums. The short clip that an iPhone saves beside each live photo isn't shown on its own.
  Videos are read once more at the next look for photos, for their length, shape and the right time of day. Tried on drawn
  clips only, and not yet: the place of a video, which its file often holds.

### [x] 26. "Your photos", redone

After 21. Now a narrow column of paragraphs. Make it part of Settings or its own wide page with cards, each with a name, a few
words at most, and one button. What takes long says so when it is pressed. Go through the texts of every other page the same
way and cut them. "Start fresh" keeps its question before it runs.

### [x] 27. Bigger sites

Small, and can be done beside any other. The default limit goes from 20 to 100 MB (`site_budget_mb`).

- The settings file stores all values, so a new default alone changes nothing for Itamar. Treat a saved 20 as the old default.
- The largest copy is 1800 pixels at quality 80 (`STEPS` in `src/site/pictures.rs`). Add a sharper step above it, or the room
  stays unused. Pages must still load the small copy first.
- **Check:** a trip of 72 photos stays under the limit, and an old settings file gets the new default.

### [x] 30. Videos in trip sites

After 25 and 27. Itamar said yes on 28 December 2026. A trip picks a few good clips by itself, and the person can add, trim or
remove them. They play silent in the story with sound a tap away, and never by themselves on a slow phone.

- The site needs its own small copy, with place, date and camera taken out. Nothing in Wayleaf can make one yet: compare an
  optional, pinned ffmpeg download with what the browser can do, and look at the licence. Originals are only read.
- A clip counts toward the site's limit, and a photo is never dropped or softened for one.
- **Check:** a trip with only videos, one with a clip the computer can't read, and phone width.
- **Done:** with ffmpeg, an optional download of 39 MB that the trip's page offers once. Trips made before this get no videos by
  themselves: "Choose photos" adds them. Tried on drawn clips only, and not yet on a real iPhone's HDR videos.

## Part 1: Safe with a real library

### [x] 1. "Add photos" on every drive, and after a failure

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

### [x] 2. Light only, and Claude put away

- **No dark mode in the app.** Take out both `prefers-color-scheme: dark` blocks in `ui/src/app.css`, and set `color-scheme`
  to `light` there and in `ui/index.html`. Look for colours that only made sense in the dark. The trip sites are light already.
- **Claude out of sight.** Hide everything about Claude: the key in Settings, "Let Claude help with this trip" and its photo
  approval in `Captions.svelte`, and "Write with Claude" in `PhotoPanel.svelte`. Keep the code behind one switch that is off,
  which the server checks too, so nothing can be sent. A trip that already allowed Claude sends nothing either. The tests turn
  the switch on and keep running. Task 17 brings it back.
- **Check:** a computer set to dark shows the same light pages. With the switch off, no page says "Claude" and asking the
  server for Claude captions is refused.

### [x] 3. Read photos again, in part or from the start

Done: "Read photos again" on "Your photos", in `src/again.rs`. When a step gets better, raise its version there
(`DETAILS_VERSION`, `LOOK_VERSION`): the page then says "Wayleaf has learned to do this better" beside it. A new step, such as
captions, is a `Step` there and an item on the page. Faces keep theirs in `src/people.rs`. **Captions again** exists per trip.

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

If Itamar has pasted a library report, its numbers are here: fit the limits below to them. If not, don't wait.

### [x] 5. Better trips

After 4. Smriti's `journeys` joins unlocated photos for up to 14 days, bridges 4 to 10 empty days, treats 40 km as home and 80
km as a day trip, and assumes one traveller's camera.

- **Do:** a Wayleaf layer over Smriti's journeys, in a new module that everything reads (`Library::journeys`, `/found`, the
  report). Split a trip at two or more empty days in a row. Leave out unlocated photos unless they come from a camera seen on
  the trip that day. Find single days out closer to home (about 30 km in Israel) when there are enough photos.
- **Also:** a day without photos, words or tickets doesn't appear on a site, in any layout.
- **Leave alone:** Smriti's code, and trips already made.
- **Check:** a made-up library for each cause (unlocated photos, empty days, a hike 30 km away, two relatives in two places at
  once). Both sample trips are still found.

### [x] 6. "Is this a trip?", and a home page for many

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

### [x] 7. People tab, face scanning, and birthdays from photos

Done, in `src/people.rs`. When finding faces gets better, raise `FACES_VERSION` there.

### [ ] 8. Who a trip is about

After 7. Use recognized people to make better trip stories.

- **In trip options:** "This trip is about" (ensure each chosen person appears if there is a good photo) and "Keep off the
  site" (exclude any photo with that person's recognised face, including cover, share image and home site, with a preview note
  that a face can be missed so check before publishing). Prefer photos without strangers in `choose` (`src/story/mod.rs`).
- Names in captions are task 23. A person kept off the site is never named in it either.
- **Check:** tests that a kept-off person never appears anywhere in the trip or home site, by face or by name.

## Part 4: Sites that feel made for one trip

### [x] 9. Colours from the cover

Done as part of task 37: from the cover, and from each day's own photos.

Derive a site's accent colour from its cover photo automatically, maintaining at least 4.5:1 text contrast. Test with very
light, very dark, grey and saturated covers.

### [x] 10. Two new page layouts: magazine and diary

Done as part of task 37, as one page: the diary.

Two pull requests adding **Magazine** (large openings, pull quotes from day texts, uneven columns) and **Diary** (quiet,
word-led, few photos per page) to `src/site/look/`, `Shape`, `build_of`, and `src/story/shape.rs`. Check with 3 and 70
photos, all upright, no captions, long titles, Hebrew, and phone width.

### [ ] 11. A language for each trip

Give each trip a language setting in the editor (defaulting to the global setting for new trips, or following the title when
unset). Use it for the generated site, captions, auto-generated titles and day texts (`src/story/words.rs`). Leave place names and
user-written words alone.

**Check:** tests for a Hebrew trip with an English title and vice versa, and backward compatibility with older `trip.json`.

## Part 5: Smarter, when the rest is right

### [ ] 12. Cameras with the wrong clock

For each camera in a trip, add a per-trip time shift with a preview, without touching photo files or Smriti's dates. Test
shifting across midnight and undoing it.

### [ ] 13. Learn the owner's taste

Call Smriti's `taste::learn` after the visual model runs, then (second PR) learn from photos swapped in and out in the editor
with a Settings switch and reset button. Only affects new picks.

### [x] 14. Use the graphics card when there is one

Right after 23, since the best models need it. Offer llama.cpp's Windows Vulkan build as an optional, pinned and checked
download. Detect the card and its memory, pick the model to match (`Computer` in `src/ai/local.rs`), and fall back cleanly to
the processor if it fails to start.

### [x] 15. Try the medium and large caption models

Taken into task 23.

### [ ] 16. A cover suggested by the large model

Offer a cover suggestion only with the large model (Gemma 4 12B), querying in three photo orders and suggesting only when at
least two agree. Never change the cover automatically.

## Part 6: Parked, don't start

Keep Wayleaf local and Windows-first until the app itself is right. Start these only when Itamar says so.

### [ ] 17. The Claude connection

Removed completely on 28 December 2026 so Wayleaf relies only on local models. If wanted later, add it fresh, off by
default, per trip, and only for photos approved one by one. Check that Settings says what it costs and what is sent.

### [ ] 18. The real Vercel

Removed completely on 28 December 2026 so Wayleaf builds sites locally only. If wanted later, add it fresh, write a
five-step walkthrough to publish a sample trip, verify against real Vercel, and never log or copy the token. Before a site
with names in its captions goes out, say that anyone with the link can read them, and offer to leave them out.

### [ ] 19. Version 1.0

The betas before it are made as in AGENTS.md, under Releases. For this one, set the version to `1.0.0`, write its part of
`CHANGELOG.md` and check `README.md`. Itamar publishes it.

### [ ] 20. Linux and macOS support

Deferred while focusing on Windows. Revisit native folder dialogs, packaging and local-dev PowerShell/Linux instructions
once the Windows app is ready.

## Ideas that need Itamar's yes

Suggestions, not agreed plans. Don't start one without asking.

- **A password on a site.** Lock the pages and photos before they are uploaded, so that the address alone isn't enough.
- **"Try another look".** One button that makes the site again with the next best design, without naming templates.
- **A printed book.** The same trip as a PDF for a photo book.

## Not now

- Dark mode in the app. Itamar decided on 28 December 2026 that it isn't needed as of now.
- App interface in Hebrew. Itamar confirmed on 27 December 2026 that Wayleaf's own app stays English only, while generated
  sites support English and Hebrew.
- Another stack, or a phone app. Itamar decided on 27 December 2026 to keep Rust with a web page.
- Opening Wayleaf from a phone over the home network. Same decision.
- A signed Windows app: the certificate costs money every year.
- Letting a model design pages. It was tried, and the page looked generic.
