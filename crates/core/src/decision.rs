//! The Decision Model: a question about a state, answered by picking among
//! fixed options with a probability for each (Jev-style; ADR 0003).

use crate::embed::StaticModel;

pub trait DecisionModel {
    /// One probability per option, summing to 1, that it best answers
    /// `question` about `state`.
    fn decide(&self, state: &str, question: &str, options: &[&str]) -> Vec<f32>;
}

/// Tier 1: compares the state's embedding with each option's. It does not
/// read the question; tier 2 (a letter-logit model) will.
pub struct EmbeddingDecider<'m> {
    pub model: &'m StaticModel,
    /// Lower is more decisive; similarities are divided by it before the softmax.
    pub temperature: f32,
}

impl DecisionModel for EmbeddingDecider<'_> {
    fn decide(&self, state: &str, _question: &str, options: &[&str]) -> Vec<f32> {
        let state = self.model.embed(state);
        let similarities: Vec<f32> = options.iter().map(|option| cosine(&state, &self.model.embed(option))).collect();
        softmax(&similarities, self.temperature)
    }
}

/// Dot product of two unit vectors.
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub fn softmax(scores: &[f32], temperature: f32) -> Vec<f32> {
    let max = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = scores.iter().map(|s| ((s - max) / temperature).exp()).collect();
    let total: f32 = exps.iter().sum();
    exps.iter().map(|e| e / total).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn softmax_sums_to_one_and_keeps_order() {
        let p = softmax(&[0.1, 0.5, 0.3], 0.1);
        assert!((p.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert!(p[1] > p[2] && p[2] > p[0]);
    }
}
