// SPDX-License-Identifier: MIT
//! A door to the compositor for one app (wp_security_context_v1). Through it
//! the compositor offers no pictures of the screen, no pretended keys or
//! touches, no list of windows and nothing that covers the others.

use std::{io, os::{fd::{AsFd, OwnedFd}, unix::net::UnixListener}, path::Path};

use wayland_client::{globals::{registry_queue_init, GlobalListContents}, protocol::wl_registry, Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::security_context::v1::client::{wp_security_context_manager_v1::{self, WpSecurityContextManagerV1}, wp_security_context_v1::{self, WpSecurityContextV1}};

struct Nothing;
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Nothing {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WpSecurityContextManagerV1, ()> for Nothing {
    fn event(_: &mut Self, _: &WpSecurityContextManagerV1, _: wp_security_context_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WpSecurityContextV1, ()> for Nothing {
    fn event(_: &mut Self, _: &WpSecurityContextV1, _: wp_security_context_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// Makes `socket`, which works as long as the other end of `closed` is open.
pub fn open(socket: &Path, id: &str, run: &str, closed: OwnedFd) -> io::Result<()> {
    let listener = UnixListener::bind(socket)?;
    let c = Connection::connect_to_env().map_err(io::Error::other)?;
    let (globals, mut queue) = registry_queue_init::<Nothing>(&c).map_err(io::Error::other)?;
    let q = queue.handle();
    let manager: WpSecurityContextManagerV1 = globals.bind(&q, 1..=1, ()).map_err(|e| io::Error::other(format!("the compositor can't keep an app apart: {e}")))?;
    let context = manager.create_listener(listener.as_fd(), closed.as_fd(), &q, ());
    context.set_sandbox_engine("org.azulejoos".into());
    context.set_app_id(id.into());
    context.set_instance_id(run.into());
    context.commit();
    context.destroy();
    manager.destroy();
    queue.roundtrip(&mut Nothing).map_err(io::Error::other)?;
    Ok(())
}
