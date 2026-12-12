//! Explicit opt-in only. No application binaries, external endpoints or real data.
#![forbid(unsafe_code)]
#![cfg(unix)]
mod support;

#[tokio::test(flavor = "current_thread")]
#[ignore = "two isolated processes, loopback QUIC and disposable stores"]
async fn approved_retry_and_revoke() {
    support::exercise("approved_retry_and_revoke", |_| true).await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "two isolated processes, loopback QUIC and disposable stores"]
async fn refused_before_roster() {
    support::exercise("refused_before_roster", |_| false).await;
}
