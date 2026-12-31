//! pgoutput v1. Peek first, acknowledge only after atomic local persistence.
use super::{
    Context, Cursor, Deserialize, Options, Result, Serialize, Set, State, Transaction, ensure, hash,
};
use postgres::{Client, fallible_iterator::FallibleIterator};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize)]
pub(super) struct Offset {
    pub lsn: String,
    pub transactions: usize,
    // Visible commits beyond the first commit still in flight at snapshot time.
    seen: Set<u64>,
}
pub(super) struct Batch {
    pub lag_bytes: u64,
    pub deferred: bool,
    pub head: Cursor,
    pub events: i64,
    pub changed: Set<u32>,
    pub ack: Option<Ack>,
}
pub(super) struct Ack {
    slot: String,
    target: String,
    confirmed: u64,
}

fn confirmed(db: &mut Client, slot: &str) -> Result<u64> {
    let row = db
        .query_one(
            "SELECT confirmed_flush_lsn::text FROM pg_replication_slots
        WHERE slot_name=$1::text::name AND database=current_database() AND plugin='pgoutput'
        AND NOT (active OR temporary OR two_phase OR pg_is_in_recovery())
        AND wal_status IN ('reserved','extended')",
            &[&slot],
        )
        .context("Boşta ve geçerli bir pgoutput yuvası gerekli")?;
    parse_lsn(row.try_get(0)?)
}
impl Ack {
    pub fn advance(self, db: &mut Client) -> Result<()> {
        ensure!(
            confirmed(db, &self.slot)? == self.confirmed,
            "WAL konumu dışarıdan değiştirildi"
        );
        let row=db.query_one("SELECT end_lsn::text FROM pg_replication_slot_advance($1::text::name,$2::text::pg_lsn)",&[&self.slot,&self.target])?;
        ensure!(
            parse_lsn(row.try_get(0)?)? == parse_lsn(&self.target)?,
            "WAL onayı hedefe ulaşmadı"
        );
        Ok(())
    }
}
pub(super) fn relation(
    tx: &mut Transaction<'_>,
    input: &str,
    name: &str,
) -> Result<(String, u32, String)> {
    let row=tx.query_one("SELECT quote_ident(n.nspname)||'.'||quote_ident(c.relname), c.oid,
        (SELECT string_agg(a.xmin::text||':'||a.attname::text||':'||a.atttypid::text||':'||a.atttypmod::text,',' ORDER BY a.attnum)
        FROM pg_attribute a WHERE a.attrelid=c.oid AND a.attnum>0 AND NOT a.attisdropped)
        FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
        JOIN pg_publication_rel r ON r.prrelid=c.oid JOIN pg_publication p ON p.oid=r.prpubid
        WHERE c.oid=to_regclass($1::text) AND p.pubname=$2::text::name AND r.prqual IS NULL AND r.prattrs IS NULL
        AND c.relkind='r' AND c.relpersistence='p' AND NOT (c.relhassubclass OR c.relispartition OR c.relrowsecurity)
        AND has_table_privilege(c.oid,'SELECT')",&[&input,&name]).context("Yayında filtresiz, okunabilir ve bölümlenmemiş tablo gerekli")?;
    let oid: u32 = row.try_get(1)?;
    let fields: String = row.try_get(2)?;
    Ok((
        row.try_get(0)?,
        oid,
        hash(&serde_json::to_vec(&(oid, fields))?),
    ))
}
fn parse_lsn(raw: &str) -> Result<u64> {
    let (high, low) = raw.split_once('/').context("Geçersiz LSN")?;
    Ok(
        (u64::from(u32::from_str_radix(high, 16)?) << 32)
            | u64::from(u32::from_str_radix(low, 16)?),
    )
}

struct Snapshot {
    xmax: u64,
    active: Set<u64>,
}
impl Snapshot {
    fn parse(s: &str) -> Result<Self> {
        let mut parts = s.split(':');
        let xmax = parts.nth(1).context("Eksik xmax")?.parse()?;
        let active = parts
            .next()
            .context("Eksik xip")?
            .split_terminator(',')
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        Ok(Self { xmax, active })
    }
    fn visible(&self, xid: u32) -> bool {
        // Expand a recent protocol xid relative to the snapshot's full xid.
        let age = u64::from((self.xmax as u32).wrapping_sub(xid));
        age > 0 && age < 1 << 31 && age <= self.xmax && !self.active.contains(&(self.xmax - age))
    }
}
fn number(data: &[u8], pos: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(
        data.get(pos..pos + 4)
            .context("Eksik pgoutput alanı")?
            .try_into()?,
    ))
}
#[derive(Default)]
struct Changes {
    count: i64,
    tables: Set<u32>,
}
struct Scan<'a> {
    snapshot: Snapshot,
    previous: Option<&'a Offset>,
    start: u64,
    safe: u64,
    last: u64,
    pending: Option<(u32, Changes)>,
    blocked: bool,
    seen: Set<u64>,
    changes: Changes,
    transactions: usize,
}
impl<'a> Scan<'a> {
    fn new(snapshot: Snapshot, previous: Option<&'a Offset>, start: u64) -> Self {
        Self {
            snapshot,
            previous,
            start,
            safe: start,
            last: 0,
            pending: None,
            blocked: false,
            seen: Set::new(),
            changes: Changes::default(),
            transactions: 0,
        }
    }
    fn frame(&mut self, data: &[u8]) -> Result<()> {
        match data.first().context("Boş pgoutput iletisi")? {
            b'B' => {
                ensure!(self.pending.is_none(), "İç içe WAL işlemi");
                self.pending = Some((number(data, 17)?, Changes::default()));
            }
            b'C' => {
                let (xid, changes) = self.pending.take().context("Başlangıçsız WAL işlemi")?;
                let end =
                    u64::from_be_bytes(data.get(10..18).context("Eksik WAL konumu")?.try_into()?);
                ensure!(end > self.last, "Sırasız WAL işlemi");
                self.last = end;
                if end <= self.start {
                    return Ok(());
                }
                if !self.snapshot.visible(xid) {
                    self.blocked = true;
                    return Ok(());
                }
                if self.blocked {
                    self.seen.insert(end);
                } else {
                    self.safe = end;
                }
                if self.previous.is_some_and(|old| !old.seen.contains(&end)) {
                    self.transactions += 1;
                    self.changes.count += changes.count;
                    self.changes.tables.extend(changes.tables);
                }
            }
            b'R' | b'Y' => (),
            op @ (b'I' | b'U' | b'D' | b'T') => {
                let (_, changes) = self
                    .pending
                    .as_mut()
                    .context("İşlem dışında WAL değişikliği")?;
                if *op == b'T' {
                    let n = number(data, 1)? as usize;
                    ensure!(n > 0 && data.len() == 6 + 4 * n, "Geçersiz TRUNCATE");
                    for i in 0..n {
                        changes.tables.insert(number(data, 6 + 4 * i)?);
                    }
                } else {
                    changes.tables.insert(number(data, 1)?);
                }
                changes.count += 1;
            }
            _ => anyhow::bail!("Desteklenmeyen pgoutput iletisi"),
        }
        Ok(())
    }
}

// Only the required protocol headers cross the connection. No row images
// enter the local checkpoint or report. Preserve the SRF's output order.
const PEEK: &str = "SELECT CASE get_byte(data,0)
    WHEN 84 THEN data WHEN 66 THEN substr(data,1,21) WHEN 67 THEN substr(data,1,26)
    ELSE substr(data,1,5) END FROM pg_logical_slot_peek_binary_changes(
    $1::text::name,$2::text::pg_lsn,$4::int,'proto_version','1','publication_names',$3::text)
    WITH ORDINALITY ORDER BY ordinality";
const SERVER: &str = "SELECT (SELECT oid FROM pg_database WHERE datname=current_database()),pg_postmaster_start_time()::text,inet_server_addr()::text";
pub(super) fn read(
    tx: &mut Transaction<'_>,
    o: &Options,
    slot: &str,
    prev: &State,
    db: &mut Client,
) -> Result<Batch> {
    let name = o.publication.as_deref().context("Yayın gerekli")?;
    let role = o.wal_user.as_deref().context("WAL rolü gerekli")?;
    for id in [slot, name] {
        ensure!(
            (1..=63).contains(&id.len())
                && id
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_'),
            "Geçersiz yayın veya yuva adı"
        );
    }

    db.batch_execute(&format!(
        "SET search_path=pg_catalog; SET TIME ZONE 'UTC'; SET statement_timeout={}",
        o.server.timeout_ms
    ))?;
    let base = confirmed(db, slot)?;
    let snapshot = Snapshot::parse(
        tx.query_one("SELECT pg_current_snapshot()::text", &[])?
            .try_get(0)?,
    )?;
    // Insert LSN can remain ahead of flush indefinitely on a quiet system
    // (non-commit records). For a continuous reader, inspect the durable
    // prefix now and revisit newly flushed commits on the next poll.
    let (fence, partial): (String, bool) = if o.live.watch {
        // A flush at a WAL page boundary can stop inside a record. In this
        // case read_local_xlog_page can wait for another write on a quiet DB.
        let row = tx.query_one(
            "SELECT f::text, f < pg_current_wal_insert_lsn()
            AND mod(pg_wal_lsn_diff(f,'0/0'), current_setting('wal_block_size')::numeric)=0
            FROM (SELECT pg_current_wal_flush_lsn() f OFFSET 0) h",
            &[],
        )?;
        (row.try_get(0)?, row.try_get(1)?)
    } else {
        (
            tx.query_one("SELECT pg_current_wal_insert_lsn()::text", &[])?
                .try_get(0)?,
            false,
        )
    };
    let server = |r: postgres::Row| -> Result<(u32, String, String)> {
        Ok((r.try_get(0)?, r.try_get(1)?, r.try_get(2)?))
    };
    let reader = server(tx.query_one(SERVER, &[])?)?;
    ensure!(
        reader == server(db.query_one(SERVER, &[])?)?,
        "WAL ve sorgu bağlantıları uyuşmuyor"
    );
    let pub_row=tx.query_one("SELECT p.oid,p.xmin::text,
        (SELECT string_agg(r.prrelid::text||':'||r.xmin::text,',' ORDER BY r.prrelid) FROM pg_publication_rel r WHERE r.prpubid=p.oid)
        FROM pg_publication p WHERE pubname=$1::text::name AND NOT puballtables
        AND pubinsert AND pubupdate AND pubdelete AND pubtruncate
        AND NOT EXISTS(SELECT FROM pg_publication_namespace WHERE pnnspid IS NOT NULL AND pnpubid=p.oid)
        AND NOT EXISTS(SELECT FROM pg_publication_rel WHERE prpubid=p.oid AND (prqual IS NOT NULL OR prattrs IS NOT NULL))",&[&name])
        .context("Tüm işlemleri içeren filtresiz, açık tablo listeli yayın gerekli")?;
    let s = &o.server;
    let identity = hash(&serde_json::to_vec(&(
        (&s.host, s.port, &s.database, &s.user, reader.0),
        role,
        slot,
        name,
        pub_row.try_get::<_, u32>(0)?,
        pub_row.try_get::<_, String>(1)?,
        pub_row.try_get::<_, String>(2)?,
    ))?);
    let old = if prev.generation == 0 {
        None
    } else {
        Some(
            prev.journal
                .as_ref()
                .filter(|j| j.identity == identity)
                .and_then(|j| j.wal.as_ref())
                .context("WAL kimliği veya yayın değişti. Yeni durum dosyası gerekli")?,
        )
    };
    let start = old.map(|o| parse_lsn(&o.lsn)).transpose()?.unwrap_or(base);
    ensure!(
        base <= start && start <= parse_lsn(&fence)?,
        "WAL konumu uyuşmuyor. Yeni durum dosyası gerekli"
    );
    let timer = Instant::now();
    while !o.live.watch
        && !db
            .query_one(
                "SELECT pg_current_wal_flush_lsn()>=$1::text::pg_lsn",
                &[&fence],
            )?
            .try_get::<_, bool>(0)?
    {
        ensure!(
            timer.elapsed() < Duration::from_millis(s.timeout_ms.into()),
            "WAL diske yazma zaman aşımı"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut scan = Scan::new(snapshot, old, start);
    let mut deferred = false;
    let caught_up = base == start && old.is_some_and(|offset| offset.seen.is_empty());
    if !caught_up || start < parse_lsn(&fence)? {
        // Stop at the first complete transaction on a partial page. A timed
        // out probe must never acknowledge a prefix or discard a saved gap.
        let probe = partial && caught_up && s.timeout_ms > 1500;
        let limit = probe.then_some(1i32);
        if probe {
            db.batch_execute("SET statement_timeout=1500")?;
        }
        let began = Instant::now();
        let read = (|| -> Result<()> {
            let params: [&(dyn postgres::types::ToSql + Sync); 4] = [&slot, &fence, &name, &limit];
            let mut rows = db.query_raw(PEEK, params).context("WAL çözülemedi")?;
            while let Some(row) = rows.next()? {
                scan.frame(row.try_get(0)?)?;
            }
            Ok(())
        })();
        if probe {
            db.batch_execute(&format!("SET statement_timeout={}", s.timeout_ms))?;
        }
        if let Err(error) = read {
            let cancelled = error
                .downcast_ref::<postgres::Error>()
                .and_then(|e| e.code())
                == Some(&postgres::error::SqlState::QUERY_CANCELED);
            if !probe
                || !cancelled
                || began.elapsed() < Duration::from_millis(1400)
                || scan.pending.is_some()
                || scan.last != 0
            {
                return Err(error);
            }
            deferred = true;
        }
    }
    ensure!(
        scan.pending.is_none() && confirmed(db, slot)? == base,
        "Eksik WAL veya eşzamanlı tüketici"
    );
    let lsn = format!("{:X}/{:X}", scan.safe >> 32, scan.safe as u32);
    let ack = (o.ack_wal && scan.safe > base).then(|| Ack {
        slot: slot.to_owned(),
        target: lsn.clone(),
        confirmed: base,
    });
    let offset = Offset {
        lsn,
        transactions: scan.transactions,
        seen: scan.seen,
    };
    Ok(Batch {
        deferred,
        lag_bytes: parse_lsn(&fence)?.saturating_sub(base),
        head: Cursor {
            identity,
            position: 0,
            wal: Some(offset),
        },
        events: scan.changes.count,
        changed: scan.changes.tables,
        ack,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lsn_padding_is_insignificant() -> Result<()> {
        assert_eq!(parse_lsn("0/0185CD28")?, parse_lsn("0/185CD28")?);
        assert!(parse_lsn("0/100000000").is_err());
        Ok(())
    }
    #[test]
    fn recent_xids_cross_epoch() -> Result<()> {
        let snap = Snapshot::parse("4294967294:4294967301:4294967295,4")?;
        assert!(snap.visible(u32::MAX - 1) && snap.visible(3));
        assert!(!snap.visible(u32::MAX) && !snap.visible(5) && !snap.visible(6));
        Ok(())
    }
    #[test]
    fn gap_is_replayed_once() -> Result<()> {
        let old = Offset {
            lsn: "0/1".into(),
            transactions: 0,
            seen: Set::new(),
        };
        let replay = |snapshot: &str, offset: &Offset| -> Result<Offset> {
            let mut scan = Scan::new(Snapshot::parse(snapshot)?, Some(offset), 1);
            assert!(scan.frame(b"B").is_err() && scan.frame(b"U").is_err());
            for id in [4, 5] {
                let mut begin = [0; 21];
                begin[0] = b'B';
                begin[20] = id;
                scan.frame(&begin)?;
                scan.frame(&[b'U', 0, 0, 0, id])?;
                let mut commit = [0; 26];
                commit[0] = b'C';
                commit[17] = id;
                scan.frame(&commit)?;
            }
            assert_eq!(scan.changes.count, 1);
            Ok(Offset {
                lsn: scan.safe.to_string(),
                transactions: scan.transactions,
                seen: scan.seen,
            })
        };
        let first = replay("4:6:4", &old)?;
        assert_eq!(first.lsn, "1");
        assert_eq!(first.seen, Set::from([5]));
        let second = replay("6:6:", &first)?;
        assert_eq!(second.lsn, "5");
        assert!(second.seen.is_empty());
        Ok(())
    }
}
