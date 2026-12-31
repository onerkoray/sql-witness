//! Retrospective dependency queries over saved measurements only.
use super::{Context, ExitCode, Json, Path, PathBuf, Result, emit, ensure, json};
use rusqlite::OptionalExtension;
use std::collections::{BTreeMap, BTreeSet};

#[derive(clap::Args)]
pub(crate) struct Lineage {
    #[arg(long)]
    history: PathBuf,
    /// Son geçerli ölçüm için üst sınır (Unix ms, dahil)
    #[arg(long)]
    at_ms: i64,
    /// Bu zamandaki önceki ölçümle doğrudan bağımlılıkları karşılaştır
    #[arg(long, conflicts_with = "node")]
    compare_ms: Option<i64>,
    /// Tablo veya sorgu adı
    #[arg(long)]
    node: Option<String>,
    #[arg(long, requires = "node", value_enum)]
    direction: Option<Direction>,
}
#[derive(Clone, Copy, clap::ValueEnum)]
enum Direction {
    Upstream,
    Downstream,
    Both,
}

impl Lineage {
    pub(crate) fn run(&self, private: bool) -> Result<ExitCode> {
        if let Some(start) = self.compare_ms {
            ensure!(!private, "Gizli modda bağımlılıklar karşılaştırılamaz");
            emit(&compare(&self.history, start, self.at_ms)?)?;
            return Ok(ExitCode::SUCCESS);
        }
        let mut data = snapshot(&self.history, self.at_ms)?;
        if private {
            ensure!(self.node.is_none(), "Gizli modda düğüm seçilemez");
            data["queries"] = Json::Null;
            data["explanation"] = Json::Null;
            super::anomaly::explain(&mut data);
            data["changed_tables"] = Json::Null;
        }
        if let Some(name) = &self.node {
            focus(&mut data, name, self.direction.unwrap_or(Direction::Both))?;
        }
        emit(&data)?;
        Ok(ExitCode::SUCCESS)
    }
}

pub(super) fn snapshot(path: &Path, at: i64) -> Result<Json> {
    read(&super::analysis::reader(path)?, at)
}
fn read(db: &rusqlite::Connection, at: i64) -> Result<Json> {
    ensure!(at >= 0, "Zaman negatif olamaz");
    let encoded:String=db.query_row(
        "SELECT report FROM measurements WHERE time_ms<=?1 AND coalesce(json_extract(report,'$.wal_deferred'),0)=0 ORDER BY time_ms DESC,seq DESC LIMIT 1",
        [at],|r|r.get(0)).optional()?.context("Bu zamanda veya öncesinde saklanmış tam bir ölçüm yok")?;
    let report: Json = serde_json::from_str(&encoded)?;
    let mut out = json!({"at_ms":at});
    for key in [
        "time_ms",
        "generation",
        "source",
        "kind",
        "executed",
        "reused",
        "events",
        "transactions",
        "removed_queries",
        "changed_cells",
        "changed_tables",
        "anomaly",
    ] {
        out[key] = report[key].clone();
    }
    if let Some(queries) = report["queries"].as_array() {
        let mut result = Vec::new();
        for q in queries {
            let d = &q["delta"];
            result.push(json!({"name":q["name"],"inputs":q["inputs"],"sources":q["sources"],"status":q["status"],
              "delta":{"changed_cells":d["changed_cells"],"added":d["added"],"modified":d["modified"],"removed":d["removed"],"columns":d["columns"]}}));
        }
        out["queries"] = Json::Array(result);
    }
    super::anomaly::explain(&mut out);
    Ok(out)
}

#[derive(Default)]
struct Graph {
    nodes: BTreeSet<String>,
    edges: BTreeSet<(String, String)>,
}
fn graph(data: &Json) -> Result<Graph> {
    let mut g = Graph::default();
    for q in data["queries"]
        .as_array()
        .context("Karşılaştırma için iki ölçümde de sorgu adları gerekli")?
    {
        let name = q["name"].as_str().context("Sorgu adı eksik")?;
        g.nodes.insert(name.into());
        for input in q["inputs"].as_array().context("Girdi listesi eksik")? {
            let source = input.as_str().context("Girdi adı eksik")?;
            g.nodes.insert(source.into());
            g.edges.insert((source.into(), name.into()));
        }
    }
    Ok(g)
}
fn diff(before: &Json, after: &Json) -> Result<Json> {
    let a = graph(before)?;
    let b = graph(after)?;
    let changes = |x: &Graph, y: &Graph| {
        json!({
        "nodes":x.nodes.difference(&y.nodes).collect::<Vec<_>>(),
        "edges":x.edges.difference(&y.edges).collect::<Vec<_>>()})
    };
    Ok(json!({"added":changes(&b,&a),"removed":changes(&a,&b),
        "retained_edges":a.edges.intersection(&b.edges).count()}))
}
pub(super) fn compare(path: &Path, start: i64, end: i64) -> Result<Json> {
    ensure!(start < end, "İlk tarih ikinci tarihten önce olmalı");
    let mut db = super::analysis::reader(path)?;
    let tx = db.transaction()?;
    let before = read(&tx, start)?;
    let after = read(&tx, end)?;
    tx.commit()?;
    let delta = diff(&before, &after)?;
    Ok(json!({"before":before,"after":after,"changes":delta}))
}

fn focus(data: &mut Json, name: &str, direction: Direction) -> Result<()> {
    let queries = data["queries"]
        .as_array()
        .context("Bu ölçümde sorgu adları saklanmadı")?;
    let mut edges = Vec::new();
    let mut found = false;
    for q in queries {
        let target = q["name"].as_str().context("Sorgu adı eksik")?;
        found |= target == name;
        for value in q["inputs"].as_array().context("Girdi listesi eksik")? {
            let input = value.as_str().context("Girdi adı eksik")?;
            found |= input == name;
            edges.push((input, target));
        }
    }
    ensure!(found, "Düğüm bu ölçümde bulunamadı");
    // Traverse the two directions separately so siblings never become descendants.
    let mut keep = BTreeSet::<String>::new();
    for upstream in [true, false] {
        if matches!(
            (direction, upstream),
            (Direction::Upstream, false) | (Direction::Downstream, true)
        ) {
            continue;
        }
        let mut neighbors = BTreeMap::<&str, Vec<&str>>::new();
        for &(a, b) in &edges {
            let (from, to) = if upstream { (b, a) } else { (a, b) };
            neighbors.entry(from).or_default().push(to);
        }
        let mut selected = BTreeSet::from([name]);
        let mut stack = vec![name];
        while let Some(current) = stack.pop() {
            for &next in neighbors.get(current).into_iter().flatten() {
                if selected.insert(next) {
                    stack.push(next)
                }
            }
        }
        keep.extend(selected.into_iter().map(str::to_owned));
    }
    let mut filtered = queries.clone();
    filtered.retain(|q| q["name"].as_str().is_some_and(|n| keep.contains(n)));
    data["queries"] = Json::Array(filtered);
    data["selected_nodes"] = json!(keep);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rewiring_is_distinct_from_cell_changes() -> Result<()> {
        let a = json!({"queries":[{"name":"a","inputs":["t"]},{"name":"b","inputs":["a"]}]});
        let b = json!({"queries":[{"name":"a","inputs":["t"]},{"name":"b","inputs":["t"]},{"name":"c","inputs":["b"]}]});
        let d = diff(&a, &b)?;
        assert_eq!(d["removed"]["edges"], json!([["a", "b"]]));
        assert_eq!(d["added"]["nodes"], json!(["c"]));
        assert_eq!(d["retained_edges"], 1);
        assert!(diff(&a, &Json::Null).is_err());
        Ok(())
    }
    #[test]
    fn siblings_are_not_descendants() -> Result<()> {
        let mut d = json!({"queries":[{"name":"a","inputs":["t"]},{"name":"b","inputs":["t"]},{"name":"c","inputs":["a","b"]}]});
        assert!(focus(&mut d, "absent", Direction::Both).is_err());
        focus(&mut d, "a", Direction::Both)?;
        assert_eq!(d["selected_nodes"], json!(["a", "c", "t"]));
        assert_eq!(d["queries"].as_array().unwrap().len(), 2);
        Ok(())
    }
}
