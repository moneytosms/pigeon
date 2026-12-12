//! Two local processes, one anonymous pipe for the out-of-band exchange.
#[path = "../trial/mod.rs"]
mod trial;
use pigeon_admission::{Applicant, Invite};
use pigeon_core::Room;
use std::{
    net::Ipv4Addr,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::time::timeout;
const CHILD: &str = "PIGEON_FIXTURE_GUEST";
const DEADLINE: Duration = Duration::from_secs(60);

// Test cancellation must not leave a guest running. Only this fixed test
// executable is started, before any inbound traffic. No peer-provided argv.
struct Guest(Child);
impl Drop for Guest {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
impl Guest {
    fn start(name: &'static str, room: Room, port: u16, invite: &Invite) -> Self {
        let mut child = Self(
            Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", name, "--nocapture"])
                .env_clear()
                .env(CHILD, "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let mut pipe = child.0.stdin.take().unwrap();
        trial::write_bootstrap(&mut pipe, room, port, invite);
        child
    }
    async fn finish(mut self) {
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert!(status.success(), "guest did not complete");
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

pub async fn exercise(name: &'static str, consent: impl FnOnce(Applicant) -> bool) {
    timeout(DEADLINE, async {
        if std::env::var_os(CHILD).is_some() {
            let initial = trial::bootstrap(std::io::stdin().lock(), Ipv4Addr::LOCALHOST);
            trial::guest(trial::endpoint(Ipv4Addr::LOCALHOST).await, initial).await;
        } else {
            trial::owner(
                trial::endpoint(Ipv4Addr::LOCALHOST).await,
                Ipv4Addr::LOCALHOST,
                |room, port, invite| Guest::start(name, room, port, invite).finish(),
                consent,
            )
            .await;
        }
    })
    .await
    .expect("process proof exceeded deadline");
}
