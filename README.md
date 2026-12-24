# Madden 09 Deluxe Launcher

A launcher for Madden NFL 09 Deluxe on the PenguinScreen2 PS2 emulator, for Linux and Windows. It builds Madden 09
Deluxe from your own legally obtained Madden NFL 09 (USA) PS2 disc image, installs PenguinScreen2, and installs the
Madden 09 Deluxe team's texture pack.

The launcher contains no game files, no BIOS and no emulator. You supply your own disc image and your own PlayStation 2
BIOS; everything else is downloaded from its own project and checked before it is used.

- Madden 09 Deluxe: <https://github.com/maddendeluxe/madden09deluxe>
- Discord: <https://discord.gg/yah4fb2hdh>

## What you need

- Your own Madden NFL 09 (USA) PlayStation 2 disc image (SLUS-21770), unmodified.
- Your own PlayStation 2 BIOS.
- Windows 10 or 11 (64-bit), or 64-bit Linux with glibc 2.35 or newer (Ubuntu 22.04 and later, SteamOS 3).
- A controller. You can plug one in at any time before you press Play.
- About 10 GB of free space: each Deluxe version is a full disc image, and the texture pack is large.

## Install

**Windows.** Download `Madden-09-Deluxe-Launcher-Setup-<version>.exe` from the
[releases page](https://github.com/maddendeluxe/madden-deluxe-launcher/releases) and run it. It installs for your user
only, needs no administrator rights, and installs Microsoft's WebView2 runtime if your system does not have it.

**Linux.** Download `Madden-09-Deluxe-Launcher-<version>-x86_64.AppImage` from the same page, make it executable and
run it:

```
chmod +x Madden-09-Deluxe-Launcher-*-x86_64.AppImage
./Madden-09-Deluxe-Launcher-*-x86_64.AppImage
```

Each release also carries a `SHA256SUMS` file. To check a download: `sha256sum -c SHA256SUMS --ignore-missing`.

## First run

The launcher walks you through nine steps and saves your progress after each one:

1. **Welcome.**
2. **PenguinScreen2.** The launcher downloads the newest release for you and checks it against the release's
   checksums (on Windows also its signature), or you choose a PenguinScreen2 you already have.
3. **Your stock disc.** You choose your disc image. It is only read. The newest Deluxe version is downloaded as a
   patch from the Madden Deluxe team and built into its own file, and the result is checked against the team's own
   checksum. Setup does not turn on any of the release's cheats; the Mods page lists them.
4. **BIOS folder.** The BIOS file is copied into the launcher's folder; yours is only read. A different BIOS already in
   the launcher's folder is moved to the folder beside it, never deleted.
5. **Memory cards** (optional). Cards you already have are copied in. A card that is already there is never replaced.
   Then, whether you copied cards or started with new ones, the release's roster memory card is put in the first
   free memory card slot (the launcher asks before using a slot you emptied).
6. **Controller.**
7. **Updates.** Whether the launcher installs its own updates by itself or asks first, and the same for texture
   updates. A first texture install (about 3 GB) is always asked.
8. **Preparing.** The launcher writes its own PenguinScreen2 settings, in its own folder. Your own PenguinScreen2
   profile is never touched.
9. **Ready.** Press Play.

## After setup

- **Play** starts the game in PenguinScreen2 with the launcher's settings, memory cards and texture pack. With a
  texture downloader that can run without its window, the Play page also installs and updates the textures in the
  background, with their progress and a Stop button; Play waits while that runs.
- **Settings**:
  - **Texture downloader** fetches the Madden Deluxe team's texture downloader from its releases and opens it pointed
    at the right folder and the texture release that matches your Deluxe version. It needs a team release that carries
    `linux-madden09.texturedownloader.zip` (Linux) or `windows-madden09.texturedownloader.zip` (Windows); without one,
    the button opens the team's downloads page.
  - **Texture updates**: by themselves, or Ask me first, when the Play page offers each update with a button.
  - **Launcher** checks for a new launcher. A new version is downloaded, checked against the release's checksums and
    put in place. On Linux the previous AppImage is kept beside the new one as `<name>.previous`.
  - **PenguinScreen2** downloads a newer PenguinScreen2 beside the one you have. Nothing is replaced: you choose
    which version plays.
  - **Deluxe versions** builds a newer Deluxe version into its own file and lets you switch between the versions you
    keep.
- **Mods** turns the texture pack's optional mods on and off, and lists the Deluxe release's cheats for your version,
  each with its own switch. Every cheat starts off. Cheats that change the same part of the game (the team's
  alternative Superstar cameras) can only be on one at a time. A cheat file you changed or put there yourself is left
  as it is. The team marks some cheats as tests: they may not work yet. A cheat you turned on that a newer release of
  the same version no longer has is removed the next time you open the list (unless you changed its file).

On Windows the installer also registers a `maddendeluxe://` link. Opening such a link only starts the launcher, or
brings its window forward.

## Where your files are

|                                                                         | Windows                            | Linux                                   |
| ----------------------------------------------------------------------- | ---------------------------------- | --------------------------------------- |
| Launcher data (Deluxe versions, memory cards, settings, PenguinScreen2) | `%APPDATA%\Madden Deluxe Launcher` | `~/.local/share/Madden Deluxe Launcher` |

Uninstalling the launcher on Windows removes the program only. Your Deluxe versions, memory cards and settings stay.

## Command line

`mdlctl` is the launcher's command line, working on the same files as the window. It builds and updates Deluxe
versions, downloads PenguinScreen2, binds controllers, starts the game and checks for launcher updates. It does not
run the setup steps (copying the BIOS and memory cards is done in the window). Removing an old Deluxe version is done
only here, with `mdlctl versions prune`, which removes nothing without `--yes`. `mdlctl --help` lists the commands.
On Windows it is installed beside the launcher. On Linux it is inside the AppImage (`--appimage-extract` unpacks it to `squashfs-root/usr/bin`).

## Known issues

### Washed-out title screen and menus with the texture pack

If the picture looks washed out, it's because the alpha transparency in the Madden 09 Deluxe texture pack needs to be
fixed. Most of the pack's PNG textures use the PC alpha scale (255 = opaque), but the PS2 expects 128 = opaque, so those
textures draw too bright. The fix belongs in the texture pack. The launcher installs the team's textures exactly as
published.

### Windows warns about the installer

The Windows installer is not signed yet, so Windows SmartScreen may say it protected your PC. Check your download
against the release's `SHA256SUMS`, then choose **More info** and **Run anyway**.

## Building from source

You need Rust 1.88 or newer. The release build uses **Rust 1.98.1**, and that is the version the launcher is tested
with. On Rust 1.100.1 the tests pass and the Linux AppImage builds, but the Windows programs cross-built from Linux
(`--target x86_64-pc-windows-gnu`) do not: Tauri's build step (tauri-build 2.6.3) fails with "No such file or
directory" under that version's new layout of build folders. Use 1.98.1 for the Windows build.

- **Linux, tests and a build:** `installer/linux/build.sh` (runs in a container; see `installer/linux/Containerfile`
  for the packages if you build on your own system).
- **Linux AppImage:** `installer/linux/package.sh <version>`.
- **Windows installer:** `installer\windows\fetch-xdelta3.ps1`, then `installer\windows\build.ps1 -Version <version>`
  (needs Inno Setup 6, and SDL 3 from `installer/sdl3/build-sdl3.sh --windows`).
- **A release's files:** `installer/make-release.py` names the AppImage and the installer the way the launcher's
  update check expects and writes `SHA256SUMS`.

`.github/workflows/build.yml` does all of this on GitHub: it runs the tests and builds the three release files on
every push, and attaches them to a draft release when a tag `v<version>` is pushed.

## Credits and licence

This launcher is built on the NFL Street Reborn launcher by Adam (adampreddy on GitHub). Thank you, Adam.

The launcher is licensed under the GNU General Public License, version 2 or (at your option) any later version. The
full text is in [LICENSE](LICENSE).

Two programs ship beside the launcher under their own licences, each with its licence text in the package:
[SDL 3](https://libsdl.org) (zlib licence) reads the controllers, and [xdelta3](https://github.com/jmacd/xdelta-gpl)
(GNU GPL version 2, shipped with its source) applies the Deluxe patches. The Linux AppImage also carries the GTK and
WebKitGTK libraries the window needs, under their own licences (mostly the LGPL); each one's copyright file, which
holds its licence, is in the AppImage under `usr/share/licenses/system`.

The programs are built from open-source Rust crates. Their licence texts are in one file in the package:
`licenses\rust-crates\THIRD-PARTY.txt` in the Windows install folder, `usr/share/licenses/rust-crates/THIRD-PARTY.txt`
in the AppImage. `installer/third-party-licences.sh` writes it for the AppImage and the Windows cross-build; a
Windows build made on Windows (`installer/windows/build.ps1`) writes it itself.

The launcher's programs include the controller list from
[SDL_GameControllerDB](https://github.com/mdqinc/SDL_GameControllerDB) (zlib licence, copyright Sam Lantinga), in
`assets/sdl/game_controller_db.txt`. Its licence text is in `assets/sdl/LICENSE.txt` and in the package.

This project is not affiliated with or endorsed by Electronic Arts, the NFL or Sony.
