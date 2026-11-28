//! Topics: what a page or post is about, picked from `data/topics.tsv` by
//! comparing a title's embedding with each Topic's.

use crate::decision::{cosine, softmax};
use crate::embed::StaticModel;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topic {
    pub id: u32,
    /// e.g. `/Computers & Electronics/Programming`.
    pub path: String,
    /// Sensitive Topics stay out of the Twin by default.
    pub private: bool,
    /// Extra words that sharpen matching.
    pub keywords: String,
}

impl Topic {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The text matched against: the leaf first, then its parents, then keywords.
    fn description(&self) -> String {
        let path = self.path.rsplit('/').filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
        format!("{path} {}", self.keywords).trim_end().to_string()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TopicGuess<'a> {
    pub topic: &'a Topic,
    pub probability: f32,
    /// Similarity lead over the runner-up: low means unsure.
    pub margin: f32,
}

pub struct Topics {
    topics: Vec<Topic>,
    vectors: Vec<Vec<f32>>,
}

/// Titles less similar than this to every Topic get none.
const MIN_SIMILARITY: f32 = 0.25;
const TEMPERATURE: f32 = 0.05;
/// Similarity added per title word found in a Topic's keywords, up to `MAX_BOOST`.
const KEYWORD_BOOST: f32 = 0.08;
const MAX_BOOST: f32 = 0.24;

impl Topics {
    /// Parses `topics.tsv` (id, path, private) and embeds each Topic once.
    pub fn new(tsv: &str, model: &StaticModel) -> Result<Self, String> {
        let mut topics = Vec::new();
        for (index, line) in tsv.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let mut columns = line.split('\t');
            let id = columns.next().and_then(|id| id.trim().parse().ok());
            let path = columns.next().map(str::trim).filter(|path| path.starts_with('/'));
            let (Some(id), Some(path)) = (id, path) else {
                return Err(format!("topics.tsv:{}: expected id and /path", index + 1));
            };
            let private = columns.next().is_some_and(|flag| flag.trim() == "private");
            let keywords = columns.next().unwrap_or_default().trim().to_string();
            topics.push(Topic { id, path: path.to_string(), private, keywords });
        }
        let vectors = topics.iter().map(|topic| model.embed(&topic.description())).collect();
        Ok(Self { topics, vectors })
    }

    pub fn all(&self) -> &[Topic] {
        &self.topics
    }

    /// Each Topic's similarity to `text`: embedding similarity, plus a small
    /// boost per word of `text` that is one of the Topic's keywords.
    pub fn similarities(&self, model: &StaticModel, text: &str) -> Vec<f32> {
        let words: Vec<String> = text
            .split(|c: char| !c.is_alphanumeric() && c != '+')
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect();
        let vector = model.embed(text);
        self.topics
            .iter()
            .zip(&self.vectors)
            .map(|(topic, topic_vector)| {
                let hits = topic.keywords.split_whitespace().filter(|keyword| words.iter().any(|w| w == keyword)).count();
                cosine(&vector, topic_vector) + (hits as f32 * KEYWORD_BOOST).min(MAX_BOOST)
            })
            .collect()
    }

    /// The index of the Topic with this leaf name.
    pub fn position(&self, name: &str) -> Option<usize> {
        self.topics.iter().position(|topic| topic.name() == name)
    }

    /// The Topic a page title is most likely about, if any is close enough.
    pub fn guess(&self, model: &StaticModel, title: &str) -> Option<TopicGuess<'_>> {
        let similarities = self.similarities(model, page_subject(title));
        let mut order: Vec<usize> = (0..similarities.len()).collect();
        order.sort_by(|a, b| similarities[*b].total_cmp(&similarities[*a]));
        let (&best, &second) = (order.first()?, order.get(1).unwrap_or(&order[0]));
        if similarities[best] < MIN_SIMILARITY {
            return None;
        }
        let probabilities = softmax(&similarities, TEMPERATURE);
        Some(TopicGuess {
            topic: &self.topics[best],
            probability: probabilities[best],
            margin: similarities[best] - similarities[second],
        })
    }
}

/// The part of a page title that is about the content: drops a trailing site
/// name such as `| Medium`, `- YouTube` or `/ X`.
pub fn page_subject(title: &str) -> &str {
    let title = title.trim();
    for separator in [" | ", " - ", " — ", " – ", " / ", " · "] {
        if let Some((subject, site)) = title.rsplit_once(separator)
            && site.split_whitespace().count() <= 3
            && subject.split_whitespace().count() >= 2
        {
            return subject.trim();
        }
    }
    title
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decision::{DecisionModel, EmbeddingDecider};
    use std::path::PathBuf;
    use std::time::Instant;

    /// The model is not in the repo (scripts/fetch-model.sh); these tests skip without it.
    fn model() -> Option<StaticModel> {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let dir = [
            home.join("Library/Application Support/Atoshi/models/potion-base-8M"),
            home.join(".local/share/atoshi/models/potion-base-8M"),
        ]
        .into_iter()
        .find(|dir| dir.join("model.safetensors").exists());
        let Some(dir) = dir else {
            eprintln!("skipped: run scripts/fetch-model.sh to test with the real model");
            return None;
        };
        Some(StaticModel::load(&dir).expect("model loads"))
    }

    #[test]
    fn a_rust_title_picks_programming_over_football() {
        let Some(model) = model() else { return };
        let decider = EmbeddingDecider { model: &model, temperature: TEMPERATURE };
        let p = decider.decide("Rust async explained", "What is this page about?", &["Programming", "Football"]);
        assert!(p[0] > p[1], "programming {} vs football {}", p[0], p[1]);

        let topics = Topics::new(include_str!("../../../data/topics.tsv"), &model).unwrap();
        let guess = topics.guess(&model, "Rust async explained: futures, executors and pinning").expect("a Topic");
        assert!(guess.topic.path.starts_with("/Computers & Electronics"), "got {}", guess.topic.path);
    }

    #[test]
    fn a_title_decision_takes_under_five_milliseconds() {
        let Some(model) = model() else { return };
        let topics = Topics::new(include_str!("../../../data/topics.tsv"), &model).unwrap();
        let started = Instant::now();
        for _ in 0..100 {
            topics.guess(&model, "Champions League: Bayern beat Arsenal in a late thriller");
        }
        let per_title = started.elapsed() / 100;
        assert!(per_title.as_millis() < 5, "{per_title:?} per title");
    }

    #[test]
    fn site_names_are_dropped_from_titles() {
        assert_eq!(page_subject("Rust async explained | Medium"), "Rust async explained");
        assert_eq!(page_subject("Why we sleep - YouTube"), "Why we sleep");
        assert_eq!(page_subject("Home / X"), "Home / X");
    }

    #[test]
    fn private_topics_are_marked() {
        let Some(model) = model() else { return };
        let topics = Topics::new(include_str!("../../../data/topics.tsv"), &model).unwrap();
        assert!(topics.all().iter().any(|topic| topic.path == "/News/Politics" && topic.private));
    }
}
