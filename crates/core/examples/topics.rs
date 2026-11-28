//! Prints the closest Topics for some titles:
//! `cargo run --release -p atoshi-core --example topics -- "a page title"`.

use atoshi_core::decision::cosine;
use atoshi_core::{StaticModel, Topics};

fn main() {
    let home = std::env::var("HOME").unwrap();
    let model = StaticModel::load(format!("{home}/Library/Application Support/Atoshi/models/potion-base-8M").as_ref()).unwrap();
    let pairs = [("football", "soccer"), ("football", "rust"), ("rust programming", "python programming"), ("bitcoin", "ethereum")];
    for (a, b) in pairs {
        println!("sim({a}, {b}) = {:.3}", cosine(&model.embed(a), &model.embed(b)));
    }
    let topics = Topics::new(include_str!("../../../data/topics.tsv"), &model).unwrap();
    let titles: Vec<String> = std::env::args().skip(1).collect();
    let titles = if titles.is_empty() {
        vec![
            "Rust async explained: futures, executors and pinning".to_string(),
            "Champions League: Bayern beat Arsenal in a late thriller".to_string(),
            "Claude Code agents: how to build your own".to_string(),
            "Home / X".to_string(),
        ]
    } else {
        titles
    };
    for title in titles {
        let title_vector = model.embed(&title);
        let mut ranked: Vec<_> = topics.all().iter().map(|t| (t, cosine(&title_vector, &model.embed(&t.path)))).collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        println!("\n{title}\n  guess: {:?}", topics.guess(&model, &title).map(|g| (g.topic.path.clone(), g.margin)));
        for (topic, sim) in ranked.iter().take(5) {
            println!("  {sim:.3} {}", topic.path);
        }
    }
}
