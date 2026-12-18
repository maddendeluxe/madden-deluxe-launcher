//! Finding controllers: the pads PenguinScreen2 will see ([`sdl`]).

// ---------------------------------------------------------------------------
// PenguinScreen2: the launcher's own view of the pads SDL will see
// ---------------------------------------------------------------------------

/// The pads PenguinScreen2 will see, worked out without starting it.
///
/// Since the SDL rework this is the fallback only: a launch, `mdlctl pads`
/// and press-to-bind ask SDL itself ([`crate::sdl_input`]), and use this
/// reading only when SDL 3.4.12 cannot be loaded (the launch then says so),
/// or when [`DEVICES_FILE_ENV`] names a test listing.
///
/// # Why this exists
///
/// PenguinScreen2 never binds a newly connected pad by itself: its automatic
/// mapping runs only from its setup wizard and its binding window. So a
/// launcher that writes no `[Pad1]` boots the game with no controller at
/// all, and the emulator says "Controller 1 has no input bindings
/// configured". The launcher must write `Cross = SDL-0/FaceSouth` and the rest
/// itself, and for that it needs two facts before the emulator exists: which
/// devices SDL will open as gamepads, and the number `<n>` in `SDL-<n>` each
/// will get. It cannot ask the emulator: PenguinScreen2 has no device listing
/// flag, and an unknown flag raises a modal dialog.
///
/// # What is reproduced, and from where
///
/// From SDL 3 (the version PenguinScreen2 builds against) and PenguinScreen2's
/// `SDLInputSource`, read, not guessed:
///
/// - **Which devices are joysticks.** SDL's Linux back end classifies an
///   event device by its capability bits (`SDL_EVDEV_GuessDeviceClass`): X
///   and Y absolute axes plus a joystick button or a second stick, trigger,
///   throttle, rudder, wheel, gas or brake axis. Accelerometers, pointing
///   sticks and button pads are never joysticks. With udev the class comes
///   from udev's own `input_id`, which applies the same tests.
/// - **Which joysticks are gamepads.** A joystick with `BTN_GAMEPAD`
///   (`BTN_SOUTH`) always gets a gamepad mapping on Linux: SDL builds one from
///   the event codes when its database has none
///   (`LINUX_JoystickGetGamepadMapping`). A joystick without it is a
///   gamepad only if SDL's database names it. The launcher does not carry that
///   database, so it calls such a device *unrecognised* and binds nothing to
///   it. PenguinScreen2 refuses to map a plain joystick automatically too
///   ("joysticks have arbitrary axis numbers").
/// - **The name.** SDL tidies the kernel's name before anything else reads it
///   (`SDL_CreateDeviceName` in `SDL_utils.c`): leading and trailing spaces
///   go, double spaces become one, a known manufacturer prefix is shortened
///   and a repeated manufacturer is dropped. See [`sdl_device_name`].
/// - **Which devices SDL skips** (`SDL_ShouldIgnoreJoystick`): its built-in
///   VID/PID blacklist (`initial_blacklist_devices`) with
///   `SDL_JOYSTICK_BLACKLIST_DEVICES` and `..._EXCLUDED`; the ROG gamepad
///   mice unless `SDL_JOYSTICK_ROG_CHAKRAM` is true; its Linux name list
///   (`" Motion Sensors"`, `" Touchpad"`, `"uinput-"` and the rest); the Steam
///   virtual gamepad unless `SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD` is
///   true (read from the environment only, as `SDL_GetStringBoolean` reads
///   it); and the `SDL_GAMECONTROLLER_IGNORE_DEVICES` and `..._EXCEPT` lists.
///   Every list is read the way `SDL_LoadVIDPIDListFromHint` reads it,
///   including the `@file` form. A list setting is a hint: the environment
///   (which the emulator inherits) wins, else the `[SDLHints]` section of
///   PenguinScreen2's settings file, which PenguinScreen2 hands to
///   `SDL_SetHint` before SDL starts. A device SDL cannot open (no read
///   permission) is skipped by SDL and here.
/// - **The order.** Even with udev, SDL's first look at the devices is its
///   own scan of `/dev/input` (`LINUX_JoystickInit`: "Manually scan first,
///   since we sort by device number and udev doesn't"), and udev only adds
///   devices that scan missed. That scan takes Steam's virtual pads first,
///   sorted by the slot in their name, when they are allowed
///   (`LINUX_ScanSteamVirtualGamepads`), then every event node sorted by
///   `sort_entries`: by the `jsN` index when both nodes have one, a node with
///   one before a node without, otherwise by the event number as a number.
/// - **The number.** SDL gives a Steam virtual pad its slot as its player
///   index and every other gamepad the lowest free index as it is added
///   (`SDL_PrivateJoystickAdded`); a plain joystick gets none. PenguinScreen2
///   then opens devices in the order SDL announces them and uses the player
///   index as `<n>`, falling back to its own lowest free number when the index
///   is missing or already taken (`SDLInputSource::OpenDevice`). So a plain
///   joystick announced before a gamepad takes `SDL-0` from it. That rule is
///   reproduced by [`assign_numbers_with_slots`].
///
/// The source read is SDL 3.4.12 (the release the PenguinScreen2 builds pin):
/// `src/joystick/linux/SDL_sysjoystick.c`, `src/joystick/SDL_joystick.c`,
/// `src/joystick/SDL_gamepad.c`, `src/SDL_utils.c` and `src/SDL_hints.c`.
///
/// # What is not reproduced
///
/// SDL's HIDAPI drivers (PlayStation, Switch and some Xbox pads, when the
/// player can open their `hidraw` node) start before the Linux driver and may
/// announce a pad before every event device; `SDL_JOYSTICK_DEVICE` (devices
/// named by hand, added first) and `SDL_JOYSTICK_LINUX_CLASSIC` (the old `js`
/// nodes) are not read; SDL's database mappings for joysticks without
/// `BTN_GAMEPAD` are not carried; a pad connected after the emulator starts
/// gets the next free number. None of these change *how many* gamepads
/// there are when every device is a gamepad. They can change *which* physical
/// pad is first, and that is said where the order matters (two or more
/// devices).
///
/// Linux only for now. Elsewhere the view is [`Source::Unsupported`] and no
/// pad is bound.
pub mod sdl {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    /// Read in place of the kernel's device list when set, for tests and dry
    /// runs on a machine without the pads. Every device in the file counts as
    /// openable. The launcher says when it used one.
    pub const DEVICES_FILE_ENV: &str = "MDL_INPUT_DEVICES_FILE";

    /// The kernel's list of input devices, with their capability bits.
    pub const PROC_DEVICES: &str = "/proc/bus/input/devices";

    // linux/input-event-codes.h
    const EV_KEY: usize = 0x01;
    const EV_ABS: usize = 0x03;
    const ABS_X: usize = 0x00;
    const ABS_Y: usize = 0x01;
    const ABS_Z: usize = 0x02;
    const ABS_RX: usize = 0x03;
    const ABS_RY: usize = 0x04;
    const ABS_RZ: usize = 0x05;
    const ABS_THROTTLE: usize = 0x06;
    const ABS_RUDDER: usize = 0x07;
    const ABS_WHEEL: usize = 0x08;
    const ABS_GAS: usize = 0x09;
    const ABS_BRAKE: usize = 0x0a;
    const BTN_1: usize = 0x101;
    const BTN_TRIGGER: usize = 0x120;
    /// Also `BTN_A` and `BTN_SOUTH`.
    const BTN_GAMEPAD: usize = 0x130;
    const INPUT_PROP_BUTTONPAD: usize = 0x02;
    const INPUT_PROP_SEMI_MT: usize = 0x03;
    const INPUT_PROP_TOPBUTTONPAD: usize = 0x04;
    const INPUT_PROP_POINTING_STICK: usize = 0x05;
    const INPUT_PROP_ACCELEROMETER: usize = 0x06;

    const VALVE: u16 = 0x28de;
    const STEAM_VIRTUAL_GAMEPAD: u16 = 0x11ff;

    /// SDL 3.4.12 `SDL_joystick.c` `initial_blacklist_devices`: devices SDL
    /// never opens as joysticks (keyboards, mice and tablets that report
    /// joystick axes, and a few pads that do not work). Copied entry for
    /// entry, in the source's order.
    const SDL_BLACKLIST: &[(u16, u16)] = &[
        (0x045e, 0x009d),
        (0x045e, 0x00b0),
        (0x045e, 0x00b4),
        (0x045e, 0x0730),
        (0x045e, 0x0745),
        (0x045e, 0x0748),
        (0x045e, 0x0750),
        (0x045e, 0x0768),
        (0x045e, 0x0773),
        (0x045e, 0x07a5),
        (0x045e, 0x07b2),
        (0x045e, 0x0800),
        (0x046d, 0xc30a),
        (0x04d9, 0xa0df),
        (0x056a, 0x0010),
        (0x056a, 0x0011),
        (0x056a, 0x0012),
        (0x056a, 0x0013),
        (0x056a, 0x0014),
        (0x056a, 0x0015),
        (0x056a, 0x0016),
        (0x056a, 0x0017),
        (0x056a, 0x0018),
        (0x056a, 0x0019),
        (0x056a, 0x00d1),
        (0x056a, 0x030e),
        (0x09da, 0x054f),
        (0x09da, 0x1410),
        (0x09da, 0x3043),
        (0x09da, 0x31b5),
        (0x09da, 0x3997),
        (0x09da, 0x3f8b),
        (0x09da, 0x51f4),
        (0x09da, 0x5589),
        (0x09da, 0x7b22),
        (0x09da, 0x7f2d),
        (0x09da, 0x8090),
        (0x09da, 0x9033),
        (0x09da, 0x9066),
        (0x09da, 0x9090),
        (0x09da, 0x90c0),
        (0x09da, 0xf012),
        (0x09da, 0xf32a),
        (0x09da, 0xf613),
        (0x09da, 0xf624),
        (0x1b1c, 0x1b3c),
        (0x1d57, 0xad03),
        (0x1e7d, 0x2e4a),
        (0x20a0, 0x422d),
        (0x2516, 0x001f),
        (0x2516, 0x0028),
        (0x04d9, 0x8008),
        (0x04d9, 0x8009),
        (0x04d9, 0xa292),
        (0x04d9, 0xa293),
        (0x04f2, 0xa13c),
        (0x0e6f, 0x018a),
        (0x1532, 0x0266),
        (0x1532, 0x0282),
        (0x20d6, 0x0002),
        (0x256c, 0x006d),
        (0x256c, 0x006e),
        (0x26ce, 0x01a2),
        (0x3297, 0x1969),
        (0x3434, 0x0121),
        (0x3434, 0x0211),
        (0x3434, 0x02a0),
        (0x3434, 0x0353),
        (0x3434, 0xd030),
    ];

    /// SDL 3.4.12 `SDL_joystick.c` `initial_rog_gamepad_mice`: mice with a
    /// gamepad mode, ignored unless `SDL_JOYSTICK_ROG_CHAKRAM` is true.
    const SDL_ROG_GAMEPAD_MICE: &[(u16, u16)] = &[
        (0x0b05, 0x18e3),
        (0x0b05, 0x18e5),
        (0x0b05, 0x1906),
        (0x0b05, 0x1958),
        (0x0b05, 0x1a18),
        (0x0b05, 0x1a1a),
        (0x0b05, 0x1a1c),
    ];

    /// SDL 3.4.12 `SDL_utils.c` `SDL_CreateDeviceName` manufacturer
    /// replacements, in order: the first prefix that matches (ignoring case)
    /// is replaced, and no other.
    const NAME_REPLACEMENTS: &[(&str, &str)] = &[
        ("(Standard system devices) ", ""),
        ("8BitDo Tech Ltd", "8BitDo"),
        ("ASTRO Gaming", "ASTRO"),
        ("Bensussen Deutsch & Associates,Inc.(BDA)", "BDA"),
        ("Guangzhou Chicken Run Network Technology Co., Ltd.", "GameSir"),
        ("HORI CO.,LTD.", "HORI"),
        ("HORI CO.,LTD", "HORI"),
        ("Mad Catz Inc.", "Mad Catz"),
        ("Nintendo Co., Ltd.", "Nintendo"),
        ("NVIDIA Corporation ", ""),
        ("Performance Designed Products", "PDP"),
        ("QANBA USA, LLC", "Qanba"),
        ("QANBA USA,LLC", "Qanba"),
        ("Unknown ", ""),
    ];

    /// SDL's Linux name list (`SDL_gamepad_blacklist_words`): a device whose
    /// name matches is never opened. `(text, where)`.
    const IGNORED_NAMES: &[(&str, Pos)] = &[
        (" Motion Sensors", Pos::End),
        (" IMU", Pos::End),
        (" Touchpad", Pos::End),
        (" Accelerometer", Pos::End),
        (" IR", Pos::End),
        (" Motion Plus", Pos::End),
        (" Nunchuk", Pos::End),
        ("uinput-", Pos::Begin),
        ("Synaptics ", Pos::Anywhere),
        ("Trackpad", Pos::Anywhere),
        ("Clickpad", Pos::Anywhere),
        (" Keyboard", Pos::Anywhere),
        (" Laptop ", Pos::Anywhere),
        ("Mouse ", Pos::Begin),
        (" Pen", Pos::End),
        (" Finger", Pos::End),
        (" LED ", Pos::Anywhere),
        (" Thelio ", Pos::Anywhere),
    ];

    #[derive(Clone, Copy)]
    enum Pos {
        Begin,
        End,
        Anywhere,
    }

    /// One block of the kernel's device list.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct InputDevice {
        pub name: String,
        pub vendor: u16,
        pub product: u16,
        /// The input device's path under `/sys`, as the kernel prints it.
        pub sysfs: String,
        /// `eventN`, the node SDL opens.
        pub event_node: Option<String>,
        /// The kernel's unique id (`U: Uniq=`): a serial number or Bluetooth
        /// address when the driver gives one, else empty.
        pub uniq: String,
        /// The `N` of the `jsN` node beside it, when the kernel made one.
        pub js_index: Option<u32>,
        props: Vec<u64>,
        ev: Vec<u64>,
        key: Vec<u64>,
        abs: Vec<u64>,
    }

    /// What SDL makes of a device.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Kind {
        /// A joystick with a gamepad mapping: PenguinScreen2 can bind it.
        Gamepad,
        /// A joystick SDL has no layout for, as far as the launcher can tell.
        Joystick,
        /// Not a joystick at all (keyboards, mice, sensors, switches).
        Other,
    }

    /// A bitmap as the kernel prints it: hexadecimal `unsigned long` words,
    /// most significant first. Stored least significant first.
    fn parse_bitmap(text: &str) -> Vec<u64> {
        let mut words: Vec<u64> = text
            .split_whitespace()
            .map(|w| u64::from_str_radix(w, 16).unwrap_or(0))
            .collect();
        words.reverse();
        words
    }

    /// Whether bit `n` is set. Assumes 64-bit words, which is what a 64-bit
    /// kernel prints.
    fn bit(words: &[u64], n: usize) -> bool {
        words.get(n / 64).is_some_and(|w| (w >> (n % 64)) & 1 == 1)
    }

    /// Parse `/proc/bus/input/devices`.
    pub fn parse_proc_devices(text: &str) -> Vec<InputDevice> {
        let mut out = Vec::new();
        let mut cur: Option<InputDevice> = None;
        for line in text.lines().chain(std::iter::once("")) {
            let line = line.trim_end();
            if line.is_empty() {
                if let Some(d) = cur.take() {
                    out.push(d);
                }
                continue;
            }
            let d = cur.get_or_insert_with(InputDevice::default);
            if let Some(rest) = line.strip_prefix("I: ") {
                for field in rest.split_whitespace() {
                    if let Some((k, v)) = field.split_once('=') {
                        let v = u16::from_str_radix(v, 16).unwrap_or(0);
                        match k {
                            "Vendor" => d.vendor = v,
                            "Product" => d.product = v,
                            _ => {}
                        }
                    }
                }
            } else if let Some(rest) = line.strip_prefix("N: Name=") {
                d.name = rest.trim_matches('"').to_string();
            } else if let Some(rest) = line.strip_prefix("U: Uniq=") {
                d.uniq = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("S: Sysfs=") {
                d.sysfs = rest.to_string();
            } else if let Some(rest) = line.strip_prefix("H: Handlers=") {
                let numbered = |h: &str, prefix: &str| {
                    h.strip_prefix(prefix)
                        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|n| n.parse::<u32>().ok())
                };
                d.event_node = rest.split_whitespace().find(|h| numbered(h, "event").is_some()).map(str::to_string);
                d.js_index = rest.split_whitespace().find_map(|h| numbered(h, "js"));
            } else if let Some(rest) = line.strip_prefix("B: ") {
                if let Some((k, v)) = rest.split_once('=') {
                    let bits = parse_bitmap(v);
                    match k {
                        "PROP" => d.props = bits,
                        "EV" => d.ev = bits,
                        "KEY" => d.key = bits,
                        "ABS" => d.abs = bits,
                        _ => {}
                    }
                }
            }
        }
        out
    }

    impl InputDevice {
        /// SDL's classification, from `SDL_EVDEV_GuessDeviceClass` and the
        /// Linux gamepad mapping rule (see the module comment).
        pub fn kind(&self) -> Kind {
            let prop = |n| bit(&self.props, n);
            let ev = |n| bit(&self.ev, n);
            let key = |n| bit(&self.key, n);
            let abs = |n| bit(&self.abs, n);
            if prop(INPUT_PROP_ACCELEROMETER)
                || prop(INPUT_PROP_POINTING_STICK)
                || prop(INPUT_PROP_TOPBUTTONPAD)
                || prop(INPUT_PROP_BUTTONPAD)
                || prop(INPUT_PROP_SEMI_MT)
            {
                return Kind::Other;
            }
            if ev(EV_ABS) && !ev(EV_KEY) && abs(ABS_X) && abs(ABS_Y) && abs(ABS_Z) {
                return Kind::Other;
            }
            if ev(EV_ABS) && !ev(EV_KEY) && abs(ABS_RX) && abs(ABS_RY) && abs(ABS_RZ) {
                return Kind::Other;
            }
            let joystick = ev(EV_ABS)
                && abs(ABS_X)
                && abs(ABS_Y)
                && (key(BTN_TRIGGER)
                    || key(BTN_GAMEPAD)
                    || key(BTN_1)
                    || [ABS_RX, ABS_RY, ABS_RZ, ABS_THROTTLE, ABS_RUDDER, ABS_WHEEL, ABS_GAS, ABS_BRAKE]
                        .into_iter()
                        .any(abs));
            if !joystick {
                Kind::Other
            } else if key(BTN_GAMEPAD) {
                Kind::Gamepad
            } else {
                Kind::Joystick
            }
        }

        /// Whether SDL will not open this device (`SDL_ShouldIgnoreJoystick`:
        /// its blacklist, the ROG mice, then `SDL_ShouldIgnoreGamepad`'s name,
        /// Steam and list rules), given SDL's tidied name.
        fn ignored_by_sdl(&self, name: &str, hints: &Hints) -> bool {
            let id = (self.vendor, self.product);
            if vid_pid_in_list(id, SDL_BLACKLIST, hints, "SDL_JOYSTICK_BLACKLIST_DEVICES", Some("SDL_JOYSTICK_BLACKLIST_DEVICES_EXCLUDED")) {
                return true;
            }
            if !sdl_string_boolean(hints.hint("SDL_JOYSTICK_ROG_CHAKRAM").as_deref(), false)
                && vid_pid_in_list(id, SDL_ROG_GAMEPAD_MICE, hints, "SDL_ROG_GAMEPAD_MICE", Some("SDL_ROG_GAMEPAD_MICE_EXCLUDED"))
            {
                return true;
            }
            for (text, pos) in IGNORED_NAMES {
                let hit = match pos {
                    Pos::Begin => name.starts_with(text),
                    Pos::End => name.ends_with(text),
                    Pos::Anywhere => name.contains(text) && !name.starts_with("PG-"),
                };
                if hit {
                    return true;
                }
            }
            if self.is_steam_virtual_gamepad() {
                // SDL_gamepad.c reads this one with SDL_getenv_unsafe, not as
                // a hint: only the environment counts.
                let allow = sdl_string_boolean(hints.env("SDL_GAMECONTROLLER_ALLOW_STEAM_VIRTUAL_GAMEPAD").as_deref(), false);
                return !allow;
            }
            let except = hints.hint("SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT").map(|v| load_vid_pid_hint(&v)).unwrap_or_default();
            if !except.is_empty() {
                return !except.contains(&id);
            }
            let ignore = hints.hint("SDL_GAMECONTROLLER_IGNORE_DEVICES").map(|v| load_vid_pid_hint(&v)).unwrap_or_default();
            ignore.contains(&id)
        }

        fn is_steam_virtual_gamepad(&self) -> bool {
            self.vendor == VALVE && self.product == STEAM_VIRTUAL_GAMEPAD
        }

        /// The Steam slot SDL reads from a Steam virtual pad's kernel name
        /// (`GetSteamVirtualGamepadSlot`: the digits after the first `"pad "`).
        fn steam_slot(&self) -> Option<u32> {
            if !self.is_steam_virtual_gamepad() {
                return None;
            }
            let at = self.name.find("pad ")? + 4;
            let digits: String = self.name[at..].chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() {
                return None;
            }
            Some(digits.parse::<u32>().unwrap_or(i32::MAX as u32).min(i32::MAX as u32))
        }

        fn event_number(&self) -> u32 {
            self.event_node.as_deref().and_then(|n| n.strip_prefix("event")).and_then(|n| n.parse().ok()).unwrap_or(u32::MAX)
        }
    }

    /// SDL's hints as SDL will see them in PenguinScreen2: the environment
    /// first (`SDL_GetHint` prefers it over a hint set at normal priority),
    /// then the `[SDLHints]` pairs PenguinScreen2 passes to `SDL_SetHint`.
    pub struct Hints<'a> {
        env: &'a dyn Fn(&str) -> Option<String>,
        settings: &'a [(String, String)],
    }

    impl std::fmt::Debug for Hints<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Hints").field("settings", &self.settings).finish_non_exhaustive()
        }
    }

    impl<'a> Hints<'a> {
        /// `env` reads the environment; `settings` are the `[SDLHints]` pairs
        /// in file order (a later pair with the same name wins, as a later
        /// `SDL_SetHint` call does).
        pub fn new(env: &'a dyn Fn(&str) -> Option<String>, settings: &'a [(String, String)]) -> Self {
            Hints { env, settings }
        }

        fn env(&self, name: &str) -> Option<String> {
            (self.env)(name)
        }

        fn hint(&self, name: &str) -> Option<String> {
            self.env(name).or_else(|| self.settings.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.clone()))
        }
    }

    /// `SDL_GetStringBoolean` (SDL_hints.c): unset or empty gives the
    /// default; a value starting with `'0'` or equal to "false" (any case) is
    /// false; anything else is true.
    pub fn sdl_string_boolean(value: Option<&str>, default: bool) -> bool {
        match value {
            None | Some("") => default,
            Some(v) => !(v.starts_with('0') || v.eq_ignore_ascii_case("false")),
        }
    }

    /// `SDL_VIDPIDInList` over a list SDL builds with
    /// `SDL_LoadVIDPIDListFromHints`: the built-in entries plus the included
    /// hint's, and an excluded hint whose entries win.
    fn vid_pid_in_list(id: (u16, u16), initial: &[(u16, u16)], hints: &Hints, included: &str, excluded: Option<&str>) -> bool {
        if let Some(name) = excluded {
            if hints.hint(name).is_some_and(|v| load_vid_pid_hint(&v).contains(&id)) {
                return false;
            }
        }
        initial.contains(&id) || hints.hint(included).is_some_and(|v| load_vid_pid_hint(&v).contains(&id))
    }

    /// A list setting's value as `SDL_LoadVIDPIDListFromHint` reads it: a
    /// value starting with `@` names a file holding the list (a file that
    /// cannot be read is no list).
    pub fn load_vid_pid_hint(value: &str) -> BTreeSet<(u16, u16)> {
        match value.strip_prefix('@') {
            Some(file) => std::fs::read(file).map(|b| vid_pid_list(&String::from_utf8_lossy(&b))).unwrap_or_default(),
            None => vid_pid_list(value),
        }
    }

    /// SDL's `0xVVVV/0xPPPP` list format, read as `SDL_LoadVIDPIDListFromHint`
    /// reads it: find `0x`, read a number with `strtol(.., 0)`, keep its low
    /// 16 bits; find the next `0x` for the product. A number with no hex digit
    /// after its `0x` reads as 0.
    pub fn vid_pid_list(text: &str) -> BTreeSet<(u16, u16)> {
        let bytes = text.as_bytes();
        // strtol at a "0x": the number and where reading stopped.
        let read = |at: usize| -> (u16, usize) {
            let digits = bytes[at + 2..].iter().take_while(|b| b.is_ascii_hexdigit()).count();
            if digits == 0 {
                // strtol reads the "0" and stops at the 'x'.
                return (0, at + 1);
            }
            let mut value: u64 = 0;
            for &b in &bytes[at + 2..at + 2 + digits] {
                let d = (b as char).to_digit(16).unwrap_or(0) as u64;
                // A 64-bit long saturates at LONG_MAX.
                value = value.checked_mul(16).and_then(|v| v.checked_add(d)).filter(|v| *v <= i64::MAX as u64).unwrap_or(i64::MAX as u64);
            }
            (value as u16, at + 2 + digits)
        };
        let find = |from: usize| text.get(from..).and_then(|t| t.find("0x")).map(|i| from + i);
        let mut out = BTreeSet::new();
        let mut spot = 0;
        while let Some(at) = find(spot) {
            let (vendor, next) = read(at);
            let Some(at) = find(next) else { break };
            let (product, next) = read(at);
            out.insert((vendor, product));
            spot = next;
        }
        out
    }

    /// The name SDL gives a device whose kernel name is `raw`
    /// (`SDL_CreateDeviceName` in SDL_utils.c, with no vendor name, as the
    /// Linux driver calls it). An empty name becomes `0xVVVV/0xPPPP`; SDL may
    /// name a known pad type instead, and none of those names is on the
    /// name list, so whether the device is ignored does not change.
    pub fn sdl_device_name(raw: &str, vendor: u16, product: u16) -> String {
        let mut name: Vec<u8> = raw.trim_start_matches(' ').as_bytes().to_vec();
        if name.is_empty() {
            return format!("0x{vendor:04x}/0x{product:04x}");
        }
        // Trim trailing spaces.
        while name.last() == Some(&b' ') {
            name.pop();
        }
        // Compress duplicate spaces.
        let mut i = 0;
        while i + 1 < name.len() {
            if name[i] == b' ' && name[i + 1] == b' ' {
                name.remove(i);
            } else {
                i += 1;
            }
        }
        // The first manufacturer replacement whose prefix matches.
        for (prefix, replacement) in NAME_REPLACEMENTS {
            let p = prefix.as_bytes();
            if name.len() >= p.len() && name[..p.len()].eq_ignore_ascii_case(p) {
                name.splice(..p.len(), replacement.bytes());
                break;
            }
        }
        // Remove a duplicated manufacturer or product at the start
        // ("Razer Razer Raiju" -> "Razer Raiju").
        let prefix_match = |a: &[u8], b: &[u8]| -> usize {
            if a.starts_with(b"HORI ") && b.starts_with(b"HORl ") {
                return 5;
            }
            a.iter().zip(b).take_while(|(x, y)| x.to_ascii_lowercase() == y.to_ascii_lowercase()).count()
        };
        let len = name.len();
        let mut i = 1;
        while i + 1 < len {
            let mut matchlen = prefix_match(&name, &name[i..]);
            while matchlen > 0 {
                if name[matchlen] == b' ' || name[matchlen] == b'-' {
                    name.drain(..=matchlen);
                    break;
                }
                matchlen -= 1;
            }
            if matchlen > 0 {
                break;
            }
            i += 1;
        }
        String::from_utf8_lossy(&name).into_owned()
    }

    /// One device PenguinScreen2 will open, with the number it will get.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Pad {
        /// The `<n>` of `SDL-<n>`.
        pub number: u32,
        pub name: String,
        pub vendor: u16,
        pub product: u16,
        /// SDL will treat it as a gamepad, so its controls have the standard
        /// names (`FaceSouth`, `+LeftX`, ...).
        pub recognised: bool,
        /// The kernel's unique id, empty when it has none.
        pub uniq: String,
        /// `eventN`, the node the press-to-bind reader opens.
        pub event_node: Option<String>,
    }

    impl Pad {
        /// `SDL-0`.
        pub fn device(&self) -> String {
            format!("SDL-{}", self.number)
        }

        /// The key a saved table is kept under: vendor and product, the name
        /// SDL reports and the kernel's unique id. Never the event number or
        /// SDL's number, which change with plug order (see
        /// [`crate::controller::bind`]).
        pub fn identity(&self) -> String {
            format!("{:04x}:{:04x}:{}:{}", self.vendor, self.product, self.name, self.uniq)
        }
    }

    /// Where the view came from.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Source {
        /// SDL itself, started as PenguinScreen2 starts it
        /// ([`crate::sdl_input`]): the numbers are SDL's.
        Sdl,
        /// The kernel's own list on this machine, read by the launcher when
        /// SDL could not be started.
        Kernel,
        /// A file named by [`DEVICES_FILE_ENV`].
        File(PathBuf),
        /// This operating system is not supported yet, or the list could not
        /// be read; the text says which.
        Unsupported(String),
    }

    /// Every device PenguinScreen2 will open, in the order it will open them.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct View {
        pub pads: Vec<Pad>,
        pub source: Source,
    }

    impl View {
        pub fn gamepads(&self) -> impl Iterator<Item = &Pad> {
            self.pads.iter().filter(|p| p.recognised)
        }
    }

    /// PenguinScreen2's numbering for devices without Steam slots: see
    /// [`assign_numbers_with_slots`].
    pub fn assign_numbers(gamepad: &[bool]) -> Vec<u32> {
        assign_numbers_with_slots(&gamepad.iter().map(|g| (*g, None)).collect::<Vec<_>>())
    }

    /// PenguinScreen2's numbering, given SDL's announcement order, whether
    /// each device is a gamepad and its Steam slot if it has one.
    ///
    /// SDL (`SDL_PrivateJoystickAdded`) gives a device its Steam slot as its
    /// player index, else a gamepad the lowest index no device holds
    /// (`SDL_FindFreePlayerIndex`), else nothing; a device given an index
    /// another holds takes it, and the other moves to the lowest free one
    /// (`SDL_SetJoystickIDForPlayerIndex`). Every device is added before
    /// PenguinScreen2 sees the first event, so it reads the final indices.
    /// PenguinScreen2 keeps a device's index unless it is missing or a device
    /// it opened earlier already has that number, and otherwise takes its own
    /// lowest free number (`GetFreePlayerId`).
    pub fn assign_numbers_with_slots(devices: &[(bool, Option<u32>)]) -> Vec<u32> {
        // SDL's player table: index -> device.
        let mut players: Vec<Option<usize>> = Vec::new();
        let find_free = |players: &Vec<Option<usize>>| players.iter().position(Option::is_none).unwrap_or(players.len());
        fn set(players: &mut Vec<Option<usize>>, index: usize, device: usize) {
            if index >= players.len() {
                players.resize(index + 1, None);
            }
            let existing = players[index].replace(device);
            if let Some(other) = existing.filter(|o| *o != device) {
                let free = players.iter().position(Option::is_none).unwrap_or(players.len());
                set(players, free, other);
            }
        }
        for (device, (is_pad, slot)) in devices.iter().enumerate() {
            let index = match slot {
                Some(s) => Some(*s as usize),
                None if *is_pad => Some(find_free(&players)),
                None => None,
            };
            if let Some(index) = index {
                set(&mut players, index, device);
            }
        }
        let sdl_index = |device: usize| players.iter().position(|p| *p == Some(device)).map(|i| i as u32);
        let mut used = BTreeSet::new();
        let mut out = Vec::with_capacity(devices.len());
        for device in 0..devices.len() {
            let number = match sdl_index(device) {
                Some(n) if !used.contains(&n) => n,
                _ => (0u32..).find(|n| !used.contains(n)).unwrap_or(0),
            };
            used.insert(number);
            out.push(number);
        }
        out
    }

    /// The view from a device list, `openable` saying whether SDL could open
    /// an event node and `env` reading the environment, with no `[SDLHints]`.
    pub fn view_from(
        text: &str,
        openable: &dyn Fn(&str) -> bool,
        env: &dyn Fn(&str) -> Option<String>,
        source: Source,
    ) -> View {
        view_from_hints(text, openable, &Hints::new(env, &[]), source)
    }

    /// The view from a device list, with SDL's hints as PenguinScreen2 will
    /// set them.
    pub fn view_from_hints(text: &str, openable: &dyn Fn(&str) -> bool, hints: &Hints, source: Source) -> View {
        struct Found {
            device: InputDevice,
            name: String,
            kind: Kind,
            slot: Option<u32>,
        }
        let mut devices: Vec<Found> = parse_proc_devices(text)
            .into_iter()
            .filter_map(|d| {
                let node = d.event_node.clone()?;
                let kind = d.kind();
                let name = sdl_device_name(&d.name, d.vendor, d.product);
                if kind == Kind::Other || d.ignored_by_sdl(&name, hints) || !openable(&node) {
                    return None;
                }
                let slot = d.steam_slot();
                Some(Found { device: d, name, kind, slot })
            })
            .collect();
        // SDL's first scan: the Steam virtual pads that have a slot, by slot
        // (only the allowed ones are still here), then every other node by
        // sort_entries. The sort is stable, so equal keys keep the listing's
        // order.
        devices.sort_by_key(|f| match (f.slot, f.device.js_index) {
            (Some(slot), _) => (0u8, slot, 0u32),
            (None, Some(js)) => (1, js, f.device.event_number()),
            (None, None) => (2, f.device.event_number(), 0),
        });
        let numbers =
            assign_numbers_with_slots(&devices.iter().map(|f| (f.kind == Kind::Gamepad, f.slot)).collect::<Vec<_>>());
        let pads = devices
            .into_iter()
            .zip(numbers)
            .map(|(f, number)| Pad {
                number,
                name: f.name,
                vendor: f.device.vendor,
                product: f.device.product,
                recognised: f.kind == Kind::Gamepad,
                uniq: f.device.uniq.clone(),
                event_node: f.device.event_node.clone(),
            })
            .collect();
        View { pads, source }
    }

    #[cfg(test)]
    thread_local! {
        static TEST_LISTING: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    }

    /// Tests only: the device listing [`view_with_settings`] reads on this
    /// thread instead of the machine's, until set back to `None`.
    #[cfg(test)]
    pub fn set_listing_for_test(text: Option<String>) {
        TEST_LISTING.with(|t| *t.borrow_mut() = text);
    }

    /// Whether a test set a listing on this thread ([`set_listing_for_test`]);
    /// always `false` outside tests.
    pub fn listing_set_for_test() -> bool {
        #[cfg(test)]
        if TEST_LISTING.with(|t| t.borrow().is_some()) {
            return true;
        }
        false
    }

    /// The view of this machine, now, with no `[SDLHints]`.
    pub fn view() -> View {
        view_with_settings(&[])
    }

    /// The view of this machine, now, with the `[SDLHints]` pairs of
    /// PenguinScreen2's settings file.
    pub fn view_with_settings(sdl_hints: &[(String, String)]) -> View {
        let env = |k: &str| std::env::var(k).ok();
        let hints = Hints::new(&env, sdl_hints);
        #[cfg(test)]
        if let Some(text) = TEST_LISTING.with(|t| t.borrow().clone()) {
            return view_from_hints(&text, &|_| true, &hints, Source::Kernel);
        }
        if let Some(file) = std::env::var_os(DEVICES_FILE_ENV) {
            let path = PathBuf::from(file);
            return match std::fs::read_to_string(&path) {
                Ok(text) => view_from_hints(&text, &|_| true, &hints, Source::File(path)),
                Err(e) => View {
                    pads: Vec::new(),
                    source: Source::Unsupported(format!("{} could not be read: {e}", path.display())),
                },
            };
        }
        if !cfg!(target_os = "linux") {
            return View {
                pads: Vec::new(),
                source: Source::Unsupported("the launcher finds controllers for PenguinScreen2 on Linux only so far".into()),
            };
        }
        match std::fs::read_to_string(PROC_DEVICES) {
            Ok(text) => view_from_hints(
                &text,
                &|node| std::fs::File::open(format!("/dev/input/{node}")).is_ok(),
                &hints,
                Source::Kernel,
            ),
            Err(e) => View {
                pads: Vec::new(),
                source: Source::Unsupported(format!("{PROC_DEVICES} could not be read: {e}")),
            },
        }
    }
}

#[cfg(test)]
mod sdl_tests {
    use super::sdl::*;

    /// An original Xbox pad on a USB adapter, exactly as a Linux test
    /// machine's kernel listed it (2026-11-28).
    const XBOX_PAD_V2: &str = "I: Bus=0003 Vendor=045e Product=0289 Version=0121
N: Name=\"Microsoft X-Box pad v2 (US)\"
P: Phys=usb-0000:06:00.4-1.1/input0
S: Sysfs=/devices/pci0000:00/0000:00:08.1/0000:06:00.4/usb3/3-1/3-1.1/3-1.1:1.0/input/input382
U: Uniq=
H: Handlers=event16 js0
B: PROP=0
B: EV=20000b
B: KEY=6c3f000000000000 0 0 0 0
B: ABS=3003f
B: FF=107030000 0
";

    /// A keyboard and a laptop lid: never joysticks.
    const NOT_PADS: &str = "I: Bus=0019 Vendor=0000 Product=0005 Version=0000
N: Name=\"Lid Switch\"
S: Sysfs=/devices/platform/PNP0C0D:00/input/input0
H: Handlers=event0
B: PROP=0
B: EV=21
B: SW=1

I: Bus=0011 Vendor=0001 Product=0001 Version=ab41
N: Name=\"AT Translated Set 2 keyboard\"
S: Sysfs=/devices/platform/i8042/serio0/input/input3
H: Handlers=sysrq kbd event2 leds
B: PROP=0
B: EV=120013
B: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe
";

    /// A stick with joystick buttons (BTN_TRIGGER..) and no BTN_GAMEPAD, from
    /// a vendor no database names: SDL opens it as a joystick only.
    const UNKNOWN_STICK: &str = "I: Bus=0003 Vendor=1234 Product=5678 Version=0001
N: Name=\"Lane Test Stick\"
S: Sysfs=/devices/virtual/input/input90
H: Handlers=event21 js1
B: PROP=0
B: EV=b
B: KEY=ff00000000 0 0 0 0
B: ABS=3
";

    fn none(_: &str) -> Option<String> {
        None
    }

    fn view(text: &str) -> View {
        view_from(text, &|_| true, &none, Source::Kernel)
    }

    #[test]
    fn the_measured_xbox_pad_is_a_gamepad_and_a_keyboard_is_nothing() {
        let devices = parse_proc_devices(&format!("{NOT_PADS}\n{XBOX_PAD_V2}"));
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[2].event_node.as_deref(), Some("event16"));
        assert_eq!((devices[2].vendor, devices[2].product), (0x045e, 0x0289));
        assert_eq!(devices[2].kind(), Kind::Gamepad);
        assert_eq!(devices[0].kind(), Kind::Other);
        assert_eq!(devices[1].kind(), Kind::Other);
        assert_eq!(parse_proc_devices(UNKNOWN_STICK)[0].kind(), Kind::Joystick);
    }

    #[test]
    fn one_pad_is_sdl_0() {
        let v = view(&format!("{NOT_PADS}\n{XBOX_PAD_V2}"));
        assert_eq!(v.pads.len(), 1);
        assert_eq!(v.pads[0].device(), "SDL-0");
        assert!(v.pads[0].recognised);
        assert_eq!(v.pads[0].name, "Microsoft X-Box pad v2 (US)");
    }

    #[test]
    fn an_unknown_stick_is_seen_but_not_recognised() {
        let v = view(UNKNOWN_STICK);
        assert_eq!(v.pads.len(), 1);
        assert!(!v.pads[0].recognised);
        assert_eq!(v.gamepads().count(), 0);
    }

    /// PenguinScreen2 opens a plain joystick with its own lowest free number,
    /// so one announced before a gamepad takes SDL-0 from it.
    #[test]
    fn numbering_follows_penguinscreen2_when_a_joystick_comes_first() {
        assert_eq!(assign_numbers(&[true]), vec![0]);
        assert_eq!(assign_numbers(&[true, true]), vec![0, 1]);
        assert_eq!(assign_numbers(&[false, true]), vec![0, 1]);
        assert_eq!(assign_numbers(&[true, false, true]), vec![0, 1, 2]);
        assert_eq!(assign_numbers(&[false, true, true]), vec![0, 1, 2]);
        // Gamepad indices 0 and 1; the joystick between takes 1 first, so the
        // second gamepad falls to the lowest free number, 2.
        assert_eq!(assign_numbers(&[true, false, true, true]), vec![0, 1, 2, 3]);
    }

    /// The order is SDL's own first scan of /dev/input: by js index (the
    /// virtual pad is js1 here). The M2 build sorted by path under /sys,
    /// which gives the same order for these two; the cases where the two
    /// disagree are in m2_check_tests.
    #[test]
    fn the_order_is_sdls_first_scan_order() {
        let virtual_pad = XBOX_PAD_V2
            .replace("Product=0289", "Product=0f2e")
            .replace("Microsoft X-Box pad v2 (US)", "Microsoft X-Box 360 pad")
            .replace(
                "/devices/pci0000:00/0000:00:08.1/0000:06:00.4/usb3/3-1/3-1.1/3-1.1:1.0/input/input382",
                "/devices/virtual/input/input401",
            )
            .replace("event16 js0", "event22 js1");
        let v = view(&format!("{virtual_pad}\n{XBOX_PAD_V2}"));
        let names: Vec<(&str, u32)> = v.pads.iter().map(|p| (p.name.as_str(), p.number)).collect();
        assert_eq!(names, vec![("Microsoft X-Box pad v2 (US)", 0), ("Microsoft X-Box 360 pad", 1)]);
    }

    #[test]
    fn sdls_ignore_lists_from_the_environment_apply() {
        let env = |k: &str| (k == "SDL_GAMECONTROLLER_IGNORE_DEVICES").then(|| "0x045e/0x0289".to_string());
        assert!(view_from(XBOX_PAD_V2, &|_| true, &env, Source::Kernel).pads.is_empty());
        let only = |k: &str| (k == "SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT").then(|| "0x1234/0x5678".to_string());
        let v = view_from(&format!("{XBOX_PAD_V2}\n{UNKNOWN_STICK}"), &|_| true, &only, Source::Kernel);
        assert_eq!(v.pads.len(), 1);
        assert_eq!(v.pads[0].name, "Lane Test Stick");
        assert_eq!(vid_pid_list("0x045e/0x0289, 0x054C/0x0CE6"), [(0x045e, 0x0289), (0x054c, 0x0ce6)].into());
    }

    #[test]
    fn a_device_sdl_cannot_open_or_names_away_is_not_counted() {
        assert!(view_from(XBOX_PAD_V2, &|_| false, &none, Source::Kernel).pads.is_empty());
        let sensors = XBOX_PAD_V2.replace("Microsoft X-Box pad v2 (US)", "Wireless Controller Motion Sensors");
        assert!(view(&sensors).pads.is_empty());
        let fingerprint = XBOX_PAD_V2.replace("Microsoft X-Box pad v2 (US)", "uinput-fpc");
        assert!(view(&fingerprint).pads.is_empty());
    }
}
