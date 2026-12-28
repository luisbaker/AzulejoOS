// SPDX-License-Identifier: MIT

use std::{cell::RefCell, rc::Rc};

use azulejo_shell::{show, MainWindow};
use slint::{ComponentHandle, PhysicalSize};

#[test]
fn power_menu_respects_lock_and_confirmation() {
    let home = tempfile::tempdir().unwrap();
    let phone = azulejo::testing::start(home.path());
    let ui = MainWindow::new().unwrap();
    slint::select_bundled_translation("").unwrap();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let received = actions.clone();
    ui.on_power(move |action| received.borrow_mut().push(action));
    ui.show().unwrap();
    ui.window().set_size(PhysicalSize::new(480, 992));
    let tap = |label: &str| {
        // The confirmation may have the same labels as the page underneath.
        let items = phone.all(&ui, label);
        let item = items.last().unwrap_or_else(|| panic!("missing {label}"));
        let (position, size) = (item.absolute_position(), item.size());
        phone.touch(position.x + size.width / 2., position.y + size.height / 2.);
    };

    show(&ui, "power-menu");
    assert!(ui.get_power_menu(), "IPC opens the menu");
    phone.wait(80);
    assert!(phone.shows(&ui, "Restart and turn off"));
    tap("turn off");
    assert!(ui.get_locked() && ui.get_asking());
    assert_eq!(ui.get_power_after_unlock(), "poweroff");
    assert!(actions.borrow().is_empty());
    ui.invoke_back();
    phone.wait(16);
    assert!(ui.get_power_after_unlock().is_empty());

    ui.set_locked(false);
    phone.wait(400);
    show(&ui, "power-menu");
    phone.wait(80);
    assert!(ui.get_power_menu() && !ui.get_locked());
    tap("restart");
    assert_eq!(ui.get_question(), "reboot");
    assert!(actions.borrow().is_empty());
    tap("cancel");
    assert!(ui.get_question().is_empty());
    assert!(actions.borrow().is_empty());
}
