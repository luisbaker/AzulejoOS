// SPDX-License-Identifier: MIT

use std::{cell::RefCell, rc::Rc};

use azulejo_shell::{show, MainWindow};
use slint::ComponentHandle;

#[test]
fn power_menu_respects_lock_and_confirmation() {
    let home = tempfile::tempdir().unwrap();
    let phone = azulejo::testing::start(home.path());
    let ui = MainWindow::new().unwrap();
    let actions = Rc::new(RefCell::new(Vec::new()));
    let received = actions.clone();
    ui.on_power(move |action| received.borrow_mut().push(action));
    ui.show().unwrap();

    show(&ui, "power-menu");
    phone.wait(80);
    assert!(phone.shows(&ui, "Restart and turn off"));
    phone.tap(&ui, "turn off");
    assert!(ui.get_locked() && ui.get_asking());
    assert_eq!(ui.get_power_after_unlock(), "poweroff");
    assert!(actions.borrow().is_empty());
    ui.invoke_back();
    phone.wait(16);
    assert!(ui.get_power_after_unlock().is_empty());

    ui.set_locked(false);
    show(&ui, "power-menu");
    phone.tap(&ui, "restart");
    assert_eq!(ui.get_question(), "reboot");
    assert!(actions.borrow().is_empty());
    phone.tap(&ui, "cancel");
    assert!(ui.get_question().is_empty());
    assert!(actions.borrow().is_empty());
}
