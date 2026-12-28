# Wayleaf

Turns photo trips into small, beautiful websites. It runs from the drive the photos are on, and the originals never leave
it.

![The trip editor: a cover, the first day and its photos, and the walk's route](docs/editor.jpg)

Wayleaf reads your photo folder, finds the trips in it, and picks each day's best photos. You change what you like, look at
the site, and put it online with your own free Vercel account. A trek with a GPX file gets a route map and stages by day; a
beach week gets a calmer page.

![Two finished sites on a phone: a trek and a beach week](docs/sites.jpg)

## Use it on Windows

1. Get `Wayleaf-Windows-x64-Portable.zip`: from [Releases](../../releases) once there is one, until then from the newest
   green run of [Windows](../../actions/workflows/windows.yml), under Artifacts.
2. Unpack it on the SSD and open `Wayleaf.exe`. There is nothing to install, and it opens in your browser. It isn't signed,
   so Windows may warn the first time: choose More info, then Run anyway.
3. Choose the folder that holds all your photos, or try the two sample trips.

The first scan reads every photo once, so give a big library time. If Smriti has already indexed the folder, Wayleaf uses
its index.

Trips, settings and models stay in the Wayleaf folder, so the SSD works on another computer, whatever letter it gets. Keys
are the exception: each computer keeps its own. Before unplugging, choose Settings, Close Wayleaf.

## What leaves your computer

| When | What | To whom |
| --- | --- | --- |
| You publish a trip | The finished site: resized copies without place, camera or time inside, and the words and map on the page | Your Vercel account |
| You let Claude help with a trip | A copy, 860 pixels at most, of each photo you approved, with its town and time of day | Anthropic |
| You have photos in Israel | A download of Israel's place list from GeoNames, nothing sent about your photos | GeoNames |
| You install a model in Settings, or find faces the first time | A download, nothing sent | GitHub, Hugging Face |

Nothing else, and never an original. Claude is off until you switch it on for a trip. Anthropic keeps what Claude Opus 5.6
receives for 30 days. `sent-to-claude.txt` in the trip's folder lists what was sent.

Published sites ask search engines to stay away unless you choose otherwise, but anyone with the address can open them.

## Settings worth knowing

- **Vercel token**: needed once to publish. Make one at [vercel.com/account/settings/tokens](https://vercel.com/account/settings/tokens).
- **Visual model** (about 790 MB): sees what photos show, for better picks. Runs on your computer.
- **Caption model** (4.3, 6.1 or 7.2 GB): writes a line under each photo, on your computer. Wayleaf picks
  the size that fits it. Hebrew needs a translator too (2.5 or 7.3 GB). Read what it writes before you publish.
- **Finding faces** (about 270 MB, from the People page): groups faces into people you can name. Runs on your computer.
- **Claude key**: only if you want Claude's captions. Make one at [platform.claude.com](https://platform.claude.com/settings/keys).

Keys are kept in Windows Credential Manager, not on the SSD.

## Work on it

Rust and Svelte, on [Smriti](https://github.com/Itapit/photovault)'s engine. [DECISIONS.md](DECISIONS.md) says why things
are as they are; [PROGRESS.md](PROGRESS.md) says how to build and test, and what is left.

Apache 2.0. The Windows zip lists the licences of everything inside. Place names are from
[GeoNames](https://www.geonames.org) (CC BY 4.0), borders from [Natural Earth](https://www.naturalearthdata.com).
