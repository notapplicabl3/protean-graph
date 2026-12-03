//! The Protean console in Rune: views over the `console` crate's state. The app owns no truth:
//! every control is enabled from the latest snapshot, a press goes through the session, and the
//! outcome shows in the brain's words.
//!
//! - `attention`: the notices, their clicks, and the Dock badge's count.
//! - `brand`: the mark and the wordmark.
//! - `dock`: the Dock badge.
//! - `framehold`: the display clock stays on while input is recent, so a scroll is not halved.
//! - `framelog`: a frame log for a real window, off unless the environment names its file.
//! - `guide`: the Guide button's press, and the tests that hold the guide to the app's parts.
//! - `keys`: the window's own keys.
//! - `math`: display math drawn: the engine, the math fonts, the tiles and the cache.
//! - `menu_bar`: the menu-bar extra.
//! - `menus`: the File, Run and View menus.
//! - `state`: the one `State` and its presses, the dialog and the toasts.
//! - `pump`: the drivers, and their events applied on the main thread.
//! - `route`: what the main pane shows, and what opens where.
//! - `viewer`: the document reader and the Document window.
//! - `views`: one file per surface.
//! - `scenes`: the headless scenes, from the console crate's fixtures.
//! - `settings`: the saved brain root.
//! - `theme`: the Protean theme on the kit, from the Swift app's tokens.

pub mod attention;
pub mod brand;
pub mod dock;
pub mod framehold;
pub mod framelog;
pub mod guide;
pub mod keys;
pub mod math;
pub mod menu_bar;
pub mod menus;
pub mod pump;
pub mod route;
pub mod scenes;
pub mod settings;
pub mod state;
pub mod theme;
pub mod viewer;
pub mod views;

pub use route::Route;
pub use state::State;

/// The app's name, from the flavour of this build: the window's title, the menus and the
/// About row.
pub fn title() -> &'static str {
    console::Flavour::built().name()
}
/// The window's first size, in points.
pub const SIZE: (f32, f32) = (1040.0, 680.0);
