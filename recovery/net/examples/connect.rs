// SPDX-License-Identifier: MIT
//! Looks for a network, joins it and gets an address, for `tests/hwsim.sh`:
//! `connect INTERFACE NAME [--resolve HOST] [--hold SECONDS]`. The password
//! comes in AZULEJO_PASSWORD. Ends with 0 when online, 1 on an error, 3 for
//! a wrong password, 4 if the network isn't there, 5 if it doesn't answer.

#[cfg(target_os = "linux")]
fn main() {
    std::process::exit(match run() { Ok(code) => code, Err(e) => { eprintln!("error: {e}"); 1 } });
}

#[cfg(target_os = "linux")]
fn run() -> std::io::Result<i32> {
    use azulejo_net::{dhcp::Connection, dns, wifi::{Joined, Wifi}};
    use std::time::Duration;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let [interface, name, rest @ ..] = &args[..] else { return Err(std::io::Error::other("connect INTERFACE NAME [--resolve HOST] [--hold SECONDS]")) };
    let option = |o: &str| rest.iter().position(|a| a == o).and_then(|i| rest.get(i + 1));

    let mut wifi = Wifi::start(&std::env::var("AZULEJO_WPA").unwrap_or("wpa_supplicant".into()), interface)?;
    let all = wifi.scan()?;
    for n in &all { println!("network {} dBm {:?} {}", n.signal, n.security, n.name()) }
    let Some(n) = all.iter().find(|n| n.name() == *name) else { return Ok(4) };
    let joined = wifi.connect(&n.ssid, n.security, &std::env::var("AZULEJO_PASSWORD").unwrap_or_default(), Duration::from_secs(40))?;
    println!("joined {joined:?}");
    match joined { Joined::Connected => {} Joined::WrongPassword => return Ok(3), Joined::NotFound => return Ok(4), Joined::Timeout => return Ok(5) }

    let connection = Connection::start(interface, Duration::from_secs(30))?;
    println!("lease {:?}", connection.lease());
    if let Some(host) = option("--resolve") { println!("resolved {:?}", dns::resolve(host, &connection.lease().dns)?) }
    if let Some(s) = option("--hold").and_then(|s| s.parse().ok()) { std::thread::sleep(Duration::from_secs(s)); println!("lease {:?}", connection.lease()) }
    Ok(0)
}

#[cfg(not(target_os = "linux"))]
fn main() { println!("only on Linux") }
