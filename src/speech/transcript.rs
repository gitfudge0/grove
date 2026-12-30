//! Shared streaming hypothesis handling for desktop and the single-recording web worker.
use tinyasr::{Event, Word};

#[derive(Default)]
pub struct Transcript {
    text: String,
    committed: usize,
}

impl Transcript {
    pub fn update(&mut self, events: Vec<Event>) -> &str {
        for event in events {
            match event {
                Event::Partial { open, tail } => {
                    self.text.truncate(self.committed);
                    self.append(open.into_iter().chain(tail));
                }
                Event::Replace(words) => {
                    self.text.clear();
                    self.append(words);
                    self.committed = self.text.len();
                }
                Event::Commit(words) => {
                    self.text.truncate(self.committed);
                    self.append(words);
                    self.committed = self.text.len();
                }
                Event::Eou { .. } => {}
            }
        }
        &self.text
    }

    fn append(&mut self, words: impl IntoIterator<Item = Word>) {
        for word in words {
            if !word.join && !self.text.is_empty() {
                self.text.push(' ');
            }
            self.text.push_str(&word.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn word(text: &str) -> Word {
        Word {
            text: text.into(),
            start: 0.,
            end: 0.,
            join: false,
        }
    }

    #[test]
    fn revises_only_uncommitted_words() {
        let mut t = Transcript::default();
        let partial = |s| Event::Partial {
            open: vec![],
            tail: vec![word(s)],
        };
        assert_eq!(t.update(vec![partial("Test")]), "Test");
        assert_eq!(
            t.update(vec![Event::Commit(vec![word("Testing")]), partial("one")]),
            "Testing one"
        );
        assert_eq!(t.update(vec![partial("two")]), "Testing two");
        assert_eq!(
            t.update(vec![Event::Commit(vec![word("three.")])]),
            "Testing three."
        );
    }
}
