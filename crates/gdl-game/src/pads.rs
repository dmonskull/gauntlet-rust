//! Controllers the gamepad library's own list doesn't know yet. Without a
//! mapping it falls back to a generic layout, and the Xbox Wireless
//! Controller over Bluetooth on Linux then reads its stick so the hero
//! flickered between standing, walking and running (the animation
//! restarting: Mark's playtest, 2026-11-28). These lines come from the SDL
//! game controller database (github.com/mdqinc/SDL_GameControllerDB) and
//! are handed to the library through `SDL_GAMECONTROLLERCONFIG`, after any
//! the player has set there, so a mapping of their own still wins.

/// SDL mapping lines (one per controller).
const MAPPINGS: &[&str] = &[
    // Xbox Wireless (Series) Controller, Bluetooth, firmware 5.23.
    "050000005e040000130b000023050000,Xbox Series Controller,a:b0,b:b1,back:b10,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,guide:b12,leftshoulder:b6,leftstick:b13,lefttrigger:a5,leftx:a0,lefty:a1,misc1:b15,rightshoulder:b7,rightstick:b14,righttrigger:a4,rightx:a2,righty:a3,start:b11,x:b3,y:b4,platform:Linux,",
];

/// Adds [`MAPPINGS`] to `SDL_GAMECONTROLLERCONFIG`. Call first thing in
/// `main`, before any other thread starts and before the app (and its
/// gamepad library) is built.
pub fn add_known_pads() {
    let own = std::env::var("SDL_GAMECONTROLLERCONFIG").unwrap_or_default();
    let mut all = own.clone();
    for line in MAPPINGS {
        let guid = line.split(',').next().unwrap_or_default();
        if !own.contains(guid) {
            if !all.is_empty() && !all.ends_with('\n') {
                all.push('\n');
            }
            all.push_str(line);
        }
    }
    if all != own {
        // SAFETY: called at the very start of `main`, while the program is
        // still single-threaded.
        unsafe { std::env::set_var("SDL_GAMECONTROLLERCONFIG", all) };
    }
}
