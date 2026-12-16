//! Bounded history inside the owner's existing private request transaction.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Memory(VecDeque<Exchange>);

#[derive(Serialize, Deserialize)]
struct Exchange {
    id: String,
    room: String,
    channel: String,
    question: String,
    answer: Option<String>,
}

impl Memory {
    pub fn mention(&mut self, id: &str, room: &str, channel: &str, question: &str) {
        if crate::asks::looks_secret(question) {
            return;
        }
        self.0.push_front(Exchange {
            id: id.into(),
            room: room.into(),
            channel: channel.into(),
            question: question.into(),
            answer: None,
        });
        // Keep at most six full exchanges per channel. Older entries retain
        // only the topic. Bound total storage even across many inactive rooms.
        let mut seen = 0;
        self.0.retain_mut(|e| {
            if e.room != room || e.channel != channel {
                return true;
            }
            seen += 1;
            if seen > 6 {
                e.question = e.question.chars().take(96).collect();
                e.answer = None;
            }
            seen <= 18
        });
        self.0.truncate(64);
    }

    pub fn approved(&mut self, id: &str, answer: &str) {
        if !crate::asks::looks_secret(answer)
            && let Some(e) = self.0.iter_mut().find(|e| e.id == id)
        {
            e.answer = Some(answer.chars().take(600).collect());
        }
    }

    pub fn context(&self, room: &str, channel: &str, current: &str) -> Value {
        let mut recent = Vec::new();
        let mut topics = Vec::new();
        for (i, e) in self
            .0
            .iter()
            .filter(|e| e.room == room && e.channel == channel)
            .enumerate()
        {
            if e.id == current {
                continue;
            }
            if i < 6 {
                recent.push(json!({"question":e.question,"approved_answer":e.answer}));
            } else {
                topics.push(&e.question);
            }
        }
        json!({"recent":recent,"older_topics":topics})
    }

    pub fn forget(&mut self, room: &str) {
        self.0.retain(|e| e.room != room);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_is_bounded_scoped_and_excludes_the_current_request() {
        let mut memory = Memory::default();
        for i in 0..30 {
            memory.mention(&i.to_string(), "a", "one", &format!("topic {i}"));
            memory.approved(&i.to_string(), &format!("approved {i}"));
        }
        memory.mention("b", "b", "one", "other room");
        memory.mention("c", "a", "two", "other channel");
        memory.mention("d", "a", "one", "password here");
        let context = memory.context("a", "one", "29");
        assert_eq!(context["recent"].as_array().unwrap().len(), 5);
        assert_eq!(context["recent"][0]["approved_answer"], "approved 28");
        assert_eq!(context["older_topics"].as_array().unwrap().len(), 12);
        let text = context.to_string();
        for excluded in [
            "topic 29",
            "approved 23",
            "other room",
            "other channel",
            "password",
        ] {
            assert!(!text.contains(excluded));
        }
        memory.forget("a");
        assert_eq!(memory.0.len(), 1);
    }
}
