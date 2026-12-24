# Release notes

## 1.0.1: texture updates, graphics, and the texture pack folder

- **Textures install and update in the background.** With a texture downloader that can run without its window, the
  launcher runs it in the background. The Play page shows its progress with Stop beside it, and Play waits until it has
  finished; press Stop to play straight away. Try again carries on from the files it already has. With an older texture
  downloader, the buttons open its window as before.
- **The first texture install asks first.** When the version you play has no texture pack, the Play page says so with
  its size (about 3 GB), and installs it only when you press Install textures. Not now plays without textures and asks
  again the next time the launcher opens.
- **Texture updates: by themselves, or Ask me first.** Updates, and moving a pack to the version you play, run by
  themselves unless you choose Ask me first, in Settings or in setup's Updates step. With Ask me first, the Play page
  offers the update with a button.
- **Texture updates.** When the Madden Deluxe team updates the textures, the Play page and Settings say an update is
  available, and the texture downloader's Sync downloads only the files that changed. The launcher checks at most every
  30 minutes, and never while you play.
- **Textures for a new Deluxe version.** When the version you play has no texture pack but another version has one,
  Move textures here gives that pack to the version you play, and the texture downloader updates it, downloading only
  what changed instead of the whole pack. The other version then plays without textures until you move them back. When
  the team says a version needs newer textures than yours, Play asks you to update them first.
- Both need a texture downloader whose Sync works without a GitHub token. With an older one the launcher says so and
  changes nothing.
- **Graphics: Performance or Steam Deck.** Settings has a Graphics choice. Performance is the Madden Deluxe team's
  settings for a strong PC, at four times the resolution. Steam Deck uses twice the resolution and is the launcher's
  choice until you pick one; its values are a first guess until the team's own Steam Deck settings arrive. The
  launcher writes them for its own copy of PenguinScreen2 at every Play. A setting you change in PenguinScreen2 itself
  stays as you set it.
- **Choose where the texture pack goes.** Settings shows the folder the texture pack goes in, beside the Texture
  downloader button, and where that folder comes from. Change folder picks another one: the texture downloader then
  installs there and Play loads the pack from there. When it is not your PenguinScreen2's own textures folder,
  Settings says so, because PenguinScreen2 opened on its own does not look there. Use my PenguinScreen2's folder goes
  back. A texture pack already installed moves to the new folder the next time you press Play, the same way it moves
  when you change your PenguinScreen2 folder. Your own PenguinScreen2 settings are not changed.
- **Texture mods always come from the installed pack.** The earlier "Texture pack folder" setting is gone from
  Settings. It never changed where the pack was installed or loaded from; it only made the Mods page and Play read
  the mods from another folder, which could list mods the installed pack does not have, or none at all. A value it
  saved is no longer used. If you kept mods of your own in another folder, copy each mod's folder into the MODS
  folder beside the installed pack; the texture downloader's sync leaves that folder alone. `mdlctl textures use
  --from` is gone with it; `--mods-dir` still names a mods folder outright.
- **Mods that are turned on but not in the pack are shown.** A mod that is turned on, but that the installed pack's
  mods folder does not have, was skipped at Play without a word. The Mods page now lists it, marked, with a switch
  to turn it off.
- **A textures folder shared with PCSX2.** When the folder the pack goes in also holds a texture pack in the layout
  PCSX2 uses, the launcher says so under the folder in Settings and on the Mods page: PenguinScreen2 does not load
  that copy, the texture downloader installs PenguinScreen2's pack beside it, and that copy stays if you also use the
  folder with PCSX2. Before, it was called an older downloader's copy that could be deleted.
- **A folder change moves only the launcher's texture pack.** When you change the folder the pack goes in, or your
  PenguinScreen2 folder, the next Play moves the Deluxe pack, its mods and the folders the launcher set aside, and
  nothing else. Before, it moved the game's whole textures folder, so a folder shared with PCSX2 lost PCSX2's own
  pack, and loose textures of your own went along too. A folder that holds no pack of the launcher's has nothing to
  move, so the new folder is used at once. The pack goes in beside loose textures the new folder already holds, and
  still never beside another named pack. 1.0.0 had the old behaviour when "Your PenguinScreen2 folder" was changed.
- **A texture pack lock left behind on Windows no longer blocks.** The launcher and the texture downloader mark the
  pack while one of them changes it. When that program was stopped, crashed or lost power on Windows, the mark could
  keep the pack locked until its file was deleted by hand. The launcher now records when it took the mark and knows
  one whose program has gone; the texture downloader's matching fix comes with its next release.
- **The reason an action did nothing stays on the page.** When Play or a folder button is refused, for example because
  PenguinScreen2 is already running, the window now keeps the reason on the page. In 1.0.0 the page cleared it at once,
  so the button seemed to do nothing.

## 1.0.0: first release

The first release of the Madden 09 Deluxe Launcher, for Windows and Linux.

### What it does

- **Builds Madden 09 Deluxe from your own disc.** You choose your own unmodified Madden NFL 09 (USA) disc image. The
  launcher downloads the newest Deluxe version as a patch from the Madden Deluxe team, builds it into its own file and
  checks it against the team's own checksum. Your disc image is only read.
- **Installs PenguinScreen2 for you.** It downloads PenguinScreen2 from its releases and checks it against the
  release's checksums, or you choose a PenguinScreen2 you already have. The launcher keeps its own PenguinScreen2
  settings in its own folder; your own PenguinScreen2 profile is never touched.
- **Sets up the rest in nine saved steps,** from Welcome to Ready: your BIOS (copied, yours is only read), your memory
  cards (copied, never replaced), the release's roster memory card, your controller, and whether launcher updates
  install by themselves.
- **Play** starts the game with the launcher's settings, memory cards and texture pack.
- **Texture pack:** the Texture downloader button fetches the Madden Deluxe team's texture downloader and opens it
  pointed at the launcher's folder and the texture release that matches your Deluxe version. On Windows it needs a
  team release that carries `windows-madden09.texturedownloader.zip`; until one does, the button opens the team's
  downloads page. The Mods page turns the pack's optional mods on and off.
- **Cheats:** the Mods page lists the Deluxe release's cheats for your version, each with a switch. Every cheat starts
  off, and cheats that change the same part of the game (the alternative Superstar cameras) are one at a time.
- **Keeps versions side by side:** a newer Deluxe version or a newer PenguinScreen2 is added beside the one you have,
  and you choose which one plays.
- **Updates itself** from this repository's releases, after checking the download against the release's checksums. You
  choose in setup whether it asks first. On Linux the previous AppImage is kept beside the new one as
  `<name>.previous`.
- **Command line:** `mdlctl` works on the same files as the window. It does not run the setup steps; removing an old
  Deluxe version is done only there (`mdlctl versions prune`).

### Downloads

- Windows 10 or 11 (64-bit): `Madden-09-Deluxe-Launcher-Setup-1.0.0.exe`
- Linux (64-bit, glibc 2.35 or newer, SteamOS 3 included): `Madden-09-Deluxe-Launcher-1.0.0-x86_64.AppImage`
- `SHA256SUMS` for both. To check a download: `sha256sum -c SHA256SUMS --ignore-missing`.

### Known issues

- **Washed-out title screen and menus with the texture pack.** If the picture looks washed out, it's because the alpha
  transparency in the Madden 09 Deluxe texture pack needs to be fixed. Most of the pack's PNG textures use the PC alpha
  scale (255 = opaque), but the PS2 expects 128 = opaque, so those textures draw too bright. The fix belongs in the
  texture pack. The launcher installs the team's textures exactly as published.
- **Windows warns about the installer.** The installer is not signed yet, so Windows SmartScreen may say it protected
  your PC. Check your download against the release's `SHA256SUMS`, then choose **More info** and **Run anyway**.

### Credits

Built on the NFL Street Reborn launcher by Adam (adampreddy on GitHub). SDL 3 (zlib licence) reads the controllers and
xdelta3 (GNU GPL version 2, shipped with its source) applies the Deluxe patches.
