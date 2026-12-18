# Release notes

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
