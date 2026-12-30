//! Exact merge of two ordered multisets. Memory excludes SQLite's own sort and retained output.
use crate::{
    engine::{Change, Finding, Report, Summary},
    sqlite::{self, Entry, Queries},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, Rows};

struct Cursor<'a> {
    rows: Rows<'a>,
    head: Option<Entry>,
    n: usize,
    max: usize,
    side: &'static str,
}

impl<'a> Cursor<'a> {
    fn new(rows: Rows<'a>, max: usize, side: &'static str) -> Result<Self> {
        let mut c = Self {
            rows,
            head: None,
            n: 0,
            max,
            side,
        };
        c.advance()?;
        Ok(c)
    }

    fn advance(&mut self) -> Result<()> {
        let Some(row) = self.rows.next().context(self.side)? else {
            self.head = None;
            return Ok(());
        };
        self.n += 1;
        let next = sqlite::entry(row, self.n, self.max).context(self.side)?;
        ensure!(
            self.head.as_ref().is_none_or(|prev| prev <= &next),
            "{} sorguda {}. satır sırasız. ORDER BY group_key COLLATE BINARY, row_id COLLATE BINARY, value gerekli",
            self.side,
            self.n
        );
        self.head = Some(next);
        Ok(())
    }

    fn consume(&mut self, k: &Entry, summary: &mut Summary) -> Result<u64> {
        let mut n = 0;
        while self.head.as_ref() == Some(k) {
            summary.observe(k.2);
            n += 1;
            self.advance()?;
        }
        Ok(n)
    }
}

fn smallest(a: &Cursor<'_>, b: &Cursor<'_>) -> Option<Entry> {
    match (&a.head, &b.head) {
        (Some(x), Some(y)) => Some(x.min(y).clone()),
        (x, y) => x.as_ref().or(y.as_ref()).cloned(),
    }
}

pub fn compare(db: &Connection, q: &Queries<'_>, show: bool, limit: usize) -> Result<Report> {
    let mut left = sqlite::statement(db, q.before)?;
    let mut right = sqlite::statement(db, q.after)?;
    let mut a = Cursor::new(left.query([])?, q.max_rows, "Önceki")?;
    let mut b = Cursor::new(right.query([])?, q.max_rows, "Yeni")?;
    let mut report = Report {
        schema_version: 1,
        keys_included: show,
        ..Default::default()
    };
    while let Some((group, _, _)) = smallest(&a, &b) {
        let mut before = Summary::default();
        let mut after = Summary::default();
        let mut changes = Vec::new();
        let mut changed_pairs = 0;
        while let Some(pair) = smallest(&a, &b) {
            if pair.0 != group {
                break;
            }
            let old = a.consume(&pair, &mut before)?;
            let new = b.consume(&pair, &mut after)?;
            if old != new {
                changed_pairs += 1;
                if changes.len() < limit {
                    changes.push(Change {
                        row_id: show.then_some(pair.1),
                        value: pair.2,
                        before: old,
                        after: new,
                    });
                }
            }
        }
        if changed_pairs == 0 {
            report.unchanged += 1;
            continue;
        }
        let status = if before == after {
            report.contribution_changed += 1;
            "contribution_changed"
        } else {
            report.summary_changed += 1;
            "summary_changed"
        };
        report.findings.push(Finding {
            group_key: show.then_some(group),
            status,
            before,
            after,
            changed_pairs,
            changes,
        });
    }
    Ok(report)
}
