//! The label rules from `data/`, compiled into the binary, and the optional
//! Model2Vec model for Topics (fetched once by scripts/fetch-model.sh).

use std::sync::OnceLock;

use atoshi_core::{Category, ContentType, Episode, EpisodeKind, Label, Labels, StaticModel, Topics};

use crate::paths;

pub fn labels() -> &'static Labels {
    static LABELS: OnceLock<Labels> = OnceLock::new();
    LABELS.get_or_init(|| {
        Labels::parse(
            include_str!("../../../data/categories.tsv"),
            include_str!("../../../data/url-rules.tsv"),
            include_str!("../../../data/apps.tsv"),
        )
        .expect("data/ files are checked by atoshi-core's tests")
    })
}

/// The Topic model, or `None` (with one hint) when the model files are missing.
pub fn topic_model() -> Option<&'static (StaticModel, Topics)> {
    static MODEL: OnceLock<Option<(StaticModel, Topics)>> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            let dir = paths::data_dir().join("models/potion-base-8M");
            let model = StaticModel::load(&dir)
                .map_err(|error| eprintln!("atoshi: Topics are off until scripts/fetch-model.sh has run ({error})"))
                .ok()?;
            let topics = Topics::new(include_str!("../../../data/topics.tsv"), &model)
                .map_err(|error| eprintln!("atoshi: {error}"))
                .ok()?;
            Some((model, topics))
        })
        .as_ref()
}

/// The meaning of an Episode: its Label and Topic path. A sensitive Topic
/// files the Episode under the Private Category with no Topic.
pub fn meaning(episode: &Episode) -> (Label, Option<String>) {
    let mut label = labels().label(&episode.kind);
    let EpisodeKind::Active(place) = &episode.kind else { return (label, None) };
    let (Some(_), Some(title)) = (&place.url, &place.title) else { return (label, None) };
    if label.content_type == ContentType::Feed {
        return (label, None);
    }
    let Some(guess) = topic_model().and_then(|(model, topics)| topics.guess(model, title)) else {
        return (label, None);
    };
    if guess.topic.private {
        label.category = Category::Private;
        return (label, None);
    }
    (label, Some(guess.topic.path.clone()))
}
