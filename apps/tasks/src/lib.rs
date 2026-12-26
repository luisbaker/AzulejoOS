// SPDX-License-Identifier: MIT
//! Tasks app with multiple lists, due dates, priority, undo, and live tile.

pub mod model;

use std::{cell::RefCell, rc::Rc};

use azulejo::{phone::now_ms, tr};
use model::{today_iso, Task, TaskStore};
use slint::ComponentHandle;

slint::include_modules!();

struct State {
    store: TaskStore,
    editing_id: Option<String>,
    editing_list_id: String,
    selected_list_id: String,
    return_page: i32,
}

fn task_count_label(n: usize) -> String {
    if n == 1 {
        tr("1 open task")
    } else {
        tr("{} open tasks").replace("{}", &n.to_string())
    }
}

fn to_row(store: &TaskStore, task: &Task, today: &str) -> TaskRowData {
    let list_name = store.list_name(&task.list_id);
    let overdue = task.due_date.as_deref().is_some_and(|d| d < today);
    let subtitle = if task.notes.is_empty() {
        list_name
    } else {
        format!("{list_name} · {}", task.notes)
    };
    TaskRowData {
        id: task.id.as_str().into(),
        title: task.title.as_str().into(),
        subtitle: subtitle.into(),
        due: task.due_date.as_deref().unwrap_or("").into(),
        overdue,
        priority: task.priority,
        completed: task.completed,
    }
}

fn refresh(ui: &MainWindow, state: &State) {
    let today = today_iso();
    let s = &state.store;
    ui.set_today_tasks(azulejo::list(
        s.today_tasks(&today).into_iter().map(|t| to_row(s, t, &today)),
    ));
    ui.set_all_tasks(azulejo::list(
        s.all_open_tasks().into_iter().map(|t| to_row(s, t, &today)),
    ));
    ui.set_done_tasks(azulejo::list(
        s.done_tasks().into_iter().map(|t| to_row(s, t, &today)),
    ));
    ui.set_lists(azulejo::list(s.lists().iter().map(|l| ListSummary {
        id: l.id.as_str().into(),
        name: tr(&l.name).into(),
        subtitle: task_count_label(s.list_open_count(&l.id)).into(),
    })));
    if !state.selected_list_id.is_empty() {
        ui.set_selected_list_name(s.list_name(&state.selected_list_id).into());
        ui.set_list_tasks(azulejo::list(
            s.tasks_in_list(&state.selected_list_id)
                .into_iter()
                .map(|t| to_row(s, t, &today)),
        ));
        ui.set_can_delete_list(s.lists().len() > 1);
    }
}

fn open_editor(ui: &MainWindow, state: &mut State, id: &str, default_list: &str, return_page: i32) {
    state.return_page = return_page;
    if let Some(task) = state.store.task(id).cloned() {
        state.editing_id = Some(task.id);
        state.editing_list_id = task.list_id;
        ui.set_editing_existing(true);
        ui.set_edit_title(task.title.into());
        ui.set_edit_due(task.due_date.unwrap_or_default().into());
        ui.set_edit_priority(task.priority);
        ui.set_edit_notes(task.notes.into());
    } else {
        state.editing_id = None;
        state.editing_list_id = default_list.to_string();
        ui.set_editing_existing(false);
        ui.set_edit_title("".into());
        let initial_due = if return_page == 0 && ui.get_tab() == 0 {
            today_iso()
        } else {
            String::new()
        };
        ui.set_edit_due(initial_due.into());
        ui.set_edit_priority(false);
        ui.set_edit_notes("".into());
    }
    ui.set_edit_list_name(state.store.list_name(&state.editing_list_id).into());
    ui.set_title_error("".into());
    ui.set_due_error("".into());
    ui.global::<App>().set_page(1);
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);

    let store = TaskStore::open();
    let default_list = store.default_list_id().to_string();
    let state = Rc::new(RefCell::new(State {
        store,
        editing_id: None,
        editing_list_id: default_list.clone(),
        selected_list_id: default_list,
        return_page: 0,
    }));
    refresh(&ui, &state.borrow());

    ui.on_quick_add({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let title = ui.get_quick_title();
            let due = if ui.get_tab() == 0 { today_iso() } else { String::new() };
            let mut st = state.borrow_mut();
            let list_id = st.store.default_list_id().to_string();
            match st.store.add_task(&list_id, &title, &due, false, "", now_ms()) {
                Ok(_) => {
                    ui.set_quick_title("".into());
                    refresh(&ui, &st);
                }
                Err(msg) => {
                    ui.global::<App>().invoke_say(tr(msg).into());
                }
            }
        }
    });

    ui.on_toggle_task({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.store.toggle_complete(id.as_str());
            refresh(&ui, &st);
        }
    });

    ui.on_open_task({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let from_page = ui.global::<App>().get_page();
            let default_list = if from_page == 2 {
                st.selected_list_id.clone()
            } else {
                st.store.default_list_id().to_string()
            };
            open_editor(&ui, &mut st, id.as_str(), &default_list, from_page);
        }
    });

    ui.on_open_task_in_list({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let list_id = st.selected_list_id.clone();
            open_editor(&ui, &mut st, "", &list_id, 2);
        }
    });

    ui.on_cycle_edit_list({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let lists = st.store.lists();
            if lists.is_empty() {
                return;
            }
            let cur = lists
                .iter()
                .position(|l| l.id == st.editing_list_id)
                .unwrap_or(0);
            let next = (cur + 1) % lists.len();
            st.editing_list_id = lists[next].id.clone();
            ui.set_edit_list_name(st.store.list_name(&st.editing_list_id).into());
        }
    });

    ui.on_save_task({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let title = ui.get_edit_title();
            let due = ui.get_edit_due();
            let priority = ui.get_edit_priority();
            let notes = ui.get_edit_notes();
            let mut st = state.borrow_mut();
            let list_id = st.editing_list_id.clone();
            let res = match st.editing_id.clone() {
                Some(id) => st.store.update_task(&id, &list_id, &title, &due, priority, &notes),
                None => st
                    .store
                    .add_task(&list_id, &title, &due, priority, &notes, now_ms())
                    .map(|_| ()),
            };
            match res {
                Ok(()) => {
                    let back_page = st.return_page;
                    refresh(&ui, &st);
                    ui.global::<App>().set_page(back_page);
                }
                Err("Enter a task title.") => ui.set_title_error(tr("Enter a task title.").into()),
                Err("Use YYYY-MM-DD format.") => ui.set_due_error(tr("Use YYYY-MM-DD format.").into()),
                Err(msg) => ui.global::<App>().invoke_say(tr(msg).into()),
            }
        }
    });

    ui.on_delete_task({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let Some(id) = st.editing_id.clone() else { return };
            let back_page = st.return_page;
            if st.store.delete_task(&id) {
                refresh(&ui, &st);
                ui.global::<App>().set_page(back_page);
                if st.store.has_undo() {
                    ui.global::<App>().invoke_offer(tr("Task deleted").into(), tr("undo").into());
                }
            } else {
                ui.global::<App>().invoke_say(tr("Couldn't save tasks").into());
            }
        }
    });

    ui.on_open_list({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.selected_list_id = id.into();
            refresh(&ui, &st);
            ui.global::<App>().set_page(2);
        }
    });

    ui.on_open_new_list({
        let weak = ui.as_weak();
        move || {
            let ui = weak.unwrap();
            ui.set_new_list_name("".into());
            ui.set_list_error("".into());
            ui.global::<App>().set_page(3);
        }
    });

    ui.on_save_list({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let name = ui.get_new_list_name();
            let mut st = state.borrow_mut();
            match st.store.add_list(&name) {
                Ok(_) => {
                    refresh(&ui, &st);
                    ui.global::<App>().set_page(0);
                    ui.set_tab(2);
                }
                Err(msg) => ui.set_list_error(tr(msg).into()),
            }
        }
    });

    ui.on_delete_selected_list({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let id = st.selected_list_id.clone();
            if st.store.delete_list(&id) {
                st.selected_list_id = st.store.default_list_id().to_string();
                refresh(&ui, &st);
                ui.global::<App>().set_page(0);
                ui.global::<App>().invoke_say(tr("List deleted").into());
            }
        }
    });

    ui.global::<App>().on_acted({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            if st.store.undo_delete() {
                refresh(&ui, &st);
            }
        }
    });

    ui.global::<App>().on_agreed({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.store.clear_completed();
            refresh(&ui, &st);
        }
    });

    Ok(ui)
}
