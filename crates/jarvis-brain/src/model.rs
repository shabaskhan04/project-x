use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Task {
    Router,
    Extractor,
    Reader,
    Cloud,
    Chat,
}
/// Only the brain can construct model inputs. Both transports use this envelope.
pub struct Prompt {
    pub(crate) task: Task,
    pub(crate) data: String,
}
impl Prompt {
    pub fn task(&self) -> Task {
        self.task
    }
    pub fn data(&self) -> &str {
        &self.data
    }
    pub fn grammar(&self) -> Option<&'static str> {
        (self.task == Task::Router).then_some(include_str!("../../../prompts/router.gbnf"))
    }
    pub fn system(&self) -> &'static str {
        match self.task {
            Task::Router => include_str!("../../../prompts/router.txt"),
            Task::Extractor => include_str!("../../../prompts/extractor.txt"),
            Task::Reader | Task::Cloud => include_str!("../../../prompts/reader.txt"),
            Task::Chat => include_str!("../../../prompts/chat.txt"),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Completion {
    pub text: String,
    pub log_probs: Vec<f32>,
}
pub trait Model {
    fn complete(&mut self, prompt: &Prompt) -> Option<Completion>;
}
#[derive(Default)]
pub struct Mock {
    script: VecDeque<Completion>,
    pub calls: Vec<Task>,
}
impl Mock {
    pub fn push(&mut self, s: &str) {
        self.script(Completion {
            text: s.into(),
            log_probs: vec![-0.1],
        })
    }
    pub fn script(&mut self, c: Completion) {
        if self.script.len() < 256 {
            self.script.push_back(c)
        }
    }
}
impl Model for Mock {
    fn complete(&mut self, p: &Prompt) -> Option<Completion> {
        if self.calls.len() < 256 {
            self.calls.push(p.task)
        }
        self.script.pop_front()
    }
}
/// Record checked responses only. Replay verifies the task order and never falls through.
#[derive(Default)]
pub enum Tape {
    #[default]
    Off,
    Record(Vec<(Task, Completion)>),
    Replay(VecDeque<(Task, Completion)>),
}
impl Tape {
    pub fn freeze(&self) -> Result<String> {
        if let Self::Record(rows) = self {
            return serde_json::to_string(rows).map_err(|_| Error::Invalid);
        }
        Err(Error::Invalid)
    }
    pub fn replay(s: &str) -> Result<Self> {
        if s.len() > 1_048_576 {
            return Err(Error::TooLarge);
        }
        Ok(Self::Replay(
            serde_json::from_str(s).map_err(|_| Error::Invalid)?,
        ))
    }
}
pub(crate) fn grounded(answer: &str, source: &str) -> bool {
    // Require whole lexical tokens, preserving punctuation inside dates and codes.
    fn tokens(s: &str) -> Vec<String> {
        s.split(|c: char| c.is_whitespace() || "()[]{}\",;!?“”".contains(c))
            .map(|t| t.trim_matches(['.', ':', '\'']).to_lowercase())
            .filter(|t| !t.is_empty())
            .collect()
    }
    let evidence = tokens(source);
    let words = tokens(answer);
    !words.is_empty()
        && words.iter().all(|w| {
            evidence.contains(w)
                || matches!(
                    w.as_str(),
                    "the"
                        | "is"
                        | "in"
                        | "a"
                        | "at"
                        | "on"
                        | "was"
                        | "and"
                        | "of"
                        | "to"
                        | "your"
                        | "you"
                )
        })
}
