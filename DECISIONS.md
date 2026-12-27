# Decisions

What was open, what was picked, and why. Newest at the bottom of each part.

## The name

**Wayleaf.** Runners-up: Afterroam, Farbound, Lanternway, Roambook. No well-known app uses it (web and App Store
search on 27 December 2026; not a trademark search).

## Shape

- **One program, no installer.** `Wayleaf.exe` starts a small web server on this computer and opens the browser at it.
  Closing the last page ends it after ten minutes, so the drive can be unplugged. Rust, because Smriti's engine is.
- **Smriti's engine as a library.** A pinned commit of Itapit/photovault (release 0.7.0), not a copy: scanning, dates,
  places, trips, picking and collages stay one codebase. Its index in `<photos>/.photovault` is shared, so photos Smriti
  already knows open at once. The index is backed up before an upgrade.
- **Places.** Names in Israel are exactly Smriti's finer ones. Elsewhere the index names the nearest *big* city, up to
  100 km off, and leaves places like western Crete blank. Wayleaf asks the same engine for the nearest town instead.
- **One container per trip.** `Trips/<trip>/` holds what was chosen, GPX files, tickets and the finished site. Copy or
  delete the folder and that is the whole trip. Photos themselves stay where they are; the trip only points at them.
- **Everything beside the program.** `portable.txt` next to `Wayleaf.exe` keeps settings, models and trips on the drive.
  The photo folder is remembered relative to the drive, since Windows may give it another letter.

## Privacy

- **Originals are only ever read.** Nothing writes to a photo; tests compare every file before and after.
- **The app answers only its own page.** It listens on 127.0.0.1, and each start makes a new key that only the page it
  opened has, so another website can't ask it for photos.
