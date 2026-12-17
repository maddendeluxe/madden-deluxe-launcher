# Madden 09 Deluxe Launcher

This repository is being rebuilt as the launcher for Madden NFL 09 Deluxe on the PenguinScreen2 PS2 emulator, for
Linux and Windows.

**This is the new layout only.** It holds the workspace and three small placeholder crates that build. The launcher's
code, its build scripts and its installer arrive in the next change.

| Crate | Program | What it will hold |
|---|---|---|
| `crates/mdl-core` | (a library) | everything the launcher does: building Deluxe from a stock disc, PenguinScreen2, the texture pack, sessions |
| `crates/mdl-cli` | `mdlctl` | the command line |
| `crates/mdl-ui` | `mdl-launcher` | the window |

The NFL Street Reborn launcher this repository held before is no longer in the tree. It stays in the git history: the
last commit that holds it is `6f9d89983997b729e73754d41656c22538cdacdf`.

- Madden 09 Deluxe: <https://github.com/maddendeluxe/madden09deluxe>
- Discord: <https://discord.gg/yah4fb2hdh>

## Building

You need stable Rust (1.88 or newer): `cargo build`, `cargo test`.

## Credits and licence

This launcher is built on the NFL Street Reborn launcher by Adam (adampreddy on GitHub). Thank you, Adam.

The launcher is licensed under the GNU General Public License, version 2 or (at your option) any later version. The
full text is in [LICENSE](LICENSE).
