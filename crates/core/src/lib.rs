//! OS-neutral core of Atoshi: everything after the Signal.
//!
//! Sensors live in the `sensors-*` crates and hand Signals to this crate
//! (ADR 0001). Terms follow GLOSSARY.md.

pub mod answers;
pub mod decision;
pub mod embed;
pub mod episode;
pub mod insights;
pub mod labels;
pub mod ledger;
pub mod grants;
mod seal;
pub mod sensor;
pub mod settings;
pub mod signal;
pub mod store;
pub mod topics;
pub mod twin;
pub mod x;

pub use episode::{Episode, EpisodeBuilder, EpisodeKind, Metrics, Place, Rules};
pub use insights::{AnalysisResponse, QueryLens, TwinDigest, analyze_question};
pub use labels::{Activity, Category, ContentType, Intent, Label, Labels};
pub use decision::{DecisionModel, EmbeddingDecider};
pub use embed::StaticModel;
pub use settings::TrackingSettings;
pub use signal::{Signal, SignalKind};
pub use store::{Record, Source, Store};
pub use topics::{Topic, TopicGuess, Topics};
pub use twin::{Node, Twin, View};
