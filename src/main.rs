#![forbid(unsafe_code)]

use cedarhub::{app, settings};

fn main() {
    // Font smoothing must be known before the first frame; the rest loads in `init`.
    let mode = settings::default_path().map(|p| settings::Settings::load(&p).font_smoothing).unwrap_or_default();
    cedarhub::build().font_smoothing(app::rune_smoothing(mode)).run();
}
