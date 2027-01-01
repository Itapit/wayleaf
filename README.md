# Wayleaf

Turns photo trips into small, beautiful websites. It runs from the drive the photos are on, and the originals never leave
it.

![The trip editor: a cover, the first day and its photos, and the walk's route](docs/editor.jpg)

Wayleaf opens on all your photos, by day, month or year. It also finds the trips in them, and picks each day's best photos.
You change what you like and look at the finished site right on your computer. A trek with a GPX file gets a route map and
stages by day; a beach week gets a calmer page.

![Two finished sites on a phone: a trek and a beach week](docs/sites.jpg)

## Use it on Windows

1. Get the Windows zip: the newest one on [Releases](../../releases), under Assets. Wayleaf is
   in beta, and [CHANGELOG.md](CHANGELOG.md) says what each version brings.
2. Unpack it on the SSD and open `Wayleaf.exe`. There is nothing to install, and it opens in your browser. It isn't signed,
   so Windows may warn the first time: choose More info, then Run anyway.
3. Choose the folder that holds all your photos, or try the two sample trips.

To update, close Wayleaf and copy the new files over the old ones. Keep the folders `Trips`, `WayleafData` and `SmritiData`.
Settings says which version you have.

The first scan reads every photo once, so give a big library time. If Smriti has already indexed the folder, Wayleaf uses
its index.

Trips, settings and models stay in the Wayleaf folder, so the SSD works on another computer, whatever letter it gets. Before
unplugging, choose Settings, Close Wayleaf.

## What leaves your computer

| When | What | To whom |
| --- | --- | --- |
| You have photos in Israel | A download of Israel's place list from GeoNames, nothing sent about your photos | GeoNames |
| You install a model in Settings, or find faces the first time | A download, nothing sent | GitHub, Hugging Face |
| You let Wayleaf put videos on sites | A download of ffmpeg, nothing sent | PyPI |
| You turn on other devices in Settings | What they look at: copies of photos, and videos as they are. Over the home network, not the internet | Devices that typed your code |

Nothing else, and never an original photo. Captions are written on your computer.

Finished sites ask search engines to stay away unless you choose otherwise.

## On your phone, at home

In Settings, turn on "On your other devices", open the address it shows on a phone or another computer on the same Wi-Fi, and
type the code. They can look at everything and change nothing. Wayleaf has to be open on the main computer. If the page
doesn't load, Windows is probably blocking it: allow Wayleaf on private networks in Windows Security, Firewall.

## Settings worth knowing

- **Visual model** (about 790 MB): sees what photos show, for better picks. Runs on your computer.
- **Caption model** (3.4, 6.6 or 18.6 GB): writes a few captions a day, on your computer, with the names you gave
  people. Wayleaf picks the size that fits it. Hebrew needs a translator too (5.1 GB). A graphics card with 6 GB or more
  makes it faster, with 31 MB more to download. Read what it writes before you share a site.
- **Videos on sites** (39 MB): makes small copies of a trip's videos with ffmpeg, a program of its own under the GPL. It
  runs on your computer, and your videos stay as they are.
- **Finding faces** (about 270 MB, from the People page): groups faces into people you can name. Runs on your computer.

## Work on it

Rust and Svelte. The engine in `smriti/` comes from [Smriti](https://github.com/Itapit/photovault) 0.7.0 (`3b7ff970`,
Apache 2.0, by Virinchi Chivukula, Chekka Umesh Kumar and Smriti contributors), with its `LICENSE` and
`THIRD_PARTY_LICENSES.md` beside it. [DECISIONS.md](DECISIONS.md) says why things are as they are;
[PROGRESS.md](PROGRESS.md) says how to build and test, and [TODO.md](TODO.md) what is left.

Apache 2.0. The Windows zip lists the licences of everything inside. Place names are from
[GeoNames](https://www.geonames.org) (CC BY 4.0), borders from [Natural Earth](https://www.naturalearthdata.com).
