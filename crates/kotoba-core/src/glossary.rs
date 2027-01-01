//! Bounded session memory. Never feed uncommitted hypotheses back into ASR.
use std::collections::VecDeque;

#[derive(Default)]
pub struct Glossary {
    phrases: Vec<String>,
    recent: VecDeque<String>,
}

impl Glossary {
    pub fn new(input: &str) -> Self {
        let phrases = input
            .split([',', ';', '、', '，', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= 64)
            .take(64)
            .map(str::to_owned)
            .collect();
        Self {
            phrases,
            ..Default::default()
        }
    }

    pub fn terms(&self) -> Vec<&str> {
        self.phrases.iter().map(String::as_str).collect()
    }

    pub fn observe(&mut self, text: &str) -> bool {
        let mut changed = false;
        let mut seen = Vec::new();
        for word in text.split(|c| !matches!(c, 'ァ'..='ヺ' | 'ー')) {
            if !(3..=16).contains(&word.chars().count())
                || seen.contains(&word)
                || self.phrases.iter().any(|s| s == word)
            {
                continue;
            }
            seen.push(word);
            if self.recent.iter().any(|s| s == word) {
                if self.phrases.len() < 96 {
                    self.phrases.push(word.to_owned());
                    changed = true;
                }
            } else {
                if self.recent.len() == 128 {
                    self.recent.pop_front();
                }
                self.recent.push_back(word.to_owned());
            }
        }
        changed
    }
}

#[test]
fn learns_only_across_commits() {
    let mut g = Glossary::new(" 虎杖、宿儺, ");
    assert!(!g.observe("パンダとパンダ"));
    assert!(g.observe("パンダだ"));
    assert!(!g.observe("パンダ"));
    assert_eq!(g.terms(), ["虎杖", "宿儺", "パンダ"]);
}
