use std::cell::RefCell;

use azulejo::{tr, Storage, Tile};
use slint::ComponentHandle;

slint::include_modules!();

const ID: &str = "@ID@";

fn main() -> Result<(), slint::PlatformError> {
    azulejo::set_app_id(ID);
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);

    let (storage, tile) = (RefCell::new(Storage::open(ID)), Tile::new(ID));
    ui.set_count(storage.borrow().get("count").and_then(|n| n.parse().ok()).unwrap_or(0));
    let weak = ui.as_weak();
    ui.on_counted(move |n| {
        if !storage.borrow_mut().set("count", &n.to_string()) {
            weak.unwrap().global::<App>().invoke_say(tr("It wasn't saved").into());
        }
        if n == 0 { tile.clear() } else { tile.update(n as u32, &tr("Counter"), &tr("Taps: {}").replace("{}", &n.to_string())) }
    });
    ui.run()
}
