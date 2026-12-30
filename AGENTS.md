# Working on Wayleaf

Wayleaf is a place to look at all your photos, and it turns the trips in them into small websites. One Rust program serves a
local web page (Svelte, in `ui/`) and uses Smriti's engine as a library. It runs from the drive the photos are on, on Windows.

These rules are for every coding agent, whichever one Itamar, the owner, gives a task to. Do the task you were given and no
other: nothing in the list starts before Itamar's go.

The work to do, in order, is in [TODO.md](TODO.md). [DECISIONS.md](DECISIONS.md) says why things are as they are, and
[PROGRESS.md](PROGRESS.md) how to build and test. Read those three before the first change.

## Never

- Change, move, overwrite or send away an original photo. The app may only read them, and add new files where TODO.md says so.
- Open the owner's real photos, or screenshots, thumbnails, `Trips` folders or logs made from them. Your model runs in the
  cloud, so looking at one sends it away. Work on the drawn samples (`cargo run -- samples <folder>`), with `WAYLEAF_HOME`
  set to a scratch folder. This matters most on the owner's own computer, where the real ones are close by.
- Add an outside service, tracker, map server or web font, to the app or to the sites it makes.
- Replace words the person wrote.
- Publish a site, publish a release, push a `v*` tag, or spend money. Those are the owner's to do.
- Merge a pull request whose checks haven't passed (see below).
- Weaken, skip or delete a test to get it green.
- Leave `main` red. After a merge, look at its Test run, and if it failed, fix that before anything else.

## How the owner works

- Itamar decides what is worked on and when. Adding, reordering or changing upcoming tasks in TODO.md happens when
  brainstorming with Itamar (with you or with Claude) and waits for Itamar's approval. When you finish a task Itamar gave
  you, update TODO.md yourself in the same pull request: tick the task you finished (and any task on the list it completed),
  or add a short note under "Done" if the task wasn't on the list yet.
- Inside your task, decide every technical question yourself and write it in DECISIONS.md. Ask only where TODO.md says "Ask
  first", or when the choice is one of taste or of what the app is for.
- One branch from `main` and one pull request per task, aimed at `main`. Two or three small tasks go in one pull request when
  Itamar picks them as a group (30 December 2026), to save test runs. Never aim one at another pull request's branch:
  merging a stack here once closed one unmerged.
- The owner reviews on an Android phone and won't install the app to test. Put screenshots in the pull request, at phone and
  desktop width, and say in plain words what changed, so that it can be looked at after the merge too.
- Words in the app and on the sites are short and plain: sentences, no dashes, no exclamation marks. Hebrew is read right to
  left, so look at every visual change in both languages.

## Merging

Itamar decided on 28 December 2026 that Claude merges its own finished tasks, without a yes for each pull request. That was said
to Claude only. Any other agent opens its pull request and stops there, unless Itamar tells it to merge. The points on what must
be true before a merge hold for everyone.

- Before merging: `main` is in the branch, every check passed on that exact commit, the task's own check in TODO.md is done,
  and you have read the whole change once more and looked at its screenshots yourself.
- Ask first, with screenshots or a demo that opens on a phone, when the pull request needs the owner's opinion: a choice of
  taste with no clear answer, or something the owner asked for that has to be dropped or done differently.
- Ask first, always, for anything that would change, move or delete an original photo, send something off the computer, cost
  money, or loosen a rule under "Never".
- Open a pull request as a draft and run the tests here while you work on it. Mark it ready when it is done: the Windows and
  caption model checks wait for that. Push finished work in one go, since each push starts the checks again.
- A pull request that changes only the notes (TODO.md, DECISIONS.md and so on) has no Test run and needs none.
- Merge one, wait for the Test run on `main` (under a minute when the merge holds just what the pull request tested), bring `main` into the next one, and only then merge that.
- After a merge, tell the owner in a line or two what is new in the app.

## Releases

Versions go `1.0.0-beta.1`, `1.0.0-beta.2` and so on until `1.0.0`. People see "1.0 beta 1".

1. When Itamar asks for a new version, open a pull request that sets it in `Cargo.toml` and `Cargo.lock` and adds its part at
   the top of `CHANGELOG.md`: what changed since the last one, in plain words. A test checks that the two agree.
2. Once it is merged and `main` is green, run the Windows workflow on `main` with "Draft a release" ticked. It builds and tests
   the zip, then makes a draft with those notes.
3. Itamar publishes the draft, and that makes the tag. A published version is never changed: a fix is the next beta.

Other pull requests leave the version and `CHANGELOG.md` alone, or they clash.

## Keeping pull requests from clashing

On 28 December 2026 pull requests clashed with `main` five times. Each time it was the status list that PROGRESS.md used to
have, and twice also big files that several of them changed at once.

- Take a task only when no open pull request is on the same row of the table in TODO.md.
- In TODO.md change only the task you finished (or a short line under "Done" for a task that wasn't on the list). In
  DECISIONS.md change only the section your work belongs to, or add a new one beside it, never at the end. Don't write a
  status list anywhere else: the ticks in TODO.md are the status.
- Put new code in a file of its own. `src/engine.rs`, `src/app.rs` and `ui/src/lib/api.ts` get only the few lines that connect
  it, next to what they belong with rather than at the end.
- Don't tidy, rename or reformat what your task doesn't need.
- Before saying a pull request is ready, bring `main` into its branch and run the tests again. When another one is merged
  first, do that again the same hour, without waiting for the owner to find the conflict.

## Things that will trip you up

- Build the pages before the program: `cargo build` packs `ui/dist`, so without `npm run build` you see old pages.
- Smriti's index (`<photos>/.photovault`) may have been made by the Smriti app and hold years of named faces. It is
  never deleted, only moved aside by "Start fresh" (TODO.md, task 3), and written to only through Smriti's own functions. No
  code that migrates old Smriti tags: the photos are read again instead.
- A new field in `trip.json` needs `#[serde(default)]`, or older trips stop opening. What the editor may change is listed
  separately, in `src/trips/edit.rs`.
- Make test data the way the app would, by scanning files. Rows edited by hand hid that a photo without a date never reaches
  the "No date" list: Smriti gives it the file's time.
- The photo drive may be exFAT: no hard links, and file times to two seconds. Your disk and the test machine's aren't.
- Browser tests look for Chrome at `/usr/bin/google-chrome`. Set `CHROME` to its path anywhere else.
- The Windows workflow takes 10 to 20 minutes. It runs by itself when packing or Windows code changed. On a pull request it
  leaves out the local models, so run it by hand when a change could stop them working on Windows.
