//! A bad network between one client and a host on this machine, for tests:
//! `proxy <listen port> <host port> <lost per thousand> <seconds> [jitter ms]`.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

fn main() -> std::io::Result<()> {
    let args: Vec<u32> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let [listen, host, lose, seconds, ref rest @ ..] = args[..] else {
        eprintln!(
            "usage: proxy <listen port> <host port> <lost per thousand> <seconds> [jitter ms]"
        );
        std::process::exit(2);
    };
    let jitter = rest.first().copied().unwrap_or(0);
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, listen as u16))?;
    socket.set_read_timeout(Some(Duration::from_millis(if jitter > 0 {
        1
    } else {
        500
    })))?;
    // Held back packets and when to let them go.
    let mut held: Vec<(Instant, SocketAddr, Vec<u8>)> = Vec::new();
    let server = SocketAddr::from((Ipv4Addr::LOCALHOST, host as u16));
    let mut client = None;
    let mut seed = 0x2545_f491_u32;
    let (mut passed, mut lost) = (0u64, 0u64);
    let start = Instant::now();
    let mut buf = [0; 2048];
    while start.elapsed() < Duration::from_secs(seconds.into()) {
        let now = Instant::now();
        held.retain(|(due, to, bytes)| {
            let wait = *due > now;
            if !wait {
                let _ = socket.send_to(bytes, to);
            }
            wait
        });
        // Time-outs, and Windows reporting a port that is not open yet.
        let Ok((len, from)) = socket.recv_from(&mut buf) else {
            continue;
        };
        let to = if from == server {
            client
        } else {
            client = Some(from);
            Some(server)
        };
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        match to {
            Some(to) if seed % 1000 >= lose => {
                passed += 1;
                if jitter == 0 {
                    let _ = socket.send_to(&buf[..len], to);
                } else {
                    let late = Duration::from_millis(u64::from(seed / 1000 % (jitter + 1)));
                    held.push((Instant::now() + late, to, buf[..len].to_vec()));
                }
            }
            _ => lost += 1,
        }
    }
    println!("passed {passed}, lost {lost}");
    Ok(())
}
