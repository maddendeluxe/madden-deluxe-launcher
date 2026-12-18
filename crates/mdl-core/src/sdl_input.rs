//! The pads as PenguinScreen2 sees them, asked of SDL itself.
//!
//! PenguinScreen2 reads every pad through SDL 3 (`SDLInputSource`). Which
//! devices it opens, the number `<n>` in `SDL-<n>` each gets, and the name of
//! every control (`FaceSouth`, `+LeftTrigger`, `JoyButton3`, ...) all come from
//! SDL: its Linux and HIDAPI drivers, its controller database and the hints
//! PenguinScreen2 sets. The launcher does not work these out again. It loads
//! the same SDL release, sets the same hints, points it at the same database,
//! opens the devices the way `SDLInputSource::OpenDevice` does and reads the
//! presses from SDL's own events, so what it writes is what PenguinScreen2
//! resolves.
//!
//! # Which SDL
//!
//! SDL 3.4.12, the release PenguinScreen2 builds against (`SDL3-3.4.12` in
//! PenguinScreen2's `build-dependencies-qt.sh`, sha256 `f07b958a...db7`). The library
//! is loaded at run time, never linked, and refused unless `SDL_GetVersion`
//! says 3.4.12. It is looked for, in order:
//!
//! 1. the file named by [`LIBRARY_ENV`] (tests and dry runs);
//! 2. beside the selected PenguinScreen2 program when it is a program in a
//!    folder (its own copy, so exactly its SDL);
//! 3. beside the launcher (`libSDL3.so.0`, or `SDL3.dll` on Windows), the copy
//!    the launcher ships, built from the same pinned source with PenguinScreen2's
//!    cmake options (`installer/sdl3/build-sdl3.sh`).
//!
//! SDL is zlib-licensed; so is the controller database.
//!
//! # Which controller database
//!
//! The one PenguinScreen2 would read (`SDLInputSource::SetHints`): the
//! `game_controller_db.txt` in its data folder (the folder above `inis`) when
//! there is one; else the one in its program's `resources` folder, read from
//! inside the AppImage when the program is one; else, when the launcher cannot
//! tell, the copy the launcher carries ([`SHIPPED_DB`], the file of the same
//! PenguinScreen2 build). A program in a folder whose `resources` has no
//! database gets none, as PenguinScreen2 does.
//!
//! # Numbers
//!
//! Every device is opened in the order SDL announces it, a gamepad on
//! `SDL_EVENT_GAMEPAD_ADDED` and any other joystick on `SDL_EVENT_JOYSTICK_ADDED`,
//! and keeps SDL's player index unless it is missing or another device already
//! has it, when it takes the lowest free number (`GetFreePlayerId`). That is
//! the number PenguinScreen2 gives it, as long as the devices are the same when
//! it starts.

// `unsafe` is denied crate-wide (see lib.rs). This module is the one place it
// is allowed: calling SDL's C functions through the loaded library. Each call
// is a plain C call with the argument types SDL 3.4.12's headers declare;
// pointers SDL returns are used only while the object they belong to is open.
#![allow(unsafe_code)]

use std::collections::{BTreeMap, VecDeque};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::controller::bind::{Signal, SignalSource};
use crate::devices::sdl::{Pad, Source, View};
use crate::ini::IniDocument;

/// The SDL release PenguinScreen2 builds against.
pub const SDL_VERSION: (i32, i32, i32) = (3, 4, 12);

/// A path to an SDL 3.4.12 library to load before any other.
pub const LIBRARY_ENV: &str = "MDL_SDL3_LIBRARY";

/// The database's file name, where PenguinScreen2 looks for it.
pub const DB_FILE: &str = "game_controller_db.txt";

/// The controller database of the PenguinScreen2 build the launcher is made
/// for (PenguinScreen2's `bin/resources/game_controller_db.txt`, sha256
/// `9ef7e051...5953`), used when the player's own cannot be read.
pub const SHIPPED_DB: &str = include_str!("../../../assets/sdl/game_controller_db.txt");

/// Where the launcher keeps a database it had to write out (read from inside
/// an AppImage, or its own copy), beside PenguinScreen2's settings. Never
/// `game_controller_db.txt` in the data folder: PenguinScreen2 would read that.
pub const DB_COPY: &str = "launcher-controller-db.txt";

#[cfg(windows)]
const LIBRARY_NAME: &str = "SDL3.dll";
#[cfg(not(windows))]
const LIBRARY_NAME: &str = "libSDL3.so.0";

/// What a session needs to start SDL as PenguinScreen2 will.
#[derive(Debug, Clone, Default)]
pub struct Setup {
    /// The PenguinScreen2 program the player selected, when known.
    pub runtime_exe: Option<PathBuf>,
    /// PenguinScreen2's `inis` folder (its data folder is the one above).
    pub inis: Option<PathBuf>,
    /// The hints PenguinScreen2 sets, in its order ([`penguinscreen2_hints`]).
    pub hints: Vec<(String, String)>,
    /// The `[SDLHints]` pairs alone (the last of `hints`), for the fallback
    /// reading of the system.
    pub player_hints: Vec<(String, String)>,
}

impl Setup {
    /// A setup for this settings file and program.
    pub fn new(runtime_exe: Option<PathBuf>, inis: Option<PathBuf>, settings: Option<&IniDocument>) -> Setup {
        Setup {
            runtime_exe,
            inis,
            hints: penguinscreen2_hints(settings),
            player_hints: settings.map(crate::controller::ps2::sdl_hints).unwrap_or_default(),
        }
    }
}

/// `StringUtil::FromChars<bool>`, as `GetBoolValue` reads a value.
fn ini_bool(doc: Option<&IniDocument>, section: &str, key: &str, default: bool) -> bool {
    let Some(doc) = doc else { return default };
    let value = doc
        .pairs_in(&|s: &str| s.eq_ignore_ascii_case(section))
        .into_iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v);
    match value.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("true" | "yes" | "on" | "1") => true,
        Some("false" | "no" | "off" | "0") => false,
        _ => default,
    }
}

/// The hints `SDLInputSource::SetHints` sets after the database, in order:
/// its fixed ones, from the `[InputSources]` settings, then every
/// `[SDLHints]` pair.
pub fn penguinscreen2_hints(doc: Option<&IniDocument>) -> Vec<(String, String)> {
    let flag = |b: bool, on: &str| if b { on.to_string() } else { "0".to_string() };
    let mut out = vec![
        ("SDL_JOYSTICK_RAWINPUT".to_string(), flag(ini_bool(doc, "InputSources", "SDLRawInput", false), "1")),
        (
            "SDL_JOYSTICK_ENHANCED_REPORTS".to_string(),
            flag(ini_bool(doc, "InputSources", "SDLControllerEnhancedMode", true), "auto"),
        ),
        (
            "SDL_JOYSTICK_HIDAPI_PS5_PLAYER_LED".to_string(),
            flag(ini_bool(doc, "InputSources", "SDLPS5PlayerLED", true), "1"),
        ),
        ("SDL_JOYSTICK_HIDAPI_WII".to_string(), "1".to_string()),
    ];
    if cfg!(windows) {
        out.push(("SDL_JOYSTICK_HIDAPI_PS3_SIXAXIS_DRIVER".to_string(), "1".to_string()));
    } else {
        out.push(("SDL_JOYSTICK_HIDAPI_PS3".to_string(), "1".to_string()));
    }
    if let Some(doc) = doc {
        out.extend(crate::controller::ps2::sdl_hints(doc));
    }
    out
}

/// Where the database came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbSource {
    /// `game_controller_db.txt` in PenguinScreen2's data folder.
    DataFolder(PathBuf),
    /// The selected PenguinScreen2's own `resources` copy.
    Emulator(PathBuf),
    /// The selected PenguinScreen2 is a program in a folder without one, so
    /// PenguinScreen2 reads none either.
    None,
    /// The launcher's own copy, because it could not read the player's.
    Launcher,
}

/// The database PenguinScreen2 would read, and the file SDL is given.
pub fn controller_db(setup: &Setup) -> (DbSource, Option<PathBuf>) {
    if let Some(inis) = &setup.inis {
        if let Some(data) = inis.parent() {
            let user = data.join(DB_FILE);
            if user.is_file() {
                return (DbSource::DataFolder(user.clone()), Some(user));
            }
        }
    }
    let copy_out = |text: &[u8]| -> Option<PathBuf> {
        let inis = setup.inis.as_ref()?;
        let path = inis.join(DB_COPY);
        if std::fs::read(&path).ok().as_deref() != Some(text) {
            std::fs::create_dir_all(inis).ok()?;
            std::fs::write(&path, text).ok()?;
        }
        Some(path)
    };
    if let Some(exe) = &setup.runtime_exe {
        if crate::appimage::is_appimage(exe) {
            let inside = crate::appimage::files_under(exe, "usr/bin/resources", |p| p == DB_FILE);
            if let Some((_, bytes)) = inside.and_then(|f| f.into_iter().next()) {
                if let Some(path) = copy_out(&bytes) {
                    return (DbSource::Emulator(exe.clone()), Some(path));
                }
            }
        } else if let Some(bin) = exe.parent() {
            if exe.is_file() {
                let file = bin.join("resources").join(DB_FILE);
                return if file.is_file() { (DbSource::Emulator(file.clone()), Some(file)) } else { (DbSource::None, None) };
            }
        }
    }
    let path = copy_out(SHIPPED_DB.as_bytes()).or_else(|| {
        let path = std::env::temp_dir().join(format!("mdl-{}-{DB_COPY}", std::process::id()));
        std::fs::write(&path, SHIPPED_DB).ok().map(|()| path)
    });
    (DbSource::Launcher, path)
}

/// The SDL libraries to try, in order ([module docs](self)).
pub fn library_candidates(setup: &Setup) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os(LIBRARY_ENV) {
        out.push(PathBuf::from(p));
    }
    if let Some(exe) = &setup.runtime_exe {
        if !crate::appimage::is_appimage(exe) {
            if let Some(bin) = exe.parent() {
                out.push(bin.join(LIBRARY_NAME));
                out.push(bin.join("..").join("lib").join(LIBRARY_NAME));
            }
        }
    }
    if let Some(bin) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        out.push(bin.join(LIBRARY_NAME));
        out.push(bin.join("..").join("lib").join(LIBRARY_NAME));
    }
    out
}

// ---------------------------------------------------------------------------
// The C interface (SDL 3.4.12 headers)
// ---------------------------------------------------------------------------

const SDL_INIT_JOYSTICK: u32 = 0x0000_0200;
const SDL_INIT_HAPTIC: u32 = 0x0000_1000;
const SDL_INIT_GAMEPAD: u32 = 0x0000_2000;
const INIT_FLAGS: u32 = SDL_INIT_JOYSTICK | SDL_INIT_GAMEPAD | SDL_INIT_HAPTIC;

const EV_JOYSTICK_AXIS: u32 = 0x600;
const EV_JOYSTICK_HAT: u32 = 0x602;
const EV_JOYSTICK_BUTTON_DOWN: u32 = 0x603;
const EV_JOYSTICK_BUTTON_UP: u32 = 0x604;
const EV_JOYSTICK_ADDED: u32 = 0x605;
const EV_JOYSTICK_REMOVED: u32 = 0x606;
const EV_GAMEPAD_AXIS: u32 = 0x650;
const EV_GAMEPAD_BUTTON_DOWN: u32 = 0x651;
const EV_GAMEPAD_BUTTON_UP: u32 = 0x652;
const EV_GAMEPAD_ADDED: u32 = 0x653;
const EV_GAMEPAD_REMOVED: u32 = 0x654;

const BINDTYPE_BUTTON: c_int = 1;
const BINDTYPE_AXIS: c_int = 2;

/// `SDL_Event`: a 128-byte union. Fields are read at their offsets: `type`
/// at 0, `which` at 16, then the axis, button or hat index at 20, a button's
/// `down` or a hat's value at 21, an axis value at 24.
#[repr(C, align(8))]
struct RawEvent([u8; 128]);

impl RawEvent {
    fn u32_at(&self, at: usize) -> u32 {
        u32::from_ne_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }
    fn i16_at(&self, at: usize) -> i16 {
        i16::from_ne_bytes([self.0[at], self.0[at + 1]])
    }
}

/// `SDL_GamepadBinding`: the input side is read (type, then a button index
/// or an axis index first in the union).
#[repr(C)]
struct RawBinding {
    input_type: c_int,
    input: [c_int; 3],
    output_type: c_int,
    output: [c_int; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid([u8; 16]);

type P = *mut c_void;

/// The SDL functions the launcher calls.
struct Api {
    _lib: libloading::Library,
    get_version: unsafe extern "C" fn() -> c_int,
    set_hint: unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    init_subsystem: unsafe extern "C" fn(u32) -> bool,
    quit_subsystem: unsafe extern "C" fn(u32),
    quit: unsafe extern "C" fn(),
    get_error: unsafe extern "C" fn() -> *const c_char,
    pump_events: unsafe extern "C" fn(),
    poll_event: unsafe extern "C" fn(*mut RawEvent) -> bool,
    is_gamepad: unsafe extern "C" fn(u32) -> bool,
    open_gamepad: unsafe extern "C" fn(u32) -> P,
    gamepad_joystick: unsafe extern "C" fn(P) -> P,
    open_joystick: unsafe extern "C" fn(u32) -> P,
    close_gamepad: unsafe extern "C" fn(P),
    close_joystick: unsafe extern "C" fn(P),
    joystick_id: unsafe extern "C" fn(P) -> u32,
    gamepad_player_index: unsafe extern "C" fn(P) -> c_int,
    joystick_player_index: unsafe extern "C" fn(P) -> c_int,
    gamepad_name: unsafe extern "C" fn(P) -> *const c_char,
    joystick_name: unsafe extern "C" fn(P) -> *const c_char,
    joystick_vendor: unsafe extern "C" fn(P) -> u16,
    joystick_product: unsafe extern "C" fn(P) -> u16,
    joystick_type: unsafe extern "C" fn(P) -> c_int,
    joystick_path: unsafe extern "C" fn(P) -> *const c_char,
    joystick_serial: unsafe extern "C" fn(P) -> *const c_char,
    joystick_guid: unsafe extern "C" fn(P) -> Guid,
    guid_to_string: unsafe extern "C" fn(Guid, *mut c_char, c_int),
    gamepad_bindings: unsafe extern "C" fn(P, *mut c_int) -> *mut *mut RawBinding,
    gamepad_mappings: unsafe extern "C" fn(*mut c_int) -> *mut *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    num_axes: unsafe extern "C" fn(P) -> c_int,
    num_buttons: unsafe extern "C" fn(P) -> c_int,
    axis_initial_state: unsafe extern "C" fn(P, c_int, *mut i16) -> bool,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SDL")
    }
}

// SAFETY: the function pointers are plain C entry points of a library that is
// never unloaded; every call is made while holding `SESSION`.
unsafe impl Send for Api {}
unsafe impl Sync for Api {}

impl Api {
    fn load(path: &Path) -> Result<Api, String> {
        // SAFETY: loading a library runs its initialisers; only files named
        // as SDL 3 are loaded, and the version is checked before any other call.
        let lib = unsafe { libloading::Library::new(path) }.map_err(|e| e.to_string())?;
        fn get<T: Copy>(lib: &libloading::Library, name: &str) -> Result<T, String> {
            let c = format!("{name}\0");
            // SAFETY: the symbol is SDL's, and every caller names the type its
            // header declares for it.
            let s = unsafe { lib.get::<T>(c.as_bytes()) }.map_err(|e| format!("{name}: {e}"))?;
            Ok(*s)
        }
        macro_rules! sym {
            ($name:literal) => {
                get(&lib, $name)?
            };
        }
        let api = Api {
            get_version: sym!("SDL_GetVersion"),
            set_hint: sym!("SDL_SetHint"),
            init_subsystem: sym!("SDL_InitSubSystem"),
            quit_subsystem: sym!("SDL_QuitSubSystem"),
            quit: sym!("SDL_Quit"),
            get_error: sym!("SDL_GetError"),
            pump_events: sym!("SDL_PumpEvents"),
            poll_event: sym!("SDL_PollEvent"),
            is_gamepad: sym!("SDL_IsGamepad"),
            open_gamepad: sym!("SDL_OpenGamepad"),
            gamepad_joystick: sym!("SDL_GetGamepadJoystick"),
            open_joystick: sym!("SDL_OpenJoystick"),
            close_gamepad: sym!("SDL_CloseGamepad"),
            close_joystick: sym!("SDL_CloseJoystick"),
            joystick_id: sym!("SDL_GetJoystickID"),
            gamepad_player_index: sym!("SDL_GetGamepadPlayerIndex"),
            joystick_player_index: sym!("SDL_GetJoystickPlayerIndex"),
            gamepad_name: sym!("SDL_GetGamepadName"),
            joystick_name: sym!("SDL_GetJoystickName"),
            joystick_vendor: sym!("SDL_GetJoystickVendor"),
            joystick_product: sym!("SDL_GetJoystickProduct"),
            joystick_type: sym!("SDL_GetJoystickType"),
            joystick_path: sym!("SDL_GetJoystickPath"),
            joystick_serial: sym!("SDL_GetJoystickSerial"),
            joystick_guid: sym!("SDL_GetJoystickGUID"),
            guid_to_string: sym!("SDL_GUIDToString"),
            gamepad_bindings: sym!("SDL_GetGamepadBindings"),
            gamepad_mappings: sym!("SDL_GetGamepadMappings"),
            free: sym!("SDL_free"),
            num_axes: sym!("SDL_GetNumJoystickAxes"),
            num_buttons: sym!("SDL_GetNumJoystickButtons"),
            axis_initial_state: sym!("SDL_GetJoystickAxisInitialState"),
            _lib: lib,
        };
        // SAFETY: no arguments.
        let v = unsafe { (api.get_version)() };
        let (a, b, c) = SDL_VERSION;
        if v != a * 1_000_000 + b * 1000 + c {
            return Err(format!(
                "it is SDL {}.{}.{}, not {a}.{b}.{c}",
                v / 1_000_000,
                (v / 1000) % 1000,
                v % 1000
            ));
        }
        Ok(api)
    }

    fn text(&self, p: *const c_char) -> String {
        if p.is_null() {
            return String::new();
        }
        // SAFETY: SDL returns a NUL-terminated string that lives at least
        // until the next call on the same object.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    fn error(&self) -> String {
        // SAFETY: no arguments.
        self.text(unsafe { (self.get_error)() })
    }
}

/// The library, loaded once per process and never unloaded.
static API: OnceLock<(PathBuf, Api)> = OnceLock::new();
/// SDL keeps global state: one session at a time.
static SESSION: Mutex<()> = Mutex::new(());

fn api(setup: &Setup) -> Result<&'static (PathBuf, Api), String> {
    if let Some(a) = API.get() {
        return Ok(a);
    }
    let mut why = Vec::new();
    for path in library_candidates(setup) {
        if !path.is_file() {
            continue;
        }
        match Api::load(&path) {
            Ok(api) => return Ok(API.get_or_init(|| (path, api))),
            Err(e) => why.push(format!("{}: {e}", path.display())),
        }
    }
    if why.is_empty() {
        Err(format!("no {LIBRARY_NAME} was found beside the launcher or PenguinScreen2"))
    } else {
        Err(format!("no usable {LIBRARY_NAME} ({})", why.join("; ")))
    }
}

/// The gamepad control names PenguinScreen2 writes (`s_sdl_button_setting_names`).
const BUTTON_NAMES: [&str; 26] = [
    "FaceSouth", "FaceEast", "FaceWest", "FaceNorth", "Back", "Guide", "Start", "LeftStick", "RightStick",
    "LeftShoulder", "RightShoulder", "DPadUp", "DPadDown", "DPadLeft", "DPadRight", "Misc1", "Paddle1", "Paddle2",
    "Paddle3", "Paddle4", "Touchpad", "Misc2", "Misc3", "Misc4", "Misc5", "Misc6",
];
/// `s_sdl_axis_setting_names`.
const AXIS_NAMES: [&str; 6] = ["LeftX", "LeftY", "RightX", "RightY", "LeftTrigger", "RightTrigger"];

/// One device PenguinScreen2 will open.
#[derive(Debug)]
pub struct Device {
    /// SDL's instance id.
    pub instance: u32,
    /// The `<n>` of `SDL-<n>`.
    pub number: u32,
    /// Opened as a gamepad.
    pub gamepad: bool,
    /// The name PenguinScreen2 logs (the gamepad's name for a gamepad).
    pub name: String,
    /// SDL's joystick name, the same for a pad whatever its mapping says.
    pub joystick_name: String,
    pub vendor: u16,
    pub product: u16,
    /// The node or HID path SDL opened.
    pub path: String,
    /// The kernel's unique id for an event node, else SDL's serial.
    pub uniq: String,
    pub guid: String,
    /// SDL's `SDL_JoystickType` for it (`SDL_GetJoystickType`): 1 a gamepad,
    /// 4 a flight stick, 2 a wheel, 9 a throttle, ... (see [`plays_as_player`]).
    pub kind: i32,
    gp: P,
    js: P,
    button_used: Vec<bool>,
    axis_used: Vec<bool>,
}

impl Device {
    /// The device as a [`Pad`] of the launcher's view.
    pub fn pad(&self) -> Pad {
        let node = Path::new(&self.path).file_name().map(|n| n.to_string_lossy().into_owned());
        Pad {
            number: self.number,
            name: self.joystick_name.clone(),
            vendor: self.vendor,
            product: self.product,
            recognised: self.gamepad,
            uniq: self.uniq.clone(),
            event_node: node,
        }
    }
}

/// The kernel's `uniq` for `/dev/input/eventN`, read from sysfs.
fn kernel_uniq(path: &str) -> Option<String> {
    let node = path.strip_prefix("/dev/input/")?;
    if !node.starts_with("event") {
        return None;
    }
    let text = std::fs::read_to_string(format!("/sys/class/input/{node}/device/uniq")).ok()?;
    Some(text.trim().to_string())
}

/// A running SDL, set up as PenguinScreen2 sets it up.
#[derive(Debug)]
pub struct Session {
    api: &'static Api,
    _lock: MutexGuard<'static, ()>,
    /// The library loaded.
    pub library: PathBuf,
    /// Where the database came from.
    pub db: DbSource,
    /// How many mappings SDL loaded (PenguinScreen2 logs the same count).
    pub mappings: i32,
    /// Every device opened, in the order SDL announced it.
    pub devices: Vec<Device>,
    pending: VecDeque<(u32, Signal)>,
}

impl Session {
    /// Start SDL, then open every device it announces within a short wait.
    pub fn start(setup: &Setup) -> Result<Session, String> {
        let lock = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        let (library, api) = api(setup)?;
        let (db, db_file) = controller_db(setup);
        let hint = |k: &str, v: &str| {
            if let (Ok(k), Ok(v)) = (CString::new(k), CString::new(v)) {
                // SAFETY: two NUL-terminated strings SDL copies.
                unsafe { (api.set_hint)(k.as_ptr(), v.as_ptr()) };
            }
        };
        if let Some(file) = &db_file {
            hint("SDL_GAMECONTROLLERCONFIG_FILE", &file.to_string_lossy());
        }
        for (k, v) in &setup.hints {
            hint(k, v);
        }
        // SAFETY: plain flags.
        if !unsafe { (api.init_subsystem)(INIT_FLAGS) } {
            return Err(format!("SDL did not start: {}", api.error()));
        }
        let mut count: c_int = 0;
        // SAFETY: SDL fills `count` and returns one allocation, freed here.
        let maps = unsafe { (api.gamepad_mappings)(&mut count) };
        if !maps.is_null() {
            // SAFETY: SDL's own allocation.
            unsafe { (api.free)(maps.cast()) };
        }
        let mut s = Session {
            api,
            _lock: lock,
            library: library.clone(),
            db,
            mappings: count,
            devices: Vec::new(),
            pending: VecDeque::new(),
        };
        // PenguinScreen2 opens devices as their events arrive. Wait until
        // nothing new has come for a while, so slow drivers are counted.
        let start = Instant::now();
        let mut last = Instant::now();
        let mut seen = 0;
        while start.elapsed() < Duration::from_millis(1500) {
            s.pump();
            if s.devices.len() != seen {
                seen = s.devices.len();
                last = Instant::now();
            }
            if start.elapsed() >= Duration::from_millis(300) && last.elapsed() >= Duration::from_millis(200) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        s.pending.clear();
        Ok(s)
    }

    /// The launcher's view: every device, in PenguinScreen2's order.
    pub fn view(&self) -> View {
        View { pads: self.devices.iter().map(Device::pad).collect(), source: Source::Sdl }
    }

    /// [`Session::view`] without the devices a player would not play Madden
    /// with (flight sticks, wheels, throttles, ...): what setup offers as port
    /// 1. Each pad keeps its `SDL-<n>` number.
    pub fn player_view(&self) -> View {
        View {
            pads: self.devices.iter().filter(|d| plays_as_player(d.gamepad, d.kind)).map(Device::pad).collect(),
            source: Source::Sdl,
        }
    }

    /// The device numbered `number`.
    pub fn device(&self, number: u32) -> Option<&Device> {
        self.devices.iter().find(|d| d.number == number)
    }

    /// `SDLInputSource::GetFreePlayerId`.
    fn free_player_id(&self) -> u32 {
        (0u32..).find(|n| !self.devices.iter().any(|d| d.number == *n)).unwrap_or(0)
    }

    /// `SDLInputSource::OpenDevice`.
    fn open(&mut self, id: u32, gamepad: bool) {
        let a = self.api;
        // SAFETY: an instance id SDL just announced; a null return is handled.
        let (gp, js) = unsafe {
            if gamepad {
                let gp = (a.open_gamepad)(id);
                (gp, if gp.is_null() { std::ptr::null_mut() } else { (a.gamepad_joystick)(gp) })
            } else {
                (std::ptr::null_mut(), (a.open_joystick)(id))
            }
        };
        if js.is_null() {
            tracing::warn!("controller: SDL could not open device {id}: {}", a.error());
            return;
        }
        // SAFETY: `js` and `gp` are open.
        let instance = unsafe { (a.joystick_id)(js) };
        if self.devices.iter().any(|d| d.instance == instance) {
            // SAFETY: closing what was just opened.
            unsafe {
                if gamepad { (a.close_gamepad)(gp) } else { (a.close_joystick)(js) }
            }
            return;
        }
        // SAFETY: as above.
        let index = unsafe { if gamepad { (a.gamepad_player_index)(gp) } else { (a.joystick_player_index)(js) } };
        let number = match u32::try_from(index) {
            Ok(n) if !self.devices.iter().any(|d| d.number == n) => n,
            _ => self.free_player_id(),
        };
        // SAFETY: as above; strings are copied before the next call.
        let (name, joystick_name, vendor, product, path, serial, guid) = unsafe {
            let jn = a.text((a.joystick_name)(js));
            let name = if gamepad { a.text((a.gamepad_name)(gp)) } else { jn.clone() };
            let mut buf = [0 as c_char; 64];
            (a.guid_to_string)((a.joystick_guid)(js), buf.as_mut_ptr(), 64);
            (
                if name.is_empty() { "Unknown Device".to_string() } else { name },
                jn,
                (a.joystick_vendor)(js),
                (a.joystick_product)(js),
                a.text((a.joystick_path)(js)),
                a.text((a.joystick_serial)(js)),
                a.text(buf.as_ptr()),
            )
        };
        // SAFETY: as above.
        let (axes, buttons) = unsafe { ((a.num_axes)(js).max(0) as usize, (a.num_buttons)(js).max(0) as usize) };
        let mut button_used = vec![false; buttons];
        let mut axis_used = vec![false; axes];
        if gamepad {
            let mut n: c_int = 0;
            // SAFETY: SDL returns one allocation of `n` pointers, freed here.
            unsafe {
                let list = (a.gamepad_bindings)(gp, &mut n);
                if !list.is_null() {
                    for i in 0..n.max(0) as usize {
                        let b = &**list.add(i);
                        let at = usize::try_from(b.input[0]).unwrap_or(usize::MAX);
                        if b.input_type == BINDTYPE_AXIS && at < axes {
                            axis_used[at] = true;
                        }
                        if b.input_type == BINDTYPE_BUTTON && at < buttons {
                            button_used[at] = true;
                        }
                    }
                    (a.free)(list.cast());
                }
            }
        }
        let uniq = kernel_uniq(&path).unwrap_or(serial);
        // SAFETY: an open joystick, or null (then no call).
        let kind = if js.is_null() { 0 } else { unsafe { (a.joystick_type)(js) } };
        tracing::info!(
            "controller: SDL opened {} {id} (instance id {instance}, player id {number}): {name} [{guid}] {path}",
            if gamepad { "gamepad" } else { "joystick" }
        );
        self.devices.push(Device {
            instance,
            number,
            gamepad,
            name,
            joystick_name,
            vendor,
            product,
            path,
            uniq,
            guid,
            kind,
            gp,
            js,
            button_used,
            axis_used,
        });
    }

    fn close(&mut self, id: u32) {
        if let Some(at) = self.devices.iter().position(|d| d.instance == id) {
            let d = self.devices.remove(at);
            // SAFETY: an open device, closed once.
            unsafe {
                if d.gamepad { (self.api.close_gamepad)(d.gp) } else { (self.api.close_joystick)(d.js) }
            }
        }
    }

    /// Read SDL's queue, opening and closing devices as PenguinScreen2 does,
    /// and keep every press PenguinScreen2 would act on.
    fn pump(&mut self) {
        let a = self.api;
        // SAFETY: no arguments.
        unsafe { (a.pump_events)() };
        let mut ev = RawEvent([0; 128]);
        // SAFETY: `ev` is a 128-byte, 8-aligned buffer, the size of SDL_Event.
        while unsafe { (a.poll_event)(&mut ev) } {
            let kind = ev.u32_at(0);
            let which = ev.u32_at(16);
            match kind {
                EV_GAMEPAD_ADDED => self.open(which, true),
                EV_GAMEPAD_REMOVED => self.close(which),
                EV_JOYSTICK_ADDED => {
                    // SAFETY: an instance id.
                    if !unsafe { (a.is_gamepad)(which) } {
                        self.open(which, false);
                    }
                }
                EV_JOYSTICK_REMOVED => {
                    if self.devices.iter().any(|d| d.instance == which && !d.gamepad) {
                        self.close(which);
                    }
                }
                _ => {
                    if let Some(signal) = self.signal(kind, which, &ev) {
                        self.pending.push_back((which, signal));
                    }
                }
            }
        }
    }

    /// What `SDLInputSource`'s handlers would act on for this event.
    fn signal(&self, kind: u32, which: u32, ev: &RawEvent) -> Option<Signal> {
        let d = self.devices.iter().find(|d| d.instance == which)?;
        let index = ev.0[20];
        let at = usize::from(index);
        match kind {
            EV_GAMEPAD_BUTTON_DOWN | EV_GAMEPAD_BUTTON_UP => {
                let name = BUTTON_NAMES.get(at)?;
                Some(Signal::Button { control: (*name).to_string(), down: kind == EV_GAMEPAD_BUTTON_DOWN })
            }
            EV_GAMEPAD_AXIS => {
                let name = AXIS_NAMES.get(at)?;
                // A trigger rests released and a stick centred: 0 once SDL's
                // mapping applies.
                Some(Signal::Axis { control: (*name).to_string(), value: ev.i16_at(24), rest: 0 })
            }
            EV_JOYSTICK_BUTTON_DOWN | EV_JOYSTICK_BUTTON_UP => {
                if d.button_used.get(at).copied().unwrap_or(false) {
                    return None;
                }
                Some(Signal::Button { control: format!("JoyButton{index}"), down: kind == EV_JOYSTICK_BUTTON_DOWN })
            }
            EV_JOYSTICK_AXIS => {
                if d.axis_used.get(at).copied().unwrap_or(false) {
                    return None;
                }
                Some(Signal::Axis { control: format!("JoyAxis{index}"), value: ev.i16_at(24), rest: self.joystick_rest(d, at) })
            }
            // PenguinScreen2 reads hats on plain joysticks only.
            EV_JOYSTICK_HAT if !d.gamepad => Some(Signal::Hat { hat: index, value: ev.0[21] }),
            _ => None,
        }
    }

    fn joystick_rest(&self, d: &Device, axis: usize) -> i16 {
        let mut v: i16 = 0;
        // SAFETY: an open joystick and an axis index below its count.
        if unsafe { (self.api.axis_initial_state)(d.js, axis as c_int, &mut v) } {
            v
        } else {
            0
        }
    }

    /// The next press on device `number`, or `None` after `timeout`.
    pub fn next_signal(&mut self, number: u32, timeout: Duration) -> Option<Signal> {
        let deadline = Instant::now() + timeout;
        loop {
            let instance = self.device(number)?.instance;
            if let Some(at) = self.pending.iter().position(|(w, _)| *w == instance) {
                return self.pending.remove(at).map(|(_, s)| s);
            }
            self.pending.clear();
            if Instant::now() >= deadline {
                return None;
            }
            self.pump();
            if self.pending.is_empty() {
                std::thread::sleep(Duration::from_millis(4));
            }
        }
    }

    /// A press source for the wizard.
    pub fn reader(&mut self, number: u32) -> Reader<'_> {
        Reader { session: self, number }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for id in self.devices.iter().map(|d| d.instance).collect::<Vec<_>>() {
            self.close(id);
        }
        // SAFETY: SDL was started by this session.
        unsafe {
            (self.api.quit_subsystem)(INIT_FLAGS);
            (self.api.quit)();
        }
    }
}

/// One device's presses, for [`crate::controller::bind::run`].
#[derive(Debug)]
pub struct Reader<'a> {
    session: &'a mut Session,
    number: u32,
}

impl SignalSource for Reader<'_> {
    fn next_signal(&mut self, timeout: Duration) -> std::io::Result<Option<Signal>> {
        if self.session.device(self.number).is_none() {
            return Err(std::io::Error::new(std::io::ErrorKind::NotConnected, "the controller was disconnected"));
        }
        Ok(self.session.next_signal(self.number, timeout))
    }
}

/// The view a launch uses: SDL's own, or, when SDL cannot be started, the
/// launcher's reading of the system ([`crate::devices::sdl`]) with a sentence
/// that says so. The device-list override and tests use the reading.
pub fn launch_view(setup: &Setup) -> (View, Option<String>) {
    view_for(setup, false)
}

/// SDL's `SDL_JoystickType` values a player plays Madden with: unknown (0),
/// gamepad (1), arcade stick (3) and arcade pad (8). Never a wheel (2), flight
/// stick (4), dance pad (5), guitar (6), drum kit (7) or throttle (9), even
/// when SDL's mapping database gives one a gamepad layout.
pub fn plays_as_player(gamepad: bool, kind: i32) -> bool {
    gamepad && matches!(kind, 0 | 1 | 3 | 8)
}

fn view_for(setup: &Setup, players_only: bool) -> (View, Option<String>) {
    let model = || crate::devices::sdl::view_with_settings(&setup.player_hints);
    if std::env::var_os(crate::devices::sdl::DEVICES_FILE_ENV).is_some() || crate::devices::sdl::listing_set_for_test() {
        return (model(), None);
    }
    match Session::start(setup) {
        Ok(s) => (if players_only { s.player_view() } else { s.view() }, None),
        Err(why) => {
            tracing::warn!("controller: SDL not used: {why}");
            let view = model();
            let note = match &view.source {
                Source::Kernel if !view.pads.is_empty() => Some(format!(
                    "The launcher could not start SDL ({why}), so it numbered the controllers from its own reading \
                     of the system, which PenguinScreen2 may number differently."
                )),
                _ => None,
            };
            (view, note)
        }
    }
}

/// The setup for this launcher's own PenguinScreen2 folder (or `user_dir`),
/// its settings file and the program the player selected.
pub fn setup_for(platform: &crate::Platform, user_dir: Option<PathBuf>) -> crate::Result<Setup> {
    let dir = match user_dir {
        Some(d) => d,
        None => crate::session::managed_penguinscreen2_dir(platform)?,
    };
    let inis = dir.join("PenguinScreen2").join("inis");
    let doc = std::fs::read_to_string(inis.join("PenguinScreen2.ini")).ok().map(|t| IniDocument::parse(&t));
    let runtime = crate::settings::settings_path(platform)
        .ok()
        .and_then(|p| crate::settings::Settings::load(&p).ok())
        .and_then(|s| s.runtime_exe);
    Ok(Setup::new(runtime, Some(inis), doc.as_ref()))
}

/// The pads now, for showing the player: SDL's view, else the launcher's
/// reading of the system.
pub fn current_view(platform: &crate::Platform) -> View {
    match setup_for(platform, None) {
        Ok(setup) => launch_view(&setup).0,
        Err(_) => crate::devices::sdl::view(),
    }
}

/// [`current_view`] with only the devices a player plays with
/// ([`plays_as_player`]): the controllers setup offers.
pub fn current_player_view(platform: &crate::Platform) -> View {
    match setup_for(platform, None) {
        Ok(setup) => view_for(&setup, true).0,
        Err(_) => crate::devices::sdl::view(),
    }
}

/// One line per device, for a person comparing with PenguinScreen2's log
/// (`SDLInputSource: Opened gamepad ...`).
pub fn describe(session: &Session) -> BTreeMap<u32, String> {
    session
        .devices
        .iter()
        .map(|d| {
            (
                d.number,
                format!(
                    "{} {} \"{}\" {:04x}:{:04x} guid {} path {}",
                    d.pad().device(),
                    if d.gamepad { "gamepad" } else { "joystick" },
                    d.name,
                    d.vendor,
                    d.product,
                    d.guid,
                    d.path
                ),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_flight_stick_wheel_or_throttle_is_never_a_players_controller() {
        use super::plays_as_player;
        assert!(plays_as_player(true, 1), "a gamepad");
        assert!(plays_as_player(true, 0), "SDL could not tell: still offered");
        for kind in [2, 4, 5, 6, 7, 9] {
            assert!(!plays_as_player(true, kind), "kind {kind} even with a gamepad mapping");
        }
        assert!(!plays_as_player(false, 1), "a plain joystick has no layout");
    }

    use super::*;

    #[test]
    fn the_hints_are_penguinscreen2s_in_its_order() {
        let h = penguinscreen2_hints(None);
        let keys: Vec<&str> = h.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(&keys[..4], ["SDL_JOYSTICK_RAWINPUT", "SDL_JOYSTICK_ENHANCED_REPORTS", "SDL_JOYSTICK_HIDAPI_PS5_PLAYER_LED", "SDL_JOYSTICK_HIDAPI_WII"]);
        assert_eq!(h[1].1, "auto");
        let doc = IniDocument::parse(
            "[InputSources]\nSDLControllerEnhancedMode = false\nSDLRawInput = true\n[SDLHints]\nSDL_JOYSTICK_HIDAPI = 0\n",
        );
        let h = penguinscreen2_hints(Some(&doc));
        assert_eq!(h[0].1, "1");
        assert_eq!(h[1].1, "0");
        assert_eq!(h.last().unwrap(), &("SDL_JOYSTICK_HIDAPI".to_string(), "0".to_string()), "the player's hints come last");
    }

    #[test]
    fn the_database_is_the_one_penguinscreen2_reads() {
        let dir = tempfile::tempdir().unwrap();
        let inis = dir.path().join("PenguinScreen2").join("inis");
        std::fs::create_dir_all(&inis).unwrap();
        // A program in a folder with a resources database: that one.
        let bin = dir.path().join("emu");
        std::fs::create_dir_all(bin.join("resources")).unwrap();
        std::fs::write(bin.join("pscreen2-qt"), b"#!/bin/sh\n").unwrap();
        std::fs::write(bin.join("resources").join(DB_FILE), b"x").unwrap();
        let setup = Setup { runtime_exe: Some(bin.join("pscreen2-qt")), inis: Some(inis.clone()), hints: vec![], player_hints: vec![] };
        assert_eq!(controller_db(&setup), (DbSource::Emulator(bin.join("resources").join(DB_FILE)), Some(bin.join("resources").join(DB_FILE))));
        // The data folder's own wins.
        let user = inis.parent().unwrap().join(DB_FILE);
        std::fs::write(&user, b"y").unwrap();
        assert_eq!(controller_db(&setup).1, Some(user.clone()));
        std::fs::remove_file(&user).unwrap();
        // A folder program without one: none, as PenguinScreen2.
        std::fs::remove_file(bin.join("resources").join(DB_FILE)).unwrap();
        assert_eq!(controller_db(&setup), (DbSource::None, None));
        // Unknown program: the launcher's copy, written beside the settings.
        let setup = Setup { runtime_exe: None, inis: Some(inis.clone()), hints: vec![], player_hints: vec![] };
        let (src, path) = controller_db(&setup);
        assert_eq!(src, DbSource::Launcher);
        assert_eq!(std::fs::read_to_string(path.unwrap()).unwrap(), SHIPPED_DB);
        // An AppImage's own, read from inside it.
        let image = dir.path().join("PenguinScreen2.AppImage");
        std::fs::write(&image, crate::appimage::stand_in_appimage_with(&[("usr/bin/resources/game_controller_db.txt", &b"from-image"[..])], b"", false)).unwrap();
        let setup = Setup { runtime_exe: Some(image.clone()), inis: Some(inis.clone()), hints: vec![], player_hints: vec![] };
        let (src, path) = controller_db(&setup);
        assert_eq!(src, DbSource::Emulator(image));
        assert_eq!(std::fs::read(path.unwrap()).unwrap(), b"from-image");
    }

    #[test]
    fn the_shipped_database_is_penguinscreen2s() {
        use sha2::Digest;
        let sum = hex::encode(sha2::Sha256::digest(SHIPPED_DB.as_bytes()));
        assert_eq!(sum, "9ef7e0510ba5b9e6ec04b7ea1e3f166e3c84fe841c3bc7cddd71458414435953");
    }

    #[test]
    fn a_library_of_another_version_or_none_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join(LIBRARY_NAME);
        std::fs::write(&fake, b"not a library").unwrap();
        assert!(Api::load(&fake).is_err());
    }
}
