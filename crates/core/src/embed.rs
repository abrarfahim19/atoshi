//! Model2Vec static embeddings (e.g. potion-base-8M): a WordPiece tokenizer
//! and a lookup table, averaged. No neural network runs at decision time.
//! Rows are kept as 8-bit integers with one scale per row, so the whole table
//! costs about 8 MB of memory.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::Value;

pub struct StaticModel {
    vocab: HashMap<String, u32>,
    unknown: Option<u32>,
    dim: usize,
    rows: Vec<i8>,
    scales: Vec<f32>,
    normalize: bool,
}

impl StaticModel {
    /// Loads `model.safetensors`, `tokenizer.json` and `config.json` from `dir`.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let read_json = |name: &str| -> Result<Value, String> {
            let text = std::fs::read_to_string(dir.join(name)).map_err(|e| format!("{name}: {e}"))?;
            serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))
        };
        let tokenizer = read_json("tokenizer.json")?;
        let config = read_json("config.json")?;
        let vocab: HashMap<String, u32> = tokenizer["model"]["vocab"]
            .as_object()
            .ok_or("tokenizer.json: no WordPiece vocab")?
            .iter()
            .filter_map(|(token, id)| Some((token.clone(), u32::try_from(id.as_u64()?).ok()?)))
            .collect();
        let unknown = tokenizer["model"]["unk_token"].as_str().and_then(|token| vocab.get(token).copied());
        let normalize = config["normalize"].as_bool().unwrap_or(true);
        let (dim, rows, scales) = read_embeddings(&dir.join("model.safetensors"))?;
        if let Some(&max_id) = vocab.values().max()
            && (max_id as usize) >= scales.len()
        {
            return Err(format!(
                "tokenizer.json vocab id {max_id} exceeds embeddings row count {}",
                scales.len()
            ));
        }
        Ok(Self { vocab, unknown, dim, rows, scales, normalize })
    }

    pub fn dim(&self) -> usize {
        self.dim
    }

    /// The mean of the text's token rows, unit length when the model normalizes.
    pub fn embed(&self, text: &str) -> Vec<f32> {
        let mut sum = vec![0.0f32; self.dim];
        let mut used = 0usize;
        for id in self.tokenize(text) {
            let row = id as usize;
            let Some(&scale) = self.scales.get(row) else { continue };
            let Some(start) = row.checked_mul(self.dim) else { continue };
            let Some(values) = self.rows.get(start..start + self.dim) else { continue };
            for (total, &value) in sum.iter_mut().zip(values) {
                *total += f32::from(value) * scale;
            }
            used += 1;
        }
        if used > 0 {
            let count = used as f32;
            sum.iter_mut().for_each(|value| *value /= count);
        }
        if self.normalize {
            let norm = sum.iter().map(|v| v * v).sum::<f32>().sqrt();
            if norm > 0.0 {
                sum.iter_mut().for_each(|value| *value /= norm);
            }
        }
        sum
    }

    /// BERT-style: lowercase, split on whitespace and punctuation, then greedy
    /// WordPiece. Unknown tokens are dropped, as Model2Vec does.
    fn tokenize(&self, text: &str) -> Vec<u32> {
        let mut ids = Vec::new();
        for word in pre_tokenize(&text.to_lowercase()) {
            self.word_piece(&word, &mut ids);
        }
        ids.retain(|id| Some(*id) != self.unknown);
        ids
    }

    fn word_piece(&self, word: &str, ids: &mut Vec<u32>) {
        let chars: Vec<char> = word.chars().collect();
        if chars.len() > 100 {
            return;
        }
        let mut pieces = Vec::new();
        let mut start = 0;
        while start < chars.len() {
            let mut end = chars.len();
            let mut found = None;
            while start < end {
                let piece: String = chars[start..end].iter().collect();
                let piece = if start > 0 { format!("##{piece}") } else { piece };
                if let Some(&id) = self.vocab.get(&piece) {
                    found = Some(id);
                    break;
                }
                end -= 1;
            }
            match found {
                Some(id) => {
                    pieces.push(id);
                    start = end;
                }
                // BERT turns a word it cannot split into one unknown token; we drop it.
                None => return,
            }
        }
        ids.extend(pieces);
    }
}

fn pre_tokenize(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if c.is_whitespace() || c.is_control() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else if is_split_char(c) {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            words.push(c.to_string());
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Punctuation, symbols and CJK ideographs become tokens of their own.
fn is_split_char(c: char) -> bool {
    c.is_ascii_punctuation() || (!c.is_alphanumeric() && !c.is_ascii()) || matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF)
}

const MAX_SAFETENSORS_HEADER: usize = 16 * 1024 * 1024;

/// Reads the `embeddings` tensor row by row and quantizes each row to i8.
fn read_embeddings(path: &Path) -> Result<(usize, Vec<i8>, Vec<f32>), String> {
    let error = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = BufReader::new(File::open(path).map_err(error)?);
    let mut length = [0u8; 8];
    file.read_exact(&mut length).map_err(error)?;
    let hdr_size = usize::try_from(u64::from_le_bytes(length))
        .ok()
        .filter(|&n| n <= MAX_SAFETENSORS_HEADER)
        .ok_or("safetensors header exceeds 16 MiB limit")?;
    let mut header = vec![0u8; hdr_size];
    file.read_exact(&mut header).map_err(error)?;
    let header: Value = serde_json::from_slice(&header).map_err(|e| format!("safetensors header: {e}"))?;
    let tensor = &header["embeddings"];
    if tensor["dtype"] != "F32" {
        return Err(format!("embeddings must be F32, found {}", tensor["dtype"]));
    }
    let shape: Vec<usize> = tensor["shape"].as_array().into_iter().flatten().filter_map(|n| n.as_u64()).map(|n| n as usize).collect();
    let [count, dim] = shape[..] else { return Err("embeddings must be 2-D".into()) };
    if dim == 0 {
        return Err("embeddings dimension must be non-zero".into());
    }
    let total_elems = count.checked_mul(dim).ok_or("embeddings shape overflow")?;
    let offset = tensor["data_offsets"][0].as_u64().ok_or("embeddings: no data_offsets")?;
    file.seek(SeekFrom::Start(8 + header_len(&length) + offset)).map_err(error)?;

    let mut rows = Vec::with_capacity(total_elems);
    let mut scales = Vec::with_capacity(count);
    let mut bytes = vec![0u8; dim * 4];
    let mut row = vec![0f32; dim];
    for _ in 0..count {
        file.read_exact(&mut bytes).map_err(error)?;
        for (value, chunk) in row.iter_mut().zip(bytes.chunks_exact(4)) {
            *value = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        let max = row.iter().fold(0.0f32, |max, v| max.max(v.abs()));
        let scale = if max > 0.0 { max / 127.0 } else { 1.0 };
        rows.extend(row.iter().map(|v| (v / scale).round() as i8));
        scales.push(scale);
    }
    Ok((dim, rows, scales))
}

fn header_len(length: &[u8; 8]) -> u64 {
    u64::from_le_bytes(*length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_tokenizing_splits_punctuation_and_symbols() {
        assert_eq!(pre_tokenize("rust's async, explained!"), ["rust", "'", "s", "async", ",", "explained", "!"]);
        assert_eq!(pre_tokenize("◐ grill"), ["◐", "grill"]);
    }

    #[test]
    fn out_of_bounds_vocab_ids_do_not_panic_in_embed() {
        let mut vocab = HashMap::new();
        vocab.insert("valid".to_string(), 0);
        vocab.insert("oob".to_string(), 99);
        let model = StaticModel {
            vocab,
            unknown: None,
            dim: 2,
            rows: vec![127, 0],
            scales: vec![1.0 / 127.0],
            normalize: true,
        };
        let vec = model.embed("valid oob");
        assert_eq!(vec, vec![1.0, 0.0]);
    }
}
