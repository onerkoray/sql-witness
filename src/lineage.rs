//! Column origins are engine metadata. Row effects are observations on a private copy.
use super::{Id, Key, Pair, Query, Source, Table, trial};
use crate::{Args, sqlite};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};
#[path = "causal.rs"]
mod causal;
#[path = "screen.rs"]
mod screen;

#[derive(clap::Args)]
pub(crate) struct Selection {
    /// Raporun veri kökeni bölümünü üret
    #[arg(long)]
    pub lineage: bool,
    /// Tek sonuç sütununa odaklan
    #[arg(long, requires = "lineage")]
    pub(crate) column: Option<String>,
    /// Aynı satırda birlikte açıklanacak ek sütun. En çok 7 kez kullanılabilir
    #[arg(long, requires = "explain")]
    pub(crate) also_column: Vec<String>,
    /// Sonuç anahtarını JSON dizisi olarak seç. Örnek [101]
    #[arg(long, requires = "lineage")]
    pub(crate) focus: Option<String>,
    /// Karşılaştırmayı ve deneyleri yalnız --focus anahtarıyla sınırla
    #[arg(long, requires = "focus")]
    pub(crate) focus_only: bool,
    /// Seçilen her kayıt için tüm sonuç anahtarlarında hücre etkilerini çıkar
    #[arg(long, requires = "lineage", conflicts_with = "focus_only")]
    pub(crate) all_effects: bool,
    /// Kaynak kaydını doğrudan birincil anahtarıyla seç. Örnek entries=[5]
    #[arg(long, requires = "all_effects", conflicts_with = "focus")]
    pub(crate) source: Option<String>,
    /// Odak hücresinde farkı kapatan veya açığa çıkaran en küçük kayıt kümelerini ara
    #[arg(long,requires_all=["lineage","focus","column"])]
    pub(crate) explain: bool,
    /// Açıklama için en çok kaç boş olmayan alt küme incelensin (varsayılan 255)
    #[arg(long,requires="explain",value_parser=clap::value_parser!(u32).range(1..=65535))]
    pub(crate) explain_budget: Option<u32>,
    /// Grup deneylerinden önce toplanacak kaynak adayı sayısı (SQLite tek tamsayı anahtarıyla 1–4194304, diğerlerinde 1–262144)
    #[arg(long,requires="explain",value_parser=clap::value_parser!(u32).range(1..=4194304))]
    candidate_pool: Option<u32>,
    /// Kaynak grubu deneylerinin üst sınırı (varsayılan 127)
    #[arg(long,requires="candidate_pool",value_parser=clap::value_parser!(u32).range(3..=4095))]
    screen_budget: Option<u32>,
    /// Aynı anlık görüntüde paralel analiz işçisi sayısı (1–4, varsayılan 1)
    #[arg(long,requires="explain",value_parser=clap::value_parser!(u32).range(1..=4))]
    scan_workers: Option<u32>,
    /// Eksik taramada yaklaşık Shapley için bağımsız sıralama sayısı (30–100000)
    #[arg(long,requires="explain",value_parser=clap::value_parser!(u32).range(30..=100000))]
    shapley_samples: Option<u32>,
    /// Tekrarlanabilir örnekleme için başlangıç değeri
    #[arg(long, requires = "shapley_samples")]
    shapley_seed: Option<u64>,
    /// Her katkının mutlak üst sınırı. Verilirse Hoeffding aralığı kullanılır
    #[arg(long,requires="shapley_samples",value_parser=clap::value_parser!(u64).range(1..))]
    shapley_bound: Option<u64>,
}
impl Selection {
    pub(crate) fn workers(&self) -> usize {
        self.scan_workers.unwrap_or(1) as usize
    }
    pub(crate) fn pool(&self, trace: u32) -> Result<usize> {
        let cap = self.candidate_pool.unwrap_or(trace);
        ensure!(
            cap >= trace,
            "--candidate-pool en az --trace-rows kadar olmalı"
        );
        Ok(cap as usize)
    }
    pub(crate) fn targets(&self) -> Vec<&str> {
        self.column
            .iter()
            .chain(&self.also_column)
            .map(String::as_str)
            .collect()
    }
    fn selected(&self, name: &str) -> bool {
        self.column.as_deref().is_none_or(|c| c == name)
            || self.also_column.iter().any(|c| c == name)
    }
    pub(crate) fn id(&self) -> Result<Option<Id>> {
        self.focus.as_deref().map(Self::parse_id).transpose()
    }
    pub(crate) fn source_id(&self) -> Result<Option<(&str, Id)>> {
        self.source
            .as_deref()
            .map(|s| {
                let (table, id) = s
                    .split_once('=')
                    .context("--source tablo=[anahtar] olmalı")?;
                Ok((table, Self::parse_id(id)?))
            })
            .transpose()
    }
    pub(super) fn parse_id(raw: &str) -> Result<Id> {
        let fields: Vec<Json> = serde_json::from_str(raw).context("Anahtar JSON dizisi olmalı")?;
        fields
            .into_iter()
            .map(|v| match v {
                Json::String(t) => Ok(Key::Text(t)),
                _ => Ok(Key::Integer(
                    v.as_i64()
                        .context("Odak anahtarı tamsayı veya metin olmalı")?,
                )),
            })
            .collect()
    }
}
#[derive(Default, Serialize)]
pub(crate) struct Plan {
    pub origins: BTreeMap<String, Option<Origin>>,
    pub formula: Option<crate::expressions::Formula>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) reads: BTreeMap<String, BTreeSet<String>>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) functions: BTreeSet<String>,
}
#[derive(Serialize, Clone, PartialEq)]
pub(crate) struct Origin {
    pub schema: String,
    pub table: String,
    pub column: String,
}
pub(super) fn plan(db: &mut Connection, sql: &str) -> Result<Plan> {
    let reads = sqlite::Reads::default();
    sqlite::watch_reads(db, true, Some(reads.clone()))?;
    let stmt = db.prepare(sql)?;
    let formula =
        crate::expressions::parse(sql, stmt.column_names().map(str::to_owned).collect(), false);
    let unresolved_union = formula.is_none() && crate::expressions::possible_union(sql);
    let origins = stmt
        .columns_with_metadata()
        .map(|c| {
            let origin = c
                .table_name()
                .zip(c.origin_name())
                .map(|(table, col)| Origin {
                    schema: c.database_name().unwrap_or("main").to_owned(),
                    table: table.to_owned(),
                    column: col.to_owned(),
                });
            // SQLite can report only one arm of a compound projection.
            let compound = unresolved_union
                || formula.as_ref().is_some_and(|f| {
                    f.has_union
                        && f.outputs
                            .get(c.name())
                            .is_none_or(|paths| paths.iter().any(|p| p.combined))
                });
            (c.name().to_owned(), origin.filter(|_| !compound))
        })
        .collect();
    let info = reads
        .lock()
        .map_err(|_| anyhow::anyhow!("Kaynak okuması başarısız"))?;
    Ok(Plan {
        formula,
        origins,
        reads: info.columns.clone(),
        functions: info.functions.clone(),
    })
}

#[derive(Serialize)]
struct Observation {
    present: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    display: Option<String>,
}
#[derive(Serialize)]
struct CellChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    delta: Option<String>,
    row: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    column: String,
    before: Observation,
    after: Observation,
}

#[derive(Serialize)]
struct RecordEffect {
    source: usize,
    action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replacement: Option<String>,
    valid: bool,
    changes: [Vec<CellChange>; 2],
}
fn value<'a>(t: &'a Table, id: &Id, column: &str) -> Option<&'a Json> {
    t.rows.get(id)?.get(column)
}
fn observation(v: Option<&Json>, show: bool) -> Observation {
    Observation {
        present: v.is_some(),
        display: v.filter(|_| show).map(Json::to_string),
    }
}
#[derive(Serialize)]
struct Effect {
    sources: Vec<usize>,
    result: Observation,
    #[serde(skip)]
    mask: u32,
}
#[derive(Serialize)]
struct Cell {
    #[serde(skip)]
    id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    column: String,
    baseline: [Observation; 2],
    effects: [Vec<Effect>; 2],
}
#[derive(Serialize)]
pub(crate) struct Discovery {
    selects: usize,
    unions: usize,
    intersects: usize,
    excepts: usize,
    subqueries: usize,
    windows: usize,
    recursive_ctes: usize,
    grouped_windows: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    partition_filter: Option<&'static str>,
    matched: usize,
    sources: Vec<usize>,
    #[serde(skip)]
    ids: BTreeSet<(String, Id)>,
}
impl Discovery {
    pub(crate) fn new(shape: &crate::focus::Shape, groups: &[Vec<Source>]) -> Self {
        let ids = groups
            .iter()
            .flatten()
            .map(|r| (r.name.clone(), r.id.clone()))
            .collect::<BTreeSet<_>>();
        Self::from_matches(shape, ids.len(), ids)
    }
    pub(super) fn from_matches(
        shape: &crate::focus::Shape,
        matched: usize,
        ids: BTreeSet<(String, Id)>,
    ) -> Self {
        let [selects, unions, windows, recursive_ctes, grouped_windows] = shape.stats();
        let [intersects, excepts, subqueries] = shape.extra_stats();
        Self {
            selects,
            unions,
            intersects,
            excepts,
            subqueries,
            windows,
            recursive_ctes,
            grouped_windows,
            partition_filter: shape.partition_filter,
            matched,
            sources: Vec::new(),
            ids,
        }
    }
}
#[derive(Serialize)]
pub(crate) struct Lineage {
    #[serde(skip_serializing_if = "Option::is_none")]
    screening: Option<screen::Report>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scan_workers: Option<usize>,
    #[serde(skip)]
    screen_budget: usize,
    #[serde(skip)]
    sampling: Option<causal::Sampling>,
    #[serde(skip)]
    studies: Vec<causal::Study>,
    #[serde(skip_serializing_if = "Option::is_none")]
    explanation: Option<causal::Explanation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    record_effects: Option<Vec<RecordEffect>>,
    #[serde(skip)]
    effect_count: usize,
    #[serde(skip)]
    requested: Option<Id>,
    method: &'static str,
    changed_origins: Vec<String>,
    changed_paths: Vec<String>,
    changed_effects: Vec<usize>,
    queries: [Plan; 2],
    cells: Vec<Cell>,
    truncated: bool,
    pub(crate) sampled: bool,
    pub(crate) prioritized: usize,
    pub(crate) candidate_truncated: bool,
    pub(crate) discovery: [Option<Discovery>; 2],
    focused: bool,
    pub(crate) focus_only: bool,
    depth: u32,
    tested: usize,
    rejected: usize,
    sources: Vec<Json>,
    #[serde(skip)]
    show: bool,
}
impl Lineage {
    pub(crate) fn new(
        plans: [Plan; 2],
        base: [&Table; 2],
        keys: &[String],
        cfg: &Selection,
        args: &Args,
    ) -> Result<Self> {
        let show = args.show_keys;
        let focus = cfg.id()?;
        ensure!(
            focus.as_ref().is_none_or(|id| id.len() == keys.len()),
            "Odak anahtarının alan sayısı uyuşmuyor"
        );
        ensure!(
            cfg.column.as_ref().is_none_or(|c| !keys.contains(c)),
            "Anahtar dışındaki bir sonuç alanı seçin"
        );
        let missing = focus
            .as_ref()
            .is_some_and(|id| base.iter().all(|t| !t.rows.contains_key(id)));
        ensure!(
            !missing || (cfg.all_effects && cfg.column.is_some()),
            "Sonuçlarda olmayan anahtar için --all-effects ve --column gerekli"
        );
        let targets = cfg.targets();
        ensure!(
            targets.len() <= 8,
            "Birlikte en fazla sekiz sütun incelenebilir"
        );
        ensure!(
            targets.iter().collect::<BTreeSet<_>>().len() == targets.len(),
            "Aynı sütun iki kez seçilemez"
        );
        if !cfg.also_column.is_empty() {
            ensure!(
                !missing && targets.len() <= args.limit,
                "Ortak açıklama için mevcut bir anahtar ve tüm hedeflere yetecek --limit gerekli"
            );
            for &name in &targets {
                ensure!(
                    !keys.iter().any(|k| k == name)
                        && base.iter().all(|t| t.columns.iter().any(|c| c == name)),
                    "Ortak hedef her iki sorguda bulunan anahtar dışı bir sütun olmalı: {name}"
                );
            }
        }
        if let Some(c) = &cfg.column {
            ensure!(
                base.iter().any(|t| t.columns.contains(c)),
                "Odak sütunu sonuçlarda yok"
            );
        }
        let mut cells = Vec::new();
        let mut truncated = false;
        let limit = args.limit.min(100);
        if missing && limit > 0 {
            let id = focus.as_ref().unwrap();
            let col = cfg.column.as_ref().unwrap();
            cells.push(Cell {
                id: id.clone(),
                key: show.then(|| json!(id).to_string()),
                column: col.clone(),
                baseline: base.map(|_| observation(None, show)),
                effects: Default::default(),
            });
        }
        let ids = base[0].rows.keys().chain(
            base[1]
                .rows
                .keys()
                .filter(|id| !base[0].rows.contains_key(*id)),
        );
        'outer: for id in ids {
            if focus.as_ref().is_some_and(|k| k != id) {
                continue;
            }
            let fields = base
                .iter()
                .filter_map(|t| t.rows.get(id))
                .flat_map(|r| r.keys())
                .collect::<BTreeSet<_>>();
            for col in fields {
                if !cfg.selected(col) {
                    continue;
                }
                if cells.len() == limit {
                    truncated = true;
                    break 'outer;
                }
                cells.push(Cell {
                    id: id.clone(),
                    key: show.then(|| json!(id).to_string()),
                    column: col.clone(),
                    baseline: base.map(|t| observation(value(t, id, col), show)),
                    effects: Default::default(),
                });
            }
        }
        if cfg.column.is_some() && limit > 0 && base.iter().any(|t| !t.rows.is_empty()) {
            ensure!(
                !cells.is_empty(),
                "Hücre bulunamadı. Anahtar dışındaki bir sonuç alanı seçin"
            );
        }
        if !cfg.also_column.is_empty() {
            ensure!(
                cells.len() == targets.len(),
                "Ortak açıklamada hedef hücre eksik"
            );
            cells.sort_by_key(|c| targets.iter().position(|&name| name == c.column));
        }
        let changed_origins = plans[0]
            .origins
            .iter()
            .filter_map(|(col, x)| {
                if !cfg.selected(col) {
                    return None;
                }
                let (a, b) = (x.as_ref()?, plans[1].origins.get(col)?.as_ref()?);
                (a != b).then(|| col.clone())
            })
            .collect();
        // Syntactic changes are explanatory only. They do not affect CI policy.
        let mut changed_paths = Vec::new();
        if let (Some(a), Some(b)) = (&plans[0].formula, &plans[1].formula) {
            for (col, paths) in &a.outputs {
                if cfg.selected(col) && b.outputs.get(col).is_some_and(|other| other != paths) {
                    changed_paths.push(col.clone());
                }
            }
        }
        Ok(Self {
            studies: if cfg.explain {
                ensure!(
                    !cells.is_empty(),
                    "--explain için odak hücresi ve pozitif --limit gerekli"
                );
                cells
                    .iter()
                    .map(|cell| {
                        causal::Study::new(
                            cell,
                            base,
                            cfg.explain_budget.unwrap_or(255) as usize,
                            show,
                        )
                    })
                    .collect()
            } else {
                vec![]
            },
            explanation: None,
            screening: None,
            scan_workers: cfg.explain.then(|| cfg.workers()),
            screen_budget: cfg.screen_budget.unwrap_or(127) as usize,
            sampling: cfg
                .shapley_samples
                .filter(|_| show)
                .map(|samples| causal::Sampling {
                    samples,
                    seed: cfg.shapley_seed.unwrap_or(42),
                    bound: cfg.shapley_bound,
                }),
            record_effects: cfg.all_effects.then(Vec::new),
            effect_count: 0,
            requested: focus.clone(),
            changed_paths,
            changed_origins,
            changed_effects: vec![],
            method: "metadata",
            queries: plans,
            cells,
            truncated,
            sampled: false,
            prioritized: 0,
            candidate_truncated: false,
            discovery: [None, None],
            focused: focus.is_some(),
            focus_only: cfg.focus_only,
            depth: 0,
            tested: 0,
            rejected: 0,
            sources: vec![],
            show,
        })
    }

    pub(crate) fn target(&self, cfg: &Selection) -> Option<&Id> {
        cfg.focus.as_ref()?;
        if cfg.all_effects {
            return self.requested.as_ref();
        }
        Some(&self.cells.first()?.id)
    }

    // Full-result single-record experiments are independent of the bounded
    // forward view. Account for new keys and for NULL versus a missing cell.
    pub(crate) fn impact(
        &mut self,
        source: usize,
        edit: Option<(&str, i64)>,
        base: [&Table; 2],
        new: Option<[&Table; 2]>,
    ) -> Result<()> {
        let Some(log) = &mut self.record_effects else {
            return Ok(());
        };
        let mut changes: [Vec<CellChange>; 2] = Default::default();
        if let Some(pair) = new {
            for side in 0..2 {
                let (a, b) = (base[side], pair[side]);
                ensure!(a.columns == b.columns, "Deneyde sonuç şeması değişti");
                let ids = a
                    .rows
                    .keys()
                    .chain(b.rows.keys().filter(|k| !a.rows.contains_key(*k)));
                for (row, id) in ids.enumerate() {
                    let (before, after) = (a.rows.get(id), b.rows.get(id));
                    if before == after {
                        continue;
                    }
                    for col in before.or(after).unwrap().keys() {
                        let old = before.and_then(|r| r.get(col));
                        let next = after.and_then(|r| r.get(col));
                        if old == next {
                            continue;
                        }
                        self.effect_count += 1;
                        ensure!(
                            self.effect_count <= 250_000,
                            "Hücre etkisi bütçesi aşıldı (250000). --trace-rows değerini azaltın"
                        );
                        changes[side].push(CellChange {
                            delta: if self.show {
                                causal::delta(old, next)
                            } else {
                                None
                            },
                            row: row + 1,
                            key: self.show.then(|| json!(id).to_string()),
                            column: col.clone(),
                            before: observation(old, self.show),
                            after: observation(next, self.show),
                        });
                    }
                }
            }
        }
        log.push(RecordEffect {
            source,
            action: if edit.is_some() {
                "update"
            } else if self.method == "exclusion" {
                "exclude"
            } else {
                "delete"
            },
            field: edit.map(|(f, _)| f.to_owned()),
            replacement: edit.filter(|_| self.show).map(|(_, v)| v.to_string()),
            valid: new.is_some(),
            changes,
        });
        Ok(())
    }
    // Prefer tables that supply the chosen value over join-only tables.
    // Keep the original relation list untouched for byte-accurate PG rewrites.
    pub(crate) fn inputs<'a>(
        &self,
        shape: &'a crate::focus::Shape,
        side: usize,
        cfg: &Selection,
    ) -> Vec<&'a crate::focus::Input> {
        let mut inputs = shape.inputs.iter().collect::<Vec<_>>();
        let targets = cfg.targets();
        if !targets.is_empty() {
            let plan = &self.queries[side];
            inputs.sort_by_key(|input| {
                !targets.iter().any(|&col| {
                    let paths = plan.formula.as_ref().and_then(|f| f.outputs.get(col));
                    let origin = plan.origins.get(col).and_then(Option::as_ref);
                    let supplied = paths.is_some_and(|ps| {
                        ps.iter().any(|p| {
                            p.role.is_none()
                                && p.input
                                    .strip_prefix(&input.relation)
                                    .is_some_and(|tail| tail.starts_with('.'))
                        })
                    });
                    supplied || origin.is_some_and(|o| o.table == input.table)
                })
            });
        }
        inputs
    }
    pub(crate) fn attach(
        &mut self,
        rows: &[Source],
        sampled: bool,
        depth: u32,
        prioritized: usize,
        pg: bool,
    ) -> Result<()> {
        for study in &mut self.studies {
            study.start(rows.len())?
        }
        for plan in self.discovery.iter_mut().flatten() {
            plan.sources = rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    plan.ids
                        .contains(&(row.name.clone(), row.id.clone()))
                        .then_some(i)
                })
                .collect();
            plan.ids.clear();
        }
        self.sources = rows
            .iter()
            .map(|s| {
                let mut source = s.describe(self.show);
                if self.show {
                    source["display_id"] = json!(json!(s.id).to_string())
                }
                source
            })
            .collect();
        self.method = if pg { "exclusion" } else { "deletion" };
        self.prioritized = prioritized;
        self.sampled = sampled;
        self.depth = depth.min(rows.len() as u32);
        Ok(())
    }
    // Reuse ordinary depth-limited trials. A separate cardinality-ordered
    // prefix is available to the explanation, even beyond the usual depth.
    pub(crate) fn masks(&self) -> Vec<u32> {
        let n = self.sources.len();
        let budget = self.studies.first().map_or(0, |s| s.budget);
        let mut masks = vec![];
        for size in 1..=n as u32 {
            if size > self.depth && masks.len() >= budget {
                break;
            }
            for mask in 1u32..(1 << n) {
                if mask.count_ones() == size {
                    if size > self.depth && masks.len() >= budget {
                        break;
                    }
                    masks.push(mask);
                }
            }
        }
        masks
    }
    pub(crate) fn replay_mask(&self) -> Option<u32> {
        self.studies.first().and_then(causal::Study::replay_mask)
    }
    pub(crate) fn verify_explanation(&mut self, changed: [&Table; 2]) -> Result<()> {
        ensure!(!self.studies.is_empty(), "Açıklama bulunamadı");
        for (study, cell) in self.studies.iter_mut().zip(&self.cells) {
            study.verify(cell, changed)?;
        }
        Ok(())
    }
    pub(crate) fn record(&mut self, mask: u32, base: [&Table; 2], changed: Option<[&Table; 2]>) {
        causal::record_all(&mut self.studies, &self.cells, mask, changed);
        if mask.count_ones() > self.depth {
            return;
        }
        let Some(pair) = changed else {
            self.rejected += 1;
            return;
        };
        self.tested += 1;
        for cell in &mut self.cells {
            for side in 0..2 {
                let new = value(pair[side], &cell.id, &cell.column);
                if new == value(base[side], &cell.id, &cell.column) {
                    continue;
                }
                // Smaller valid deletion sets were visited first. Keep inclusion-minimal explanations.
                if cell.effects[side].iter().any(|e| e.mask & mask == e.mask) {
                    continue;
                }
                cell.effects[side].push(Effect {
                    mask,
                    result: observation(new, self.show),
                    sources: (0..self.sources.len())
                        .filter(|i| mask & (1 << i) != 0)
                        .collect(),
                });
            }
        }
    }
    pub(super) fn joint(
        &mut self,
        workers: &mut [&mut Connection],
        q: &Query,
        rows: &[Source],
        base: &Pair,
    ) -> Result<()> {
        if self.cells.is_empty() {
            return Ok(());
        }
        let focus = self.requested.clone();
        let batch = if workers.len() == 1 {
            1
        } else {
            workers.len() * 8
        };
        let mut run = |masks: &[u32]| {
            super::parallel::ordered(workers, masks, |db, &mask| {
                let choices = (0..rows.len())
                    .map(|i| usize::from(mask & (1 << i) == 0))
                    .collect::<Vec<_>>();
                Ok(trial(db, q, rows, &choices, false)?.map(|(_, mut pair)| {
                    // Retain only the selected result key between workers and the reducer.
                    if let Some(id) = &focus {
                        for t in &mut pair {
                            t.rows.retain(|k, _| k == id);
                        }
                    }
                    pair
                }))
            })
        };
        let masks = self
            .masks()
            .into_iter()
            .filter(|m| m.count_ones() > 1)
            .collect::<Vec<_>>();
        for group in masks.chunks(batch) {
            for (&mask, result) in group.iter().zip(run(group)?) {
                self.record(mask, base.each_ref(), result.as_ref().map(|p| p.each_ref()));
            }
        }
        if let Some(mask) = self.replay_mask() {
            let pair = run(&[mask])?
                .remove(0)
                .context("Açıklama yeniden sınandığında kısıt ihlali oluştu")?;
            self.verify_explanation(pair.each_ref())?;
        }
        self.sample(run)
    }
    pub(crate) fn compare_effects(&mut self) {
        self.explanation = causal::finish_all(std::mem::take(&mut self.studies));
        for (i, c) in self.cells.iter().enumerate() {
            if c.baseline.iter().all(|v| v.present)
                && c.effects[0]
                    .iter()
                    .map(|e| e.mask)
                    .ne(c.effects[1].iter().map(|e| e.mask))
            {
                self.changed_effects.push(i);
            }
        }
    }
    pub(super) fn changes(&self) -> usize {
        self.changed_origins.len() + self.changed_effects.len()
    }
    pub(super) fn counts(&self, out: &mut Json) {
        if let Some(n) = self.scan_workers {
            out["scan_workers"] = json!(n);
        }
        if let Some(r) = &self.screening {
            out["screening"] = json!(r);
        }
        if let Some(e) = &self.explanation {
            out["attribution"] = json!(e.attribution);
            out["explanation_status"] = json!(e.status);
            out["explanation_targets"] = json!(self.cells.len());
            out["minimum_size"] = json!(e.minimum_size);
            out["minimum_count"] = json!(e.minimum_count);
            out["explanation_examined"] = json!(e.examined);
            out["explanation_rejected"] = json!(e.rejected);
            out["explanation_exhaustive"] = json!(e.exhaustive);
        }
        out["lineage_selected"] = json!(self.sources.len());
        out["lineage_sampled"] = json!(self.sampled);
        out["candidate_truncated"] = json!(self.candidate_truncated);
        out["lineage_prioritized"] = json!(self.prioritized);
        out["lineage_tested"] = json!(self.tested);
        out["lineage_rejected"] = json!(self.rejected);
        if self.method == "exclusion" {
            out["selected"] = json!(self.sources.len());
            out["sampled"] = json!(self.sampled);
            out["tested"] = json!(self.tested);
            out["status"] = json!("exclusion");
            let mut affected = BTreeSet::new();
            for c in &self.cells {
                for e in c.effects.iter().flatten() {
                    if e.sources.len() == 1 {
                        affected.insert(e.sources[0]);
                    }
                }
            }
            out["affected_sources"] = json!(affected.len());
        }
        if let Some(log) = &self.record_effects {
            out["record_trials"] = json!(log.len());
            out["record_rejected"] = json!(log.iter().filter(|e| !e.valid).count());
            out["affected_cells"] = json!(self.effect_count);
            out["affected_sources"] = json!(
                log.iter()
                    .filter(|e| e.changes.iter().any(|c| !c.is_empty()))
                    .map(|e| e.source)
                    .collect::<BTreeSet<_>>()
                    .len()
            );
        }
    }
    pub(super) fn incomplete(&self) -> bool {
        self.sampled
            || self.explanation.as_ref().is_some_and(|e| !e.exhaustive)
            || self.truncated
            || self.cells.is_empty()
            || self.cells.iter().any(|c| {
                c.baseline.iter().any(|v| !v.present)
                    || ((self.method == "metadata" || self.tested == 0)
                        && self
                            .queries
                            .iter()
                            .any(|q| q.origins.get(&c.column).is_none_or(Option::is_none)))
            })
    }
    pub(super) fn html(&self) -> Result<String> {
        let data = serde_json::to_string(self)?
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
            .replace('&', "\\u0026");
        Ok(include_str!("lineage.html").replace("__LINEAGE_DATA__", &data))
    }
}
