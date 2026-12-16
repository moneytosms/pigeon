use super::{Provider, Readiness, Session, guard};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub struct Adapter;
impl Provider for Adapter {
    fn supports_automatic(&self) -> bool {
        true
    }

    fn detect(&self) -> Readiness {
        Readiness {
            id: "fake".into(),
            installed: true,
            version: Some("1".into()),
            signed_in: Some(true),
            sign_in: String::new(),
            approval_only: false,
        }
    }
    fn sessions(&self, project: &Path) -> Result<Vec<Session>, String> {
        Ok(vec![Session {
            id: "fixture".into(),
            project: project.to_string_lossy().into_owned(),
            state: "recent".into(),
            at: crate::now().map_err(|_| "clock")?,
        }])
    }
    fn ask_with_context(
        &self,
        project: &Path,
        question: &str,
        session: Option<&str>,
        cancelled: &AtomicBool,
        board: bool,
        _: &super::RoomContext,
    ) -> Result<String, String> {
        if board {
            // The same empty-folder step a real adapter runs for board runs.
            guard::board_prompt(project, question)?;
        }
        if session.is_some() && session != Some("fixture") {
            return Err("not_found".into());
        }
        if question == "wait" {
            for _ in 0..100 {
                std::thread::sleep(std::time::Duration::from_millis(20));
                if cancelled.load(Ordering::SeqCst) {
                    return Err("cancelled".into());
                }
            }
        }
        if question.starts_with("You design a roadmap board for its owner.") {
            return Ok(r#"{"title":"Fake board","lanes":[{"name":"Open work","state":"not_done","group":"state","metrics":["percent","blocked"]}],"notes":["Drawn by the test provider"]}"#.into());
        }
        Ok(format!("[fake] {question}"))
    }
}
