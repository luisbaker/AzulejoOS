// SPDX-License-Identifier: MIT
//! What the screen shows and what each choice does.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use crate::{gpt::Slot, system::Phone, Row, Screen, Shared, Stage};
use slint::ComponentHandle;

/// How the recovery ends; the phone's `init` or `main` does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End { Start, Restart, Fastboot, PowerOff }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do { Home, Install, Repair, Slots, Use(Slot), Logs, Info, Android, More, End(End), Yes, No }

pub struct Menu {
    ui: Screen,
    phone: Phone,
    shared: Arc<Shared>,
    actions: RefCell<Vec<Do>>,
    shown: RefCell<Stage>,
    end: RefCell<Option<End>>,
}

fn row(title: &str, note: &str) -> Row { Row { title: title.into(), note: note.into() } }

impl Menu {
    pub fn new(ui: Screen, phone: Phone, shared: Arc<Shared>) -> Rc<Self> {
        let m = Rc::new(Menu { ui, phone, shared, actions: Default::default(), shown: RefCell::new(Stage::Idle), end: Default::default() });
        let weak = Rc::downgrade(&m);
        m.ui.on_pick(move |i| if let Some(m) = weak.upgrade() { m.pick(i) });
        m.go(Do::Home);
        m
    }

    fn show(&self, title: &str, text: &str, rows: Vec<(Do, Row)>) {
        let (actions, rows): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        *self.actions.borrow_mut() = actions;
        self.ui.set_heading(title.into());
        self.ui.set_text(text.into());
        self.ui.set_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
        self.ui.set_small(false);
        self.ui.set_warning(false);
        self.ui.set_progress(-1.);
        self.ui.set_chosen(0);
    }
    fn back() -> (Do, Row) { (Do::Home, row("voltar", "")) }

    pub fn pick(&self, i: i32) {
        let action = self.actions.borrow().get(i as usize).copied();
        if let Some(a) = action { self.go(a) }
    }
    /// The volume keys.
    pub fn step(&self, by: i32) {
        let n = self.actions.borrow().len() as i32;
        if n > 0 { self.ui.set_chosen((self.ui.get_chosen() + by).rem_euclid(n)) }
    }
    pub fn press(&self) { self.pick(self.ui.get_chosen()) }
    pub fn ended(&self) -> Option<End> { *self.end.borrow() }

    fn go(&self, to: Do) {
        match to {
            Do::Home => {
                let ready = self.phone.table().and_then(|t| t.active()).is_some_and(|s| self.phone.installed(s));
                let mut rows = vec![
                    (Do::Install, row("instalar o sistema", "por USB, a partir de um computador")),
                    (Do::Repair, row("reparar o disco", "procura e corrige erros; não apaga nada")),
                    (Do::Logs, row("registos", "para perceber porque algo falhou")),
                    (Do::More, row("mais", "trocar de sistema, informação, Android, reiniciar")),
                ];
                if ready { rows.insert(0, (Do::End(End::Start), row("arrancar o AzulejoOS", ""))) }
                self.show("recovery", if ready { "O que queres fazer?" } else { "O AzulejoOS ainda não está instalado neste telemóvel." }, rows);
            }
            Do::More => self.show("mais", "", vec![
                (Do::Slots, row("trocar de sistema", "entre os lados A e B")),
                (Do::Info, row("informação", "")),
                (Do::Android, row("voltar ao Android", "")),
                (Do::End(End::Fastboot), row("modo fastboot", "para o computador gravar imagens")),
                (Do::End(End::Restart), row("reiniciar", "")),
                (Do::End(End::PowerOff), row("desligar", "")),
                Self::back(),
            ]),
            Do::Install => {
                let (slot, all) = self.phone.plan();
                let what = if all { "Isto apaga tudo o que está na memória do telemóvel, incluindo os dados do Android.".to_string() }
                    else { format!("O novo sistema vai para o lado {}. As tuas coisas e o sistema em uso ficam.", slot.letter()) };
                self.show("instalar", &format!("1. Liga o telemóvel ao computador por USB\n2. No computador, abre no navegador:\n     http://172.16.42.1\n3. Escreve lá este código:\n     {}\n\n{what}\n\nNada é apagado sem confirmares aqui.", self.shared.code), vec![Self::back()]);
            }
            Do::Repair => {
                let text = self.phone.repair().unwrap_or_else(|e| format!("Não foi possível: {e}"));
                self.show("reparar", &text, vec![Self::back()]);
            }
            Do::Slots => {
                let active = self.phone.table().and_then(|t| t.active());
                let mut rows: Vec<_> = [Slot::A, Slot::B].into_iter().filter(|s| self.phone.installed(*s))
                    .map(|s| (Do::Use(s), row(&format!("usar o sistema {}", s.letter()), if Some(s) == active { "em uso" } else { "" }))).collect();
                let text = if rows.is_empty() { "Ainda não há nenhum sistema instalado." } else { "As tuas coisas são as mesmas nos dois." };
                rows.push(Self::back());
                self.show("trocar", text, rows);
            }
            Do::Use(s) => {
                let text = match self.phone.activate(s) { Ok(()) => format!("O telemóvel passa a arrancar o sistema {}.", s.letter()), Err(e) => e.to_string() };
                self.show("trocar", &text, vec![Self::back()]);
            }
            Do::Logs => {
                let all = self.phone.logs();
                let end: Vec<_> = all.lines().rev().take(160).collect();
                self.show("registos", &end.into_iter().rev().collect::<Vec<_>>().join("\n"), vec![Self::back()]);
                self.ui.set_small(true);
            }
            Do::Info => self.show("informação", &self.phone.info(), vec![Self::back()]),
            Do::Android => self.show("android", "O Android continua no lado A do telemóvel.\n\n1. Entra no modo fastboot\n2. No computador, corre:\n     fastboot --set-active=a\n     fastboot reboot\n3. No telemóvel, escolhe \"Factory data reset\"\n\nIsto apaga o AzulejoOS e o que tens nele.",
                vec![(Do::End(End::Fastboot), row("modo fastboot", "")), Self::back()]),
            Do::End(e) => *self.end.borrow_mut() = Some(e),
            Do::Yes => self.shared.answer(true),
            Do::No => { self.shared.answer(false); self.go(Do::Home) }
        }
    }

    /// Follows an install that runs in the USB page's thread.
    pub fn refresh(&self) {
        let now = self.shared.stage();
        if now == *self.shown.borrow() { return }
        let before = self.shown.replace(now.clone());
        match now {
            Stage::Ask { erases_all, slot } => {
                let text = if erases_all { "Vai apagar TUDO o que está na memória deste telemóvel, incluindo fotos e dados do Android.\n\nNão dá para desfazer.".to_string() }
                    else { format!("Vai substituir o sistema {slot}. As tuas coisas ficam.") };
                // "No" comes first, so a stray press erases nothing.
                self.show("instalar?", &text, vec![(Do::No, row("não", "")), (Do::Yes, row(if erases_all { "sim, apagar tudo" } else { "sim, instalar" }, ""))]);
                self.ui.set_warning(true);
            }
            Stage::Writing { done, total } => {
                if !matches!(before, Stage::Writing { .. }) { self.show("a instalar", "", vec![]) }
                self.ui.set_text(format!("{} de {} MB\n\nNão desligues o cabo nem o telemóvel.", done >> 20, total >> 20).into());
                self.ui.set_progress(done as f32 / total.max(1) as f32);
            }
            Stage::Done { slot } => self.show("instalado", &format!("O AzulejoOS está no lado {slot} e pronto a arrancar.\n\nO primeiro arranque demora alguns minutos."),
                vec![(Do::End(End::Start), row("arrancar o AzulejoOS", "")), Self::back()]),
            Stage::Failed(why) => self.show("falhou", &format!("{why}\n\nPodes tentar outra vez."), vec![(Do::Install, row("tentar outra vez", "")), Self::back()]),
            Stage::Idle => self.go(Do::Home),
        }
    }
    pub fn ui(&self) -> slint::Weak<Screen> { self.ui.as_weak() }
}
