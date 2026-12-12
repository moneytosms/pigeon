//! Compatibility entry points. Both exercises run a separate, disposable guest.
#![forbid(unsafe_code)]
#![cfg(unix)]
mod support;

#[tokio::test(flavor = "current_thread")]
#[ignore = "opens loopback sockets and disposable SQLite stores"]
async fn durable_delivery() {
    support::exercise("durable_delivery", |_| true).await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires local approval on stdin"]
async fn manual_review() {
    use std::io::{BufRead, Read};
    support::exercise("manual_review", |applicant| {
        eprintln!(
            "Disposable guest endpoint: {:02x?}\nType approve within 30 seconds and press Enter. Anything else declines.",
            applicant.device
        );
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut answer = Vec::new();
            let approved = std::io::stdin().lock().take(9).read_until(b'\n', &mut answer).is_ok()
                && answer == b"approve\n";
            let _ = tx.send(approved);
        });
        rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap_or(false)
    }).await;
}
