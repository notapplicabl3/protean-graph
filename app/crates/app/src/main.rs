//! The Protean app (Protean Prime or Protean Dev, by the build's flavour): one window over the brain root that `--brain`, the saved root or the
//! default names. The drivers start after the first frame; each driver's wake asks the main
//! thread to pump its events through the app handle.

use protean_rune::menus::{self, MenuSync};
use protean_rune::pump::Wake;
use protean_rune::{SIZE, State, keys, scenes, settings, theme, viewer, views};
use rune::{AppSpec, Chrome, Tx};
use std::sync::Arc;

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    s.tick(clock, tx)
}

/// Loads the images the window draws, once it has a waker.
fn setup(s: &mut State, waker: rune::Waker) {
    s.brand = Some(protean_rune::brand::Brand::load(waker.clone()));
    s.viewer = Some(protean_rune::viewer::Viewer::new(waker));
}

fn main() {
    rune_mac::launch();
    // The notices' identity (macOS reads it from the bundle; this does nothing there).
    let _ = rune_notify::register(&rune_notify::Identity::new(
        console::Flavour::built().bundle_id(),
        protean_rune::title(),
    ));
    let file = settings::saved_root_file();
    let root = match settings::startup(rune::extra_args(), file.as_deref()) {
        Ok(root) => root,
        Err(error) => {
            eprintln!("protean-rune: {error}");
            std::process::exit(2);
        }
    };
    let spec = AppSpec {
        scenes: scenes::SCENES,
        on_key: Some(keys::on_key),
        poll: Some(poll),
        min_size: Some((720.0, 520.0)),
        fonts: theme::FONTS,
        setup: Some(setup),
        families: theme::FAMILIES,
        ..AppSpec::new(protean_rune::title(), SIZE, State::unresolved, views::view)
    };
    let chrome = Chrome {
        full_size_content: true,
        // The lights' middle is on the middle of the wordmark's lowercase letters (26 points
        // down in the 48 point band): a light is 14 points tall.
        traffic_lights: Some((16.0, 19.0)),
        drag_regions: true,
    };
    let mut app = rune::App::new(spec)
        .chrome(chrome)
        .init(move || State::new(root).with_prefs(settings::app_folder()));
    // The File, Run and View menus as a state with no session shows them; `tick` sets them
    // again as the state changes.
    for item in menus::native(&menus::entries(&State::unresolved())) {
        app = app.menu_item(item);
    }
    // A frame log of both windows, only when the environment names its file.
    let frames = protean_rune::framelog::FrameLog::from_env();
    if let Some(log) = &frames {
        app = app.on_frame_encoded(log.recorder("main"));
    }
    // The Document window: registered now, hidden until a document is shown in it.
    let documents = viewer::window::attach(&mut app, frames.as_ref());
    let handle = app.handle();
    // A click on a notice, from any thread: the main thread brings the window forward and
    // follows the notice's route. Installed before the loop, so a click that launched the app
    // arrives too; a bare binary installs nothing.
    let clicks = handle.clone();
    rune_notify::on_click(move |click| {
        clicks.update(move |s, tx| s.follow_click(&click, tx));
    });
    let app = app.on_ready(move |_| {
        let pump = handle.clone();
        let wake: Wake = Arc::new(move || pump.update_if(|s, tx| s.pump(tx)));
        let documents = documents.clone();
        let (menu, bar) = (handle.clone(), handle.clone());
        handle.update(move |s, _| {
            s.document_window = Some(documents);
            s.set_menu_handle(MenuSync::new(menu));
            s.start_menu_bar(bar);
            s.start(wake.clone());
            // Only a launch owns the lobby process: a test or a scene starts no process.
            let acts = s.system_acts();
            s.start_lobby_process(acts, wake);
        });
    });
    if let Err(error) = app.try_run() {
        eprintln!("protean-rune: the window could not start: {error}");
        std::process::exit(1);
    }
}
