# Decisions

What was open, what was picked, and why. Newest at the bottom of each part.

## The name

**Wayleaf.** Runners-up: Afterroam, Farbound, Lanternway, Roambook. No well-known app uses it (web and App Store
search on 27 December 2026; not a trademark search).

## Shape

- **One program, no installer.** `Wayleaf.exe` starts a small web server on this computer and opens the browser at it.
  Closing the last page ends it after ten minutes, so the drive can be unplugged. Rust, because Smriti's engine is.
- **Smriti's engine as a crate here.** Smriti 0.7.0 (`3b7ff970`, from Itapit/photovault) lives in `smriti/` as its own
  crate in the workspace, so engine fixes land in one pull request. Unused updater, assistant, OSRM roads and insights
  modules were removed, and its integration tests share `smriti/tests/all.rs`. Its index stays in `<photos>/.photovault`
  and downloads stay in `SmritiData`. Asset packs (`assets-v1`) and visual model files (`models-v1`) are hosted as
  pre-releases in this repository, so nothing is fetched from Itapit/photovault.
- **Read again, not migrated.** When the app or a local model gets better, the photos are read again, in part or from the
  start, whenever the person asks (28 December 2026). Nothing repairs or carries over what an older Smriti tagged.
- **Places.** Names in Israel are exactly Smriti's finer ones. Elsewhere the index names the nearest *big* city, up to
  100 km off, and leaves places like western Crete blank. Wayleaf asks the same engine for the nearest town instead.
- **One container per trip.** `Trips/<trip>/` holds what was chosen, GPX files, tickets and the finished site. Copy or
  delete the folder and that is the whole trip. Photos themselves stay where they are; the trip only points at them.
- **Everything beside the program.** `portable.txt` next to `Wayleaf.exe` keeps settings, models and trips on the drive.
  The photo folder is remembered relative to the drive, since Windows may give it another letter.

## Trips and their photo folder

- **A trip is shown only while its photo folder is open** (Itamar, 29 December 2026): among the trips, on the site with all
  trips, beside a photo, and in what is being made. Nothing is moved or deleted.
- **A folder is known by an id in its index**, not by its path, since the drive's letter changes. Start fresh and Go back take
  the id along. Without the index, most of a trip's photos at the same path with the same content say it is theirs.
- **The same photo elsewhere in a folder says nothing.** A holiday can be in a folder of its own and in the family's.
- **A trip from before this is shown everywhere** until its own folder has been open once.
- **"In other photo folders"** on the trips page says where the rest are, and opens that folder. So none is lost from sight.
- **A page left open from the other folder is refused**, or every photo in that trip would be marked as missing.

## Looking through the photos

- **Photos first.** The app opens on all photos, with trips beside them (Itamar, 28 December 2026). Trips moved to `/trips`.
- **One list of numbers.** The page gets every photo's number and shape at once, by day: 300 KB for 25,000. It then knows its
  full height, so any month is one press away, and it draws only what is on screen. With 25,000 drawn photos the first page
  shows in under half a second.
- **Small days share a row**, or a library with many days of one photo would be mostly empty.
- **The place is kept by photo and not by height**, so it holds when the window changes or photos come in.
- **The heading and the bar at the right show the day** (such as "12 May 2025") when photos are shown by day, using the first day on each heading row so a single month of thousands of photos still scrubs day by day. By month and by year stay as they are.
- **An open photo is in the address**, so Back closes it, on a phone too.
- **Large photos are the files themselves**, only read. A copy is made only where a browser can't show the file, such as HEIC.
- **Black around a large photo** isn't dark mode: it is only there, so that nothing competes with the photo.
- **Finding trips has its own connection to the index**, or photos would wait while it runs.
- **How HEIC photos open.** The engine keeps one `libheif` instance for the whole run (closing it between decodes drops plugins and caches while other threads decode), reads files through Rust into memory or a buffered stream rather than passing paths to C++, limits decode threads, converts HDR to 8 bits, shrinks large photos before turning them, and reads dimensions from the file header. Older failed photos reopen without starting fresh. When any photo still fails to open, the viewer and the report show a short safe reason that can be copied without paths, names, dates or places.
- **A photo is opened by its first bytes, not its name** (`photo_format.rs` in the engine). An iPhone can turn photos into JPEG while they are copied to a computer, and some keep the name `.HEIC`. libheif then says "No ftyp box". The name still decides for RAW, which looks like TIFF inside. Photos given up on before are queued once more for faces and for what they show.

## Videos beside the photos

- **The browser draws the picture of a video**, a moment after its start, and Wayleaf keeps it in the index's folder. Nothing
  extra to download. Only videos on screen are drawn, one at a time, so the first look at a year takes a while to fill in.
- **What a browser can't play stays without a picture**: a plain tile with its length, and opened large, a button for the
  computer's own player. That goes for many old cameras. iPhone videos play only where the computer can decode HEVC. When
  only the sound would play, that counts as not playing.
- **Length, shape and time are read from the file itself**, so a video lies right before it was ever drawn. Android writes the
  time inside in UTC, hours off from the photos, so the clock's time in the file's name counts when the two are close.
- **A video of an older index is read once more** at the next look for photos. Only its head is read, so that is quick.
- **The short clip of a live photo isn't shown**: a `.mov` or `.mp4` of up to five seconds, or of unknown length, with the name
  of a photo beside it. Otherwise most iPhone photos would be there twice. The file stays where it is.
- **Read in parts and never copied.** The browser is told not to keep a second copy on the computer.
- **A cover is a photo.** Only a trip without any photo opens with the first picture of a video.

## Videos on the sites

- **ffmpeg makes the small copies, not the browser.** A browser needs its page open, takes as long as the video plays, can't
  read many iPhone and old camera videos, and doesn't always write a kind that every phone plays. ffmpeg works in the
  background with the rest of the line, reads nearly everything, and turns a phone's HDR into ordinary colours.
- **It is an optional download**, offered once beside a trip that has videos: 39 MB on Windows, pinned by its checksum. It
  comes from the `imageio-ffmpeg` package on PyPI, where a published file never changes. The daily builds that most people
  use are deleted after some weeks. It is under the GPL, so it is never in the zip: a program of its own, started by Wayleaf.
- **A copy is an H.264 MP4**, at most 1280 pixels and 30 pictures a second, made anew without place, date, camera or name. The
  site shows its first picture until it plays. ffmpeg may open only that one file, since a video can name others.
- **Photos get their room first.** Videos share what is left of the limit, step down to 960 and 640 pixels together, and then
  the last ones are left out. The side says why a video isn't on the site: no room, can't be read, or no ffmpeg yet.
- **A few are picked**: one a day beside photos, two on a day without, at most six a trip. Up to twelve when there is nothing
  else. Hearts come first, then those of 4 to 45 seconds from a moment with many photos. Nothing looks at what is in them.
  A video has to be from the trip: by the place written in it, or by the photo nearest in time. Trips made before this get
  none by themselves, since the person may have finished them.
- **At most a minute plays, and 12 seconds of a longer one** until someone chooses the part beside the site. Only the times
  are kept in the trip.
- **They play without sound, one at a time, while on the screen.** Not with slow lines, data saving, little memory, two cores
  or less, or less movement asked for, and no more after one that stutters or doesn't start within four seconds. Each has a
  button, and a tap on the video opens it large with sound. iPhones don't tell a page about their line or memory, so there
  only the last rule helps.
- **Captions for videos are the person's own.** The caption model sees photos only.

## Favourites and albums

- **They are Smriti's.** Both are in its index and written through its own functions, so either app shows what the other did.
  "Start fresh" clears them, as it says, and "Go back" brings them back.
- **A chosen cover is a note beside them.** Smriti picks covers by itself and has no way to choose one, so Wayleaf keeps the
  choice in the index's own notes. The Smriti app goes on showing the cover it picked.
- **A page says which reading of the photos its numbers are from.** After "Start fresh" the same numbers are other photos, so a
  page that was open before is refused.
- **A photo that is open stays open** when its heart goes. The Favourites page leaves it out once it is closed.
- **On a phone Favourites is the first album.** Six places don't fit along the bottom.

## Reading photos again

- **Start fresh moves the index aside, it doesn't delete it.** `.photovault` becomes `.photovault-old-<date and time>`, and
  "Go back" changes the two places, so going back can be undone too. Only the newest is kept, except one that holds an
  original Smriti was in the middle of deleting: that one always stays.
- **Another program with the index open stops it.** SQLite says so on every system, and nothing is changed then.
- **A library that says nothing about versions was read by the first ones**, so nobody is told that something got better when
  nothing did. A new visual model waits for the person to press the button; it isn't started by looking for new photos.
- **What was seen in a photo stays until it is looked at again.** The engine only adds to its file of what it saw, so
  each full look adds about 3 KB a photo (70 MB for 24,000). Start fresh makes a new, small one.
- **A trip's photo that isn't found gets a number no index uses.** After a fresh start its old number belongs to another photo.
  When numbers change the trip's `rev` goes up, so a page still holding the old ones can't save them.
- **Start fresh keeps a trip's design.** What its photos show may not be known yet, and that must not turn a beach week into
  something else. Words that Wayleaf wrote are written again only when a place got another name.

## Privacy

- **Originals are only ever read.** Existing photos are never overwritten, moved or modified; tests compare every existing
  file before and after.
- **Adding new photos is additive only.** Until "Make a trip yourself", Wayleaf only read the photo folder. Now it may add
  new files to the photo folder, and only through "Add photos": copying into the library's year/month folders via a hidden
  `.part` file that never overwrites an existing name, and reusing any photo already present by content hash.
- **No hard links needed.** On Windows a finished copy gets its name by a move that refuses to replace. Elsewhere it is a hard
  link or, where the drive has none (exFAT), an empty file that takes the name first and is then swapped for the copy.
- **What is copied goes into the trip**, also after a stop, a full drive or a bad file, and the app says how many were left
  out. Adding the same files again uses the copies that are there.
- **A chosen day lives in the copy's file time.** A photo without a date gets it when it is added, so the day survives reading
  everything again. This is only ever done to Wayleaf's own new copy.
- **The app answers only its own page.** It listens on 127.0.0.1, and each start makes a new key that only the page it
  opened has, so another website can't ask it for photos.

## When a photo was taken

- **A file's time is no date.** Smriti falls back to it, but it is often the day a photo was copied. Such photos are under "No
  date" and in no found trip, unless the file's time is in the month its folder is named after (`2019/07`, `2019/July`).
- **Smriti's index isn't changed for this.** Wayleaf reads it through a view (`src/dates.rs`), which Smriti's trip finder sees
  too. `Library::dated` is for everything about dates, `Library::conn` for the rest.
- **The folder's month is a hint, not a date.** It shows on the photo and is offered first when asking for a day.
- **Details from a Google Takeout stay** when all photos are read again: they aren't in the files.

## Which trips are found

- **Wayleaf finds the trips itself** (`src/found.rs`); Smriti still draws and names them. Smriti reads all photos as one
  traveller's, so in a family's folder a photo taken at home ended someone else's trip, and two trips at once became one. That
  can't be taken apart afterwards, so this isn't a layer over its trips, as first planned.
- **Each camera is followed on its own**, then cameras in the same place at the same time are put on one trip. Two phones of
  one kind are told apart when nobody could have travelled that fast.
- **Home is found by Smriti's rule**, copied since Smriti keeps it to itself: where the photos keep coming back to. A second
  home is home too, so weeks at the grandparents' are no trip.
- **A trip ends** at that camera's photo back home, or at two empty days in a row. One empty day doesn't end it.
- **One day is a trip** from 80 km out with 5 photos with a place. In Israel it can be from 30 km out, with 10.
- **A photo without a place is left out** unless its camera took one with a place on the trip that same day. So a camera that
  never knows where it is stays out. "Choose photos for this day" still shows its photos.
- **Days with nothing on them aren't on the site**: no photos, words, ticket or recorded walk. The others keep their numbers.
- **When a folder has no home**, close days across all cameras and unlocated photos are offered as trips, split at two empty days in a row. A stay of three or more weeks in one place (or three visits in a season) counts as home rather than a trip, and weeks with no locations at all are not guessed as one. Folders with a home behave exactly as before.
- **Without a single place**, a birthday at home and a holiday look the same. So such photos are offered only when the folder
  holds nearly nothing else (four in five of its photos): one stretch, or stretches of three days or more. Before this, every
  evening of an old camera's years was offered.

### What the person says about them

- **Found trips are questions**, with "Make this trip" and "Not a trip", the surest first in each year: longer, farther and with
  more photos. A year shows six until asked for more.
- **Answers are about photos**, kept by path and content in `WayleafData/found.json` and not in the index. So they hold after a
  new scan, a fresh start and on another computer. A trip grown to over twice the photos is asked about again.
- **Split and join** change only what is offered, not trips already made. Only trips within two weeks of each other can be joined.
  The last answer can be undone.
- **A found trip's name** follows the same rules as a made one, so it can name two towns or countries.
- **With 24,000 drawn photos** and 199 trips, the first page takes about two seconds after a start and under one after an answer.
  The other pages take less than a tenth of a second, and a scan with nothing new about six seconds.

## The editor

- **Light only.** Itamar decided on 28 December 2026 that the app needs no dark mode as of now. Sites were always light.
- **A trip opens as its finished site** (Itamar, 28 December 2026), at computer width, with what can be changed beside it. The
  phone view and the word "preview" are gone. On a phone the same page shows the site first, and "Edit" opens the rest.
- **The site is made again after every change.** The new one loads behind the old one and takes its place at the photo that
  was on screen, so nothing jumps. If making it fails or is stopped, it waits for a press instead of trying forever.
- **A click on the site chooses what to change.** In full screen the site is just the site, and photos open large.
- **Photos in a site carry their number** (`data-photo`), so that a click finds the right one. It says nothing outside this
  computer. A site from before that is made again when its trip is opened.
- **A site isn't made again while all its photos are away**, such as with another folder open, or it would lose them.
- **Every change saves itself**, with undo and redo. Two windows can't overwrite each other: the one that is behind is told.
- **"Cut" is both things.** Taking a photo or whole days out of the trip, and cropping. A crop is only a note in the
  trip; the photo is never touched.
- **Deleting a trip puts its folder in `Trips/.deleted`**, so it can come back.

## Trips that make themselves

- **Nobody asks for a site or for captions** (Itamar, 28 December 2026). A trip that is confirmed, made by hand or given new
  photos gets its site, then its captions, then the site again with them.
- **One line, one step at a time** (`src/making.rs`). Few computers can run two models. A photo someone asked about goes first,
  then a site for every trip, then captions, because a site takes seconds and captions take minutes.
- **The line is a file** (`WayleafData/line.json`), so closing the app or pulling out the drive loses nothing. Captions that are
  written are never written twice, also when everything is being written again.
- **Stopping is remembered.** A stopped trip stays stopped after a restart, and "Go on writing" takes it from there. Older trips
  aren't put in the line by themselves: they have "Write captions".
- **Stopping doesn't wait for the answer.** One can take a minute, so the model is let go at once.
- **A trip waits while its photos are away**, or a site would be made without them. Start fresh stops the line, and it goes on
  when the photos are read.
- **Without the caption model** the site is still made. The trip's page offers the model until someone says "Not now", which
  counts for every trip. Trips made meanwhile get their captions when it comes.
- **What the person types wins.** When a caption was written while the page had changes of its own, the page puts the two
  together. Undo takes back only what the person did.
- **A caption the person took away stays away**, until they ask for that photo.

## The story engine

- **The story chooses its own design.** Wayleaf picks the page from tracks, places, dates and what the photos show, without
  asking the person to pick templates, styles or shapes. A shape that an older trip saved is not used any more.
- **Words are facts.** Titles, day titles and day texts written without a model only say where, when and how far.
  Anything the person writes is never replaced.
- **About 1 to 12 photos a day, 72 in all**, picked by Smriti's own scoring (sharp, no look-alikes, no screenshots).
- **GPX times are UTC, photo times are local.** Wayleaf finds the difference by trying each time zone until the photos
  lie on the track.
- **Booking references, notes and ticket files never leave the trip's folder.** Each ticket is off the site until it is
  switched on.

## AI

- **Local models only.** On 28 December 2026 Itamar decided to remove the Claude API connection completely for now, like
  Vercel, and rely only on local models. The Claude client, key store, approval state and routes are gone. Older
  `trip.json` and `settings.json` files that contain those fields still open cleanly, and captions that Claude wrote
  earlier keep their text with no author mark.
- **Two local models, both optional downloads.** One sees what photos show (Smriti's own visual model, about 790 MB); one
  writes sentences (Qwen, through llama.cpp). Every download is pinned to an exact file and checked. Without them, photos
  have no captions but the person's own.
- **What was special is counted, not guessed.** The model only names up to six things in each photo. Code counts what comes back,
  without the things that are in everyone's photos such as sky and people, and asks the model one question: is that a story,
  or background? On 1 January 2027 the small model (Qwen3.5 4B) found the camels in 15 public photos of Jordan, called them a
  story and the rocks background. Paris, the Dolomites and a beach gave nothing to ask about, which is right.
- **At first it looks at about 24 photos of a trip**, spread over its days, since one can take half a minute. Only when there is a
  joke does it look at all of them. What it saw is kept, so writing again doesn't look again.
- **One look gives a sentence and the things in it.** Looking is the slow part. The titles and headlines are then written from
  the sentences, and a headline that only says one of them again is left out: the place and date stand there instead.
- **The examples in its questions are refused as answers.** Shown "Head of security" for the tone, the small model gave it to three
  camels.
- **The caption model fits the computer.** There are three sizes; Wayleaf looks at the memory and takes the largest that
  fits. When memory is short at that moment, a smaller one already here steps in. Settings shows which and why, and the
  person can choose. Models live on the drive, so another computer may use another size.
- **Qwen replaced Gemma 4** on 28 December 2026. Each was asked about the same 20 public photos of people, with names made up
  for them, on four processor threads and with no graphics card. With the two threads that Wayleaf takes there, a photo takes
  about half a minute. All of these are under Apache 2.0.

  | Model | Download | A photo | What it did |
  | --- | --- | --- | --- |
  | Gemma 4 E2B, small until then | 4.3 GB | 3 s | Named people who weren't told to be there, vague |
  | Gemma 4 E4B, medium until then | 6.1 GB | 4 s | A goat became a small dog, a shopping cart a ride |
  | Gemma 4 12B, large until then | 7.2 GB | 14 s | Mostly right but flat, a goat became a dog too |
  | **Qwen3.5 4B, small** | 3.4 GB | 9 s | Mostly right, now and then mixes up who does what |
  | **Qwen3.5 9B, medium** | 6.6 GB | 12 s | Right about nearly all, and says what is going on |
  | **Qwen3.6 35B A3B, large** | 18.6 GB | 11 to 17 s | As good or better, and sees small things |

  The large one is as quick as the medium one because only a part of it works at a time. It takes 24 GB of memory. The first
  time was measured with it shrunk to 2 bits, which fits the test computer, the second with the file Wayleaf downloads.
- **Not taken:** Qwen4 35B (3 December 2026, Apache 2.0). In the llama.cpp build for graphics cards it runs, and its first three
  captions were good, but on the processor a photo took about 100 seconds, where Qwen3.6 took 11 to 17. It is also 32 GB to
  download, and there was no real card to time it on. Muse Glimmer 30B and Qwen3.8 27B do all their work at once and need a
  graphics card.
- **Hebrew goes by way of English.** The photo is captioned in English and Hy-MT3 7B translates (5.1 GB, Apache 2.0), one model
  in memory at a time. Of 16 lines it got all but a word or two right, with he and she as they should be. TranslateGemma
  12B, used until then, spelled the same name in different ways and made Tal a man in one line and a woman in the next. Hy-MT3
  1.8B turned a lamb into a cow. So every size uses the 7B one, slow as it may be with 8 GB of memory.
- **Names never pass through the models as final text.** Qwen respells a Hebrew name in an English sentence, and Hy-MT3 puts a
  Latin one in Hebrew letters, now and then wrong. So the caption is written with a stand-in that the model does well with,
  and Wayleaf puts the name back as it was typed. When a name got lost on the way, the photo has no caption. A
  Hebrew line that begins with a Latin name gets an unseen right to left mark, or the page would turn it around.
- **A graphics card is used when it has 6 GB or more**, through llama.cpp's own Vulkan build for Windows (31 MB, pinned and
  checked). Vulkan works with NVIDIA, AMD and Intel, where the CUDA build is for NVIDIA alone and far bigger. Windows says
  whether there is a real card, so that graphics inside a processor, which borrow the computer's memory, don't count.
- **The card adds room for a bigger model.** What it can't hold, llama.cpp leaves to the processor by itself. 1.5 GB of it stay
  free for the screen.
- **When in doubt, the processor.** If the card's driver hangs, the model doesn't start on it, says nonsense to a question with
  a known answer, or stops halfway through a trip, the processor goes on with the same job, and the card rests until Wayleaf
  is started again. Settings says so.
- **Not tried on a real card.** There is none in the build computer or in GitHub Actions. The whole way was run with a driver
  that plays a card on the processor (Mesa's lavapipe), which shows that it works, not how fast it is.
- **A few captions a day.** One for every three photos and three at most, counting the person's own. Photos with named people
  go first, then a birthday or a feast, the trip's first and last photo, and favourites. Two of the same people within ten
  minutes never both get one. A photo with nothing of that has none, and "Write a caption" on the photo still makes one.
- **A smile for people with a name, the diary for the rest** (Itamar, 30 December 2026, after seeing four styles on the same
  photos). With a name there is someone to tease a little: "Adam, treating the sand like it owes him money". Without one the
  line is a page from the family's diary: "Two of us sat quiet in the boat as the sun went down". Left out were lines written
  as a letter, weak without a name, and lines like a film title, which fell apart in Hebrew.
- **Look, write, pick.** Asked for a caption with the photo in front of it, the model describes the photo, whatever tone it is
  asked for. So it first says in a few sentences what is in each photo. From those it writes three lines for every photo of
  that day in one go, without the pictures, and then picks the best of the three. Example lines work far better on a small
  model than a description of the tone. This takes two to three times as long as the one plain question did.
- **Nothing made up, as far as a model can.** The pick rules out lines that claim what a photo can't show, such as pain, taste
  or talk. The diary is told this while writing too, or it makes up a whole day. A joke may say what nobody would take for a
  fact. A small thing that isn't so can still get through, and every line can be changed or taken away.
- **Jokes stay kind.** Left alone, the small model joked about drowning and about someone's looks. So both the writing and the
  pick are told: about what people do, never about looks, clothes or danger. A line close to another on the same trip, or to
  one of the examples, is thrown out, since a model that likes its joke tells it every day.
- **The caption model writes captions only, not the days.** What the person wrote about a day isn't given to it, because it
  would bring in names and places that the rules then throw out.
- **Every answer is checked, and no caption is better than a poor one.** Out goes one that names someone who isn't in the photo,
  nobody although someone is known, a town or country of the trip, any other name nobody gave, a relation such as "his father",
  or the same as another on that trip. It is asked twice more, then the photo stays bare.
- **"Write them again" takes away what Wayleaf wrote before**, places and times too, except where it writes a new one.

## People

- **Faces are found on this computer only**, with Smriti's own two models: SCRFD finds them and AdaFace tells people apart.
  Smriti can also send faces to a graphics card elsewhere. When that is on in its settings, Wayleaf refuses to look for
  faces and says why.
- **Both face models are for non-commercial use only** (InsightFace and Michigan State University say so). Fine for a
  personal app. It must be settled before Wayleaf is ever sold.
- **Never started unasked.** It takes hours for a large library: on four processor cores, about 1.4 photos with a face
  a second. Photos without one are quicker. New photos wait for "Carry on".
- **Looking again keeps every name and answer.** A better model gets a new `FACES_VERSION` in `src/people.rs`, and Wayleaf
  then offers to look again.
- **Names and answers are kept in Smriti's index**, so both apps know them. A fresh start clears them.
- **A birthday is only suggested from dates that the camera or the file name gave.** A photo dated by its file would make
  the day a folder was copied a birthday. Any birthday can be typed in too. The year isn't kept.
- **A person seen in only a few photos is folded away**, so passers-by don't fill the page. Nobody is deleted.
- **"This isn't Dana" also takes out faces of hers that look just like the wrong one**, and says how many. It can be undone.
- **Names are in captions**, and so on the site (Itamar, 28 December 2026). Only names the person typed, for faces found in
  that photo, spelled as typed, in Hebrew too. Someone set aside is never named. Only the models on this computer get a
  name, and no log has one.

## The sites

- **Plain files.** HTML, one style sheet, a small script, WebP photos. A site works opened from the folder, from any host,
  and without scripts. It loads nothing from other servers: no tracking, no map or font service.
- **A page is built on what happened, not on the kind of place** (Itamar, 1 January 2027). The five looks and four layouts
  before that made the third beach week look like the first. Now each page tells a kind of story: the running joke (one thing
  kept turning up), the way there (most days end somewhere new, or a walk), and the diary, which any trip can have.
- **Who does what.** Claude made the pages and their parts ahead of time. Rules in the code measure the trip, take colours from
  the photos, and choose the opening, the order of photos, how each day begins and the end. The local model finds what was
  special, picks when two pages fit, and writes the words. It never touches colours or layout: asked to design pages, a
  local model made generic ones.
- **The same trip gives the same page.** Choices that could go either way follow the trip's own id, not chance. How the page
  looks is kept in `special.json` beside the trip, so a new caption doesn't change it, and the next trips take other letters and
  another opening than the last three.
- **Colours come from the photos**: the page's from the cover, and each day's from its first photo that isn't the colour of the
  day before. They get lighter or darker with the hour. A test tries every hue, and words always have a contrast of 5.5 or more.
- **Words go on a photo only when its top is calm** and clearly light or dark. Otherwise they stand beside it.
- **The line on the way there is drawn from real places**, east to the right, or north when the way went mostly north or south.
  With a rough map it uses the rounded places, and without a map there is no such page.
- **A photo is on a page once.** The joke takes its portraits out of their days, but leaves each day at least one photo.
- **The line about the joke can be changed in the editor**, and emptied. What the person wrote is never written over.
- **Maps are drawn from bundled borders** with town names, not from a map service, which would learn where every trip went.
  They show coast, borders, towns and the way, not streets.
- **English app, English or Hebrew sites.** Wayleaf's own interface stays in English (with automatic text direction for
  Hebrew titles, captions, folder names and people's names). Generated sites support both English and Hebrew, right to left.
- **A trip with a Hebrew title gets a Hebrew site**: dates, stages, distances and tickets. Titles and day texts that Wayleaf
  wrote itself stay English until someone rewrites them.
- **At most 100 MB a site** (Settings changes it). It was 20 when sites were to go online. Photos start at 2560 pixels and step
  down only when a trip needs it. A saved 20 from before counts as the old default, once.
- **Three copies of a big photo**: 800 pixels for phones and collages, 1600 for wide places on a page, and the big one for the
  full view. With only the small and the big one, pages would load a megabyte for each photo, or look soft.
- **Copies are drawn anew**, in web colours, so no place, camera or time is left inside a photo.
- **Hidden from search engines** unless the trip says otherwise. Anyone with the address can still open a shared site.
- **Without the visual model, the cover is picked among photos with a sky**, or it could well be a plate of food.

## Publishing

- **Local site folders only for now.** On 28 December 2026 Itamar decided to remove the Vercel connection completely for
  now. Wayleaf builds plain local sites in `Trips/<trip>/site` and the all-trips preview in `Trips/.home/preview`, with
  no `vercel.json`, token store or publishing routes. Older `trip.json` and `settings.json` files that mention Vercel
  still open cleanly.

## The Windows version

- **Windows first.** While Wayleaf is being built up, product features, dialogs and packaging focus on Windows only. Linux
  and macOS product support waits until the Windows app is ready, though the code keeps compiling and running automated
  tests on Linux for fast CI.
- **A zip, not an installer**, built by GitHub. Models stay optional downloads, so the zip stays small.
- **iPhone photos are read by libheif without its encoder**, which is under the GPL.
- **Not built on every pull request.** It takes 10 to 20 minutes, so only when the packing or Windows code changed.
- **Betas of 1.0, not 0.x.** The number says where it is going, and only the last digit moves. The app shows "1.0 beta 1" in
  Settings and in the report, so what Itamar finds can be tied to a version.
- **A release starts as a draft.** GitHub builds and tests the zip and writes the draft, a person publishes it, and only then
  is there a tag. Tags used to start the build, which would have built the same version twice.
- **What's new is written once per version**, not in every pull request, because a shared list is what kept clashing.
- **No check for updates in the app.** The repo is private, and Wayleaf doesn't call out by itself.
- **Not signed.** A certificate costs money every year; Windows asks once instead.

## Testing

- **The samples are read once.** Reading them takes seconds, and nearly every test file used to do it again. Now one test
  reads them and the others get a copy, so what one file changes the others don't see. The browser tests do the same, and
  only the ones about the first start read a new folder.
- **The app tests are one program**, `tests/all.rs`, not one for each file: linking each took longer than many of them ran.
  `tests/places.rs` changes the environment, so it stays on its own.
- **The app and the browser are tested side by side** on GitHub.
- **A merge isn't tested twice.** When `main` holds exactly the files that passed on the pull request, its Test run says so
  and stops (`scripts/already_tested.sh`). When in doubt it tests.
- **One Rust version, written in the workflows.** A new one threw away what was cached, and its checker could fail a pull
  request that had nothing to do with it. Raise it in all three workflows and in the `smriti` cache keys at once.
- **No `apt-get` in Linux tests.** Default builds don't enable `heic`, and Linux uses `keyring`'s pure Rust `linux-native`
  backend instead of `libdbus`. Only `--features heic` needs `libheif-dev` on Linux.
- **Cached `smriti` and shared caption model cache.** All three workflows keep `target/<profile>/build/smriti` in a separate
  cache keyed by `git rev-parse HEAD:smriti`, the manifests, and the Rust version, restored after `rust-cache` so it is
  saved before `rust-cache` cleans workspace crates. `smriti` stays at `opt-level = 3` in dev and test builds so scanning
  and thumbnails stay fast. `models.yml` reuses `app`'s dependency and `smriti` caches read only. Release builds drop
  `codegen-units = 1` so ThinLTO compiles across all cores on Windows.
- **Faster test data and polling.** Rust and browser tests hard link immutable sample JPEGs outside `.photovault`, run
  browser test files two at a time with `--test-concurrency=2` so 4 core machines aren't starved, poll jobs more closely
  without shortening timeouts, draw quick test samples at 640 px, and avoid background site builds in `tests/ai.rs`
  tests that don't inspect sites.
- **Faster scanning for everyone too.** Thumbnail encoding uses a buffered writer, JPEG decoding opens each file once,
  `create_schema` runs in a single transaction, sharpness runs in parallel and writes in one transaction, place backfill
  skips already current libraries, site sizing binary searches its steps, and generated site files and ephemeral metadata
  use atomic rename without `sync_all`.

## Speed with a big library

- Timed on 12,000 photos: dates and places in about 20 seconds, trips can be
  made from then on, and small copies fill in behind (about 90 photos a
  second here; an SSD over USB will differ).
- The list of found trips is worked out once and kept until the photos
  change or a job runs, because with 238 trips it takes a second.
- Found trips are listed newest first. One whose days all sit inside a trip
  you already made is not offered again.
