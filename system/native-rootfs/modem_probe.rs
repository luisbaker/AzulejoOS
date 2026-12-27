// SPDX-License-Identifier: MIT

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    time::Duration,
};

pub fn check_status(mut socket: UnixStream, timeout: Duration) -> io::Result<()> {
    socket.set_read_timeout(Some(timeout))?;
    socket.write_all(b"{\"action\":\"status\"}\n")?;
    let mut reply = String::new();
    BufReader::new(socket).take(4096).read_line(&mut reply)?;
    if !reply.ends_with('\n')
        || [
            r#""ok":true"#,
            r#""present":false"#,
            r#""sims":[]"#,
            r#""main":null"#,
        ]
        .iter()
        .any(|field| !reply.contains(field))
    {
        return Err(io::Error::other(
            "unexpected modem status for the virtual target",
        ));
    }
    Ok(())
}
