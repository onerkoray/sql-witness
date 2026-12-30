//! Paired export from one database snapshot. A trailer catches truncated files.
use crate::engine::{Data, Key};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

fn key(v: &Value) -> Result<Key> {
    if let Some(i) = v.as_i64() {
        Ok(Key::Integer(i))
    } else if let Some(t) = v.as_str() {
        Ok(Key::Text(t.to_owned()))
    } else {
        bail!("Kimlik metin veya tamsayı olmalı")
    }
}

pub fn load(path: &Path, limit: usize) -> Result<(Data, Data)> {
    let mut file = BufReader::new(File::open(path)?);
    let mut counts = [0usize; 2];
    let mut data = [Data::default(), Data::default()];
    let mut ended = false;
    let mut line = String::new();
    let mut number = 0;
    loop {
        line.clear();
        let len = file.by_ref().take(1_048_577).read_line(&mut line)?;
        if len == 0 {
            break;
        }
        number += 1;
        ensure!(len <= 1_048_576, "Satır {number} 1 MiB sınırını aştı");
        if line.trim().is_empty() {
            continue;
        }
        ensure!(!ended, "Bitiş kaydından sonra veri var");
        let fields: Vec<Value> = serde_json::from_str(line.trim_start_matches('\u{feff}'))
            .with_context(|| format!("JSONL satırı {number} okunamadı"))?;
        let index = match fields.first().and_then(Value::as_str) {
            Some("before") => 0,
            Some("after") => 1,
            Some("end") => {
                ensure!(
                    fields.len() == 3
                        && fields[1].as_u64() == Some(counts[0] as u64)
                        && fields[2].as_u64() == Some(counts[1] as u64),
                    "Kayıt sayıları uyuşmuyor"
                );
                ended = true;
                continue;
            }
            _ => bail!("Satır {number} için kayıt türü geçersiz"),
        };
        counts[index] += 1;
        ensure!(counts[index] <= limit, "Taraf başına satır sınırı aşıldı");
        ensure!(fields.len() == 4, "Satır {number} dört alan içermeli");
        data[index].push(
            key(&fields[1])?,
            key(&fields[2])?,
            fields[3].as_i64().context("Değer tamsayı olmalı")?,
        );
    }
    ensure!(ended, "Dosya eksik. Sayıları içeren end satırı yok");
    let [a, b] = data;
    Ok((a, b))
}
