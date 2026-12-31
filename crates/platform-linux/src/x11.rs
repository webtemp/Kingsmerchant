use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};

use anyhow::Context;
use x11rb::rust_connection::{DefaultStream, RustConnection};

pub(crate) fn connect(display: Option<&str>) -> anyhow::Result<(RustConnection, usize)> {
    x11rb::connect(display)
        .or_else(|e| connect_abstract(display).map_err(|_| e))
        .context("X11 connect")
}

// The socket file in /tmp can vanish while the X server runs on; its abstract name can't.
fn connect_abstract(display: Option<&str>) -> anyhow::Result<(RustConnection, usize)> {
    let parsed = x11rb_protocol::parse_display::parse_display(display)?;
    anyhow::ensure!(
        matches!(parsed.host.as_str(), "" | "unix"),
        "not a local display"
    );
    let name = format!("/tmp/.X11-unix/X{}", parsed.display);
    let stream = UnixStream::connect_addr(&SocketAddr::from_abstract_name(name)?)?;
    let (stream, (family, address)) = DefaultStream::from_unix_stream(stream)?;
    let (auth_name, auth_data) = x11rb_protocol::xauth::get_auth(family, &address, parsed.display)
        .unwrap_or(None)
        .unwrap_or_default();
    let screen = usize::from(parsed.screen);
    let conn =
        RustConnection::connect_to_stream_with_auth_info(stream, screen, auth_name, auth_data)?;
    Ok((conn, screen))
}
