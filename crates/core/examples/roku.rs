//! Roku smoke test.
//!   roku discover
//!   roku install <ip> <server-url>      (password in RBSYNC_ROKU_PASSWORD)
//!   roku launch <ip> <server-url>
use rbsync_core::roku;
use std::time::Duration;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("discover") => {
            for d in roku::discover(Duration::from_millis(2500)) {
                println!("{d:?}  (this PC as seen from it: {:?})", roku::local_ip_for(&d.ip));
            }
        }
        Some("install") if a.len() == 3 => {
            let pass = std::env::var("RBSYNC_ROKU_PASSWORD").expect("set RBSYNC_ROKU_PASSWORD");
            let zip = roku::channel_zip(&a[2], 1).expect("zip");
            println!("{:?}", roku::install(&a[1], &pass, &zip));
        }
        Some("launch") if a.len() == 3 => println!("{:?}", roku::wake_and_launch(&a[1], &a[2])),
        _ => eprintln!("usage: roku discover | install <ip> <server> | launch <ip> <server>"),
    }
}
