// SPDX-License-Identifier: MIT
//! Offline music player with library scanning, playlists, queue controls, and live tile.

pub mod library;

use std::{cell::RefCell, rc::Rc, time::Duration};

use azulejo::{tr, Tile};
use library::{format_duration, MusicPlayer, RepeatMode};
use slint::{ComponentHandle, Timer, TimerMode};

slint::include_modules!();

struct State {
    player: MusicPlayer,
    detail_indices: Vec<usize>,
    picking_song: Option<usize>,
}

fn song_count(n: usize) -> String {
    if n == 1 {
        tr("1 song")
    } else {
        tr("{} songs").replace("{}", &n.to_string())
    }
}

fn repeat_text(mode: RepeatMode) -> String {
    match mode {
        RepeatMode::Off => tr("repeat: off"),
        RepeatMode::All => tr("repeat: all"),
        RepeatMode::One => tr("repeat: one"),
    }
}

fn song_row(player: &MusicPlayer, index: usize) -> SongRow {
    let t = &player.tracks()[index];
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { t.artist.clone() };
    SongRow {
        index: index as i32,
        title: t.title.as_str().into(),
        artist: artist.into(),
        album: t.album.as_str().into(),
        duration: format_duration(t.duration_secs).into(),
        playing: player.current_track_index() == Some(index),
    }
}

fn refresh_ui(ui: &MainWindow, state: &State) {
    let p = &state.player;
    if let Some(track) = p.current_track() {
        ui.set_has_track(true);
        ui.set_now_title(track.title.as_str().into());
        let artist = if track.artist.is_empty() { tr("Unknown artist") } else { track.artist.clone() };
        ui.set_now_artist(artist.into());
        ui.set_now_album(track.album.as_str().into());
        let dur = track.duration_secs.max(1);
        ui.set_progress(p.elapsed_secs() as f32 / dur as f32);
        ui.set_elapsed_text(format_duration(p.elapsed_secs()).into());
        ui.set_duration_text(format_duration(track.duration_secs).into());
    } else {
        ui.set_has_track(false);
        ui.set_now_title("".into());
        ui.set_now_artist("".into());
        ui.set_now_album("".into());
        ui.set_progress(0.0);
        ui.set_elapsed_text("0:00".into());
        ui.set_duration_text("0:00".into());
    }
    ui.set_playing(p.is_playing());
    ui.set_shuffle(p.shuffle());
    ui.set_repeat_mode(p.repeat().code());
    ui.set_repeat_label(repeat_text(p.repeat()).into());

    ui.set_songs(azulejo::list((0..p.tracks().len()).map(|i| song_row(p, i))));
    ui.set_artists(azulejo::list(p.artists().into_iter().map(|(name, count)| GroupRow {
        name: name.into(),
        subtitle: song_count(count).into(),
    })));
    ui.set_albums(azulejo::list(p.albums().into_iter().map(|(album, artist, count)| {
        let subtitle = if artist.is_empty() {
            song_count(count)
        } else {
            format!("{artist} · {}", song_count(count))
        };
        GroupRow { name: album.into(), subtitle: subtitle.into() }
    })));
    ui.set_playlists(azulejo::list(p.playlists().iter().map(|pl| {
        let count = p.playlist_tracks(&pl.id).len();
        PlaylistRow {
            id: pl.id.as_str().into(),
            name: pl.name.as_str().into(),
            subtitle: song_count(count).into(),
        }
    })));
    ui.set_detail_songs(azulejo::list(
        state
            .detail_indices
            .iter()
            .copied()
            .filter(|&i| i < p.tracks().len())
            .map(|i| song_row(p, i)),
    ));
}

pub fn open() -> Result<MainWindow, slint::PlatformError> {
    let ui = MainWindow::new()?;
    azulejo::prepare!(ui);

    let root = library::music_dir();
    let player = MusicPlayer::load(&root, library::data_path(), Tile::new("azulejo.music"));
    let state = Rc::new(RefCell::new(State {
        player,
        detail_indices: Vec::new(),
        picking_song: None,
    }));
    refresh_ui(&ui, &state.borrow());

    let tick_timer = Rc::new(Timer::default());
    tick_timer.start(TimerMode::Repeated, Duration::from_secs(1), {
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            if st.player.is_playing() {
                st.player.tick();
                refresh_ui(&ui, &st);
            }
        }
    });
    // Keep the timer alive for the lifetime of the callbacks below.
    let _keep_timer = tick_timer.clone();

    ui.on_toggle_play({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let _ = &_keep_timer;
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.player.toggle_play();
            refresh_ui(&ui, &st);
        }
    });

    ui.on_prev_track({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.player.prev_track();
            refresh_ui(&ui, &st);
        }
    });

    ui.on_next_track({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.player.next_track();
            refresh_ui(&ui, &st);
        }
    });

    ui.on_toggle_shuffle({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.player.toggle_shuffle();
            refresh_ui(&ui, &st);
        }
    });

    ui.on_cycle_repeat({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.player.cycle_repeat();
            refresh_ui(&ui, &st);
        }
    });

    ui.on_play_song({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |index| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            if let Ok(i) = usize::try_from(index) {
                st.player.play_track(i);
                ui.set_tab(0);
                refresh_ui(&ui, &st);
            }
        }
    });

    ui.on_open_artist({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |artist| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.detail_indices = st.player.tracks_for_artist(artist.as_str());
            ui.set_detail_title(artist);
            refresh_ui(&ui, &st);
            ui.global::<App>().set_page(1);
        }
    });

    ui.on_open_album({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |album| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.detail_indices = st.player.tracks_for_album(album.as_str());
            ui.set_detail_title(album);
            refresh_ui(&ui, &st);
            ui.global::<App>().set_page(1);
        }
    });

    ui.on_open_playlist({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let title = st
                .player
                .playlists()
                .iter()
                .find(|p| p.id == id.as_str())
                .map(|p| p.name.clone())
                .unwrap_or_default();
            st.detail_indices = st.player.playlist_tracks(id.as_str());
            ui.set_detail_title(title.into());
            refresh_ui(&ui, &st);
            ui.global::<App>().set_page(1);
        }
    });

    ui.on_play_detail({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |pos| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            let indices = st.detail_indices.clone();
            if let Ok(start) = usize::try_from(pos) {
                if st.player.play_queue(indices, start) {
                    ui.set_tab(0);
                    ui.global::<App>().set_page(0);
                    refresh_ui(&ui, &st);
                }
            }
        }
    });

    ui.on_open_new_playlist({
        let weak = ui.as_weak();
        move || {
            let ui = weak.unwrap();
            ui.set_new_playlist_name("".into());
            ui.set_playlist_error("".into());
            ui.global::<App>().set_page(2);
        }
    });

    ui.on_save_playlist({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let name = ui.get_new_playlist_name();
            let mut st = state.borrow_mut();
            match st.player.create_playlist(&name) {
                Ok(pl_id) => {
                    if let Some(song_idx) = st.picking_song.take() {
                        st.player.add_to_playlist(&pl_id, song_idx);
                        ui.global::<App>().invoke_say(tr("Added to playlist").into());
                    }
                    refresh_ui(&ui, &st);
                    ui.global::<App>().set_page(0);
                    ui.set_tab(4);
                }
                Err(msg) => {
                    ui.set_playlist_error(tr(msg).into());
                }
            }
        }
    });

    ui.on_delete_playlist({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |id| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            if st.player.delete_playlist(id.as_str()) {
                refresh_ui(&ui, &st);
                ui.global::<App>().invoke_say(tr("Playlist deleted").into());
            }
        }
    });

    ui.on_pick_playlist({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |song_index| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.picking_song = usize::try_from(song_index).ok();
            refresh_ui(&ui, &st);
            ui.global::<App>().set_page(3);
        }
    });

    ui.on_add_to_playlist({
        let (weak, state) = (ui.as_weak(), state.clone());
        move |playlist_id| {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            if let Some(song_idx) = st.picking_song.take() {
                if st.player.add_to_playlist(playlist_id.as_str(), song_idx) {
                    ui.global::<App>().invoke_say(tr("Added to playlist").into());
                }
            }
            refresh_ui(&ui, &st);
            ui.global::<App>().set_page(0);
        }
    });

    ui.on_rescan({
        let (weak, state) = (ui.as_weak(), state.clone());
        move || {
            let ui = weak.unwrap();
            let mut st = state.borrow_mut();
            st.player.rescan(&library::music_dir());
            refresh_ui(&ui, &st);
        }
    });

    Ok(ui)
}
