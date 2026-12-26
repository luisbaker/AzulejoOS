// SPDX-License-Identifier: MIT
//! What the status bar and the settings say, from what the system says.

use std::{env, fs};

use azulejo::tr;
use slint::{ComponentHandle, SharedString};

use crate::{system::{modem::{Cell, Sim}, wifi::Network, State}, Device, MainWindow, Net, SimRow, Status};

/// 1 to 4.
fn bars(n: &Network) -> i32 { (n.signal as i32 + 24).clamp(25, 100) / 25 }

/// The icon of the mobile network and its name; nothing when there is no news of it.
fn cell(c: &Cell) -> (&'static str, String) {
    match c.sim {
        _ if c.radio == Some(false) => ("", tr("Turned off")),
        Sim::Absent => ("no-sim", tr("No SIM")),
        Sim::Pin => ("locked", tr("SIM locked by a PIN")),
        Sim::Puk => ("locked", tr("SIM locked: it wants its PUK")),
        Sim::NetworkLocked => ("locked", tr("SIM not accepted by this phone")),
        Sim::Broken => ("locked", tr("The SIM can't be read")),
        _ if c.registered => {
            let on = if c.tech.is_empty() {
                tr("Connected")
            } else if c.mode.is_empty() {
                c.tech.into()
            } else {
                format!("{} {}", c.tech.trim_end_matches('+'), c.mode)
            };
            ("on", if c.roaming { tr("{}, roaming").replace("{}", &on) } else { on })
        }
        Sim::Unknown => ("", tr("Not known yet")),
        Sim::Ready => ("none", tr("Looking for a network")),
    }
}
fn signal(c: &Cell) -> String { tr("{} of 5").replace("{}", &c.bars.to_string()) }

pub fn status(s: &State, (battery, charging): (i32, bool)) -> Status {
    let (icon, name) = s.cell.as_ref().map(cell).unwrap_or_default();
    let on = s.cell.as_ref().filter(|_| icon == "on");
    Status {
        cell: icon.into(),
        cell_label: on.map_or(name, |c| tr("Mobile signal, {} of 5").replace("{}", &c.bars.to_string())).into(),
        bars: on.map_or(0, |c| c.bars),
        tech: on.map_or("", |c| c.tech).into(),
        operator: on.map_or("", |c| &c.operator).into(),
        wifi: s.network().map_or(0, bars),
        bluetooth: s.bluetooth == Some(true),
        plane: s.plane,
        battery, charging,
    }
}

fn net(n: &Network) -> Net {
    use crate::system::wifi::Security;
    Net {
        name: n.name.as_str().into(), bars: bars(n), password: n.security.password(),
        can_join: n.security != Security::Other || n.saved, saved: n.saved, on: n.on,
    }
}

fn size(bytes: u64) -> SharedString { azulejo::bytes(bytes).into() }

pub fn show(ui: &MainWindow, s: &State, bat: &crate::BatteryInfo) {
    let d = ui.global::<Device>();
    d.set_battery(bat.level);
    d.set_charging(bat.charging);
    d.set_battery_health(bat.health.as_str().into());
    d.set_battery_cycles(bat.cycles.as_str().into());
    d.set_battery_temp(bat.temp.as_str().into());
    d.set_battery_remaining(bat.remaining.as_str().into());
    d.set_has_light(s.light.is_some());
    d.set_has_wifi(s.wifi.is_some());
    d.set_wifi(s.wifi == Some(true));
    let nets: Vec<_> = s.networks.iter().map(net).collect();
    if let Some(n) = nets.iter().find(|n| n.name == d.get_net().name) { d.set_net(n.clone()) }
    crate::put(d.get_nets(), nets, |n| d.set_nets(n));
    d.set_has_bluetooth(s.bluetooth.is_some());
    d.set_bluetooth(s.bluetooth == Some(true));
    d.set_has_data(s.data.is_some());
    d.set_data(s.data == Some(true));
    d.set_has_radios(s.radios());
    d.set_plane(s.plane);
    d.set_has_modem(s.cell.is_some());
    if let Some(c) = &s.cell {
        d.set_operator(c.operator.as_str().into());
        d.set_network(cell(c).1.into());
        d.set_signal(if c.registered { signal(c) } else { String::new() }.into());
        let sims = c.sims.iter().enumerate().map(|(i, card)| SimRow {
            name: { let n = crate::sim::name(i, c.sims.len()); if card.built_in { format!("{n} (eSIM)") } else { n } }.into(),
            asks: !card.off && matches!(card.sim, Sim::Pin | Sim::Puk), on: !card.off, there: card.sim != Sim::Absent,
            about: match card.sim {
                _ if card.off => tr("Turned off"),
                Sim::Ready => {
                    let mut does = vec![if !card.operator.is_empty() { card.operator.clone() } else if card.registered { tr("On the network") } else { tr("Ready") }];
                    if c.data == Some(true) && c.data_now == Some(i) { does.push(tr("internet")) }
                    does.join(", ")
                }
                Sim::Absent => tr("No SIM"),
                Sim::Pin => tr("Wants its PIN. Tap to type it."),
                Sim::Puk => tr("Locked. Only its PUK, from the operator, opens it."),
                Sim::NetworkLocked => tr("SIM not accepted by this phone"),
                Sim::Broken => tr("The SIM can't be read"),
                Sim::Unknown => tr("Not known yet"),
            }.into(),
        }).collect();
        crate::put(d.get_sims(), sims, |s| d.set_sims(s));
        // Something to choose only while two could do it.
        d.set_two_sims(c.sims.iter().filter(|s| !s.off && s.sim != Sim::Absent).count() > 1);
        let row = |sim: Option<usize>| sim.map_or(-1, |n| n as i32);
        d.set_data_sim(row(c.data_sim));
        d.set_call_sim(row(c.call_sim));
        d.set_has_abroad(c.abroad.is_some());
        d.set_abroad(c.abroad == Some(true));
    }
    d.set_has_clock(s.clock.is_some());
    if let Some((zone, auto)) = &s.clock {
        d.set_zone(zone.as_str().into());
        d.set_auto_time(*auto);
    }
    if let Some((all, free)) = s.storage {
        let used = all.saturating_sub(free);
        d.set_size(size(all));
        d.set_free(size(free));
        d.set_used(size(used));
        d.set_full((used as f64 / all as f64) as f32);
    }
}

/// What stays the same while the phone is on.
pub fn show_phone(ui: &MainWindow) {
    // A test puts a folder of its own in the place of the phone's root.
    let read = |file: &str| fs::read_to_string(env::var("AZULEJO_ROOT").unwrap_or_default() + file).unwrap_or_default();
    let d = ui.global::<Device>();
    d.set_version(read("/usr/lib/os-release").lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("AzulejoOS").trim_matches('"').into());
    d.set_kernel(read("/proc/sys/kernel/osrelease").trim().into());
    d.set_model(read("/sys/firmware/devicetree/base/model").trim_matches(['\0', '\n', ' ']).into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_a_made_up_signal() {
        let icon = |c: Cell| status(&State { cell: Some(c), ..Default::default() }, (-1, false));
        assert_eq!(status(&State::default(), (-1, false)).cell, "", "no modem, no icon");
        assert_eq!(icon(Cell::default()).cell, "", "nor before it says something");
        let on = Cell { sim: Sim::Ready, radio: Some(true), registered: true, bars: 3, tech: "4G", ..Default::default() };
        let s = icon(on.clone());
        assert_eq!((s.cell.as_str(), s.bars, s.tech.as_str(), s.cell_label.as_str()), ("on", 3, "4G", "Mobile signal, 3 of 5"));
        let s = icon(Cell { radio: Some(false), ..on.clone() });
        assert_eq!((s.cell.as_str(), s.bars, s.tech.as_str()), ("", 0, ""), "the radio is off");
        assert_eq!(icon(Cell { registered: false, ..on.clone() }).cell, "none");
        assert_eq!(icon(Cell { sim: Sim::Absent, registered: false, ..on.clone() }).cell, "no-sim");
        assert_eq!(icon(Cell { sim: Sim::Pin, registered: false, ..on.clone() }).cell, "locked");
        let nsa = Cell { tech: "5G", mode: "NSA", ..on.clone() };
        assert_eq!((icon(nsa.clone()).tech.as_str(), cell(&nsa).1.as_str()), ("5G", "5G NSA"));
        let sa = Cell { tech: "5G+", mode: "SA", ..on };
        assert_eq!((icon(sa.clone()).tech.as_str(), cell(&sa).1.as_str()), ("5G+", "5G SA"));
    }

    #[test]
    fn strengths() {
        let n = |signal| Network { name: "x".into(), signal, security: crate::system::wifi::Security::Open, on: true, saved: false };
        assert_eq!([0, 25, 26, 50, 75, 100].map(|s| bars(&n(s))), [1, 1, 2, 2, 3, 4]);
    }
}
