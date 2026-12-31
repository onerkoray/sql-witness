mod audit;
mod engine;
mod expressions;
mod focus;
mod html;
mod ordered;
mod pg;
mod probe;
mod recursive;
mod replay;
mod sqlite;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use engine::{Key, Report, Summary};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

#[derive(Parser)]
#[command(
    version,
    about = "SQL Witness • SQLite veya PostgreSQL raporlarında sayılan kayıtları karşılaştırır"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
    /// Sıralı SQLite sonuçlarını iki akış olarak karşılaştır
    #[arg(long, global = true)]
    ordered: bool,
    /// Yalnız grup ve deneme sayaçlarını JSON olarak yaz
    #[arg(long, global = true)]
    counts_only: bool,
    /// Boş karşılaştırmada veya eksik denemede 2 döndür
    #[arg(long, global = true)]
    strict: bool,
    /// En büyük mutlak tamsayı değişimi (1–10.000)
    #[arg(long, global=true, value_parser=clap::value_parser!(u32).range(1..=10000))]
    radius: Option<u32>,
    /// Tek hücre denemelerinin üst sınırı, atlananlar dahil
    #[arg(long,global=true,value_parser=clap::value_parser!(u32).range(1..=100000))]
    trial_limit: Option<u32>,
    /// Bellek kopyasında tek hücreyi değiştirerek sonuçları yeniden ölç (tablo.anahtar.değer)
    #[arg(long, global = true, value_name = "TABLO.ID.DEĞER")]
    probe: Option<String>,
    /// Denenecek azami kayıt sayısı (1–1000)
    #[arg(long,global=true,default_value_t=32,value_parser=clap::value_parser!(u32).range(1..=1000))]
    probe_rows: u32,
    /// İki SQLite sorgusunun yürütme planlarını da göster
    #[arg(long, global = true)]
    plan: bool,
    /// Yeni bir çevrimdışı HTML raporu kaydet (mevcut dosyaya yazmaz)
    #[arg(long, global = true, value_name = "DOSYA")]
    html: Option<PathBuf>,
    /// JSON ile makine tarafından okunabilir rapor üret
    #[arg(long, global = true)]
    json: bool,
    /// Grup ve satır kimliklerini rapora dahil et
    #[arg(long, global = true)]
    show_keys: bool,
    /// CI çıkışı: never, summary, any veya lineage. lineage kaynak farkında 1 döndürür
    #[arg(long, global = true, value_enum, default_value = "never")]
    fail_on: Policy,
    /// Her grup için en fazla kaç farklı kayıt gösterilsin
    #[arg(long, global = true, default_value_t = 10)]
    limit: usize,
    /// Her bir sorgunun satır üst sınırı
    #[arg(long, global = true, default_value_t = 1_000_000)]
    max_rows: usize,
}

#[derive(Subcommand)]
enum Command {
    /// Bağlı SQLite sorgularında artımlı izleme veya tek kayıt etki analizi
    Track(audit::track::Options),
    /// PostgreSQL günlüğü veya WAL ile sorguları izle, sürekli takip için --watch kullan
    PgTrack(Box<audit::track::journal::Options>),
    /// Kalıcı PostgreSQL izleme ölçümlerini zaman aralığına göre özetle
    PgHistory(audit::track::journal::watch::History),
    /// Geçmiş bir ölçümde kaynak ve sorgu bağımlılıklarını göster
    PgLineage(audit::track::journal::watch::Lineage),
    /// Birden fazla PostgreSQL veritabanını tek yerel panelde izle
    PgMonitor(audit::track::journal::watch::Fleet),
    /// PostgreSQL üzerinde iki sorguyu tek salt okunur anlık görüntüde çalıştır
    Postgres(pg::Options),
    /// Hücre farkı, kaynak kaydı etkisi ve sınırlı veri araması (JSON)
    Audit(audit::Options),
    /// PostgreSQL gibi kaynaklardan dışa aktarılan eşleştirilmiş JSONL verisini karşılaştır
    Replay {
        #[arg(long)]
        input: PathBuf,
    },
    /// Örnek siparişleri bellekte karşılaştır
    Demo,
    /// Aynı SQLite dosyasında iki UTF-8 SQL dosyasını çalıştır
    Check {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        before: PathBuf,
        #[arg(long)]
        after: PathBuf,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Policy {
    Never,
    Summary,
    Any,
    Lineage,
}

fn label(key: &Option<Key>) -> Result<String> {
    match key {
        Some(k) => Ok(serde_json::to_string(k)?),
        None => Ok("[gizli]".to_string()),
    }
}

fn summary(s: &Summary) -> String {
    match (s.min, s.max) {
        (Some(lo), Some(hi)) => format!(
            "{} kayıt, toplam {}, min {}, maks {}",
            s.count, s.sum, lo, hi
        ),
        _ => "grup yok".to_owned(),
    }
}

fn print_report(out: &mut impl Write, report: &Report) -> Result<()> {
    writeln!(
        out,
        "SQL Witness  |  Aynı: {}  |  Özet değişti: {}  |  Özet aynı, katkı değişti: {}",
        report.unchanged, report.summary_changed, report.contribution_changed
    )?;
    for g in &report.findings {
        let status = if g.status == "summary_changed" {
            "ÖZET DEĞİŞTİ"
        } else {
            "ÖZET AYNI, KATKI DEĞİŞTİ"
        };
        writeln!(out, "\n{status}  |  Grup {}", label(&g.group_key)?)?;
        writeln!(out, "  Önce  {}", summary(&g.before))?;
        writeln!(out, "  Sonra {}", summary(&g.after))?;
        for change in &g.changes {
            writeln!(
                out,
                "  Kayıt {}  |  değer {}  |  tekrar {} -> {}",
                label(&change.row_id)?,
                change.value,
                change.before,
                change.after
            )?;
        }
        if g.changed_pairs > g.changes.len() {
            writeln!(
                out,
                "  {} fark daha var (--limit)",
                g.changed_pairs - g.changes.len()
            )?;
        }
    }
    if !report.keys_included && !report.findings.is_empty() {
        writeln!(
            out,
            "\nKimlikler gizlendi. Yerel inceleme için --show-keys kullanın."
        )?;
    }
    if let Some(p) = &report.plans {
        for (name, steps) in [("Önceki plan", &p.before), ("Yeni plan", &p.after)] {
            writeln!(out, "\n{name}")?;
            for step in steps {
                writeln!(out, "  {}", step.escape_debug())?;
            }
        }
    }
    if let Some(s) = &report.probe {
        writeln!(
            out,
            "\n{}  |  {} kayıt, {} geçerli deneme, {} atlandı",
            s.target, s.rows_tried, s.evaluated, s.skipped
        )?;
        writeln!(
            out,
            "  Arama yarıçapı ±{} | Aday sınırı {} | Deneme sınırı {}",
            s.radius, s.candidate_limit, s.trial_limit
        )?;
        if let Some(w) = &s.witness {
            writeln!(
                out,
                "KARŞI ÖRNEK DOĞRULANDI  |  Kayıt {}  |  {} -> {}",
                label(&w.row_id)?,
                w.original,
                w.replacement
            )?;
            writeln!(
                out,
                "  Grup {}  |  Başlangıçta her iki sorgu  {}",
                label(&w.group_key)?,
                summary(&w.baseline)
            )?;
            writeln!(
                out,
                "  Değişiklikten sonra eski sorgu  {}",
                summary(&w.before)
            )?;
            writeln!(
                out,
                "  Değişiklikten sonra yeni sorgu  {}",
                summary(&w.after)
            )?;
            writeln!(
                out,
                "  Yalnızca bellek kopyası değiştirildi. Geri alma ve ikinci çalıştırma doğrulandı."
            )?;
        } else {
            writeln!(
                out,
                "{}",
                match s.status {
                    "budget_exhausted" => "Deneme bütçesi tükendi. Arama eksik kaldı.",
                    "already_different" => "Başlangıç özetleri zaten farklı. Deneme yapılmadı.",
                    "no_valid_trial" =>
                        "Geçerli deneme yapılamadı. Tamsayıları ve kısıtları kontrol edin.",
                    _ => "Aranan aralıkta karşı örnek bulunamadı. Bu sonuç eşdeğerliği kanıtlamaz.",
                }
            )?;
        }
    }
    Ok(())
}

fn evaluate(args: &Args) -> Result<Report> {
    anyhow::ensure!(
        !args.counts_only || (!args.show_keys && args.html.is_none() && !args.plan),
        "--counts-only kimlik, plan ve HTML ile birlikte kullanılamaz"
    );
    anyhow::ensure!(
        args.probe.is_some() || (args.radius.is_none() && args.trial_limit.is_none()),
        "Arama sınırları --probe gerektirir"
    );
    anyhow::ensure!(
        !args.ordered || (matches!(&args.command, Command::Check { .. }) && args.probe.is_none()),
        "--ordered yalnızca --probe içermeyen check ile kullanılabilir"
    );
    let (db, before, after) = match &args.command {
        Command::PgHistory(_)
        | Command::PgLineage(_)
        | Command::PgMonitor(_)
        | Command::PgTrack(_)
        | Command::Track(_)
        | Command::Audit(_)
        | Command::Postgres(_) => {
            unreachable!()
        }
        Command::Replay { input } => {
            anyhow::ensure!(
                !args.plan && args.probe.is_none(),
                "Replay için --plan veya --probe kullanılamaz"
            );
            let (a, b) = replay::load(input, args.max_rows)?;
            return Ok(engine::compare(a, b, args.show_keys, args.limit));
        }
        Command::Demo => {
            let db = Connection::open_in_memory()?;
            db.execute_batch(include_str!("../examples/orders.sql"))?;
            (
                db,
                include_str!("../examples/before.sql").to_owned(),
                include_str!("../examples/after.sql").to_owned(),
            )
        }
        Command::Check { db, before, after } => (
            Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
            fs::read_to_string(before).context("Önceki SQL dosyası okunamadı")?,
            fs::read_to_string(after).context("Yeni SQL dosyası okunamadı")?,
        ),
    };
    let q = sqlite::Queries {
        before: &before,
        after: &after,
        max_rows: args.max_rows,
    };
    let mut db = if args.probe.is_some() {
        probe::snapshot(db)?
    } else {
        db
    };
    sqlite::start(&mut db)?;
    if args.probe.is_none() {
        db.execute_batch("BEGIN;")?;
    }
    sqlite::guard(&mut db, args.probe.is_some())?;
    if args.ordered {
        let mut report = ordered::compare(&db, &q, args.show_keys, args.limit)?;
        report.plans = args.plan.then(|| sqlite::plans(&db, &q)).transpose()?;
        return Ok(report);
    }
    let base = sqlite::pair(&db, &q)?;
    let plans = args.plan.then(|| sqlite::plans(&db, &q)).transpose()?;
    let search = args
        .probe
        .as_deref()
        .map(|spec| {
            probe::search(
                &mut db,
                &q,
                &base,
                probe::Options {
                    spec,
                    radius: args.radius.unwrap_or(1),
                    budget: args.trial_limit.unwrap_or(2048) as usize,
                    limit: args.probe_rows as usize,
                    show: args.show_keys,
                },
            )
        })
        .transpose()?;
    let mut report = engine::compare(base.0, base.1, args.show_keys, args.limit);
    report.probe = search;
    report.plans = plans;
    Ok(report)
}
fn run(args: Args) -> Result<ExitCode> {
    if let Command::PgLineage(o) = &args.command {
        return o.run(args.counts_only);
    }
    if let Command::PgHistory(o) = &args.command {
        return o.run();
    }
    if let Command::PgMonitor(o) = &args.command {
        return audit::track::journal::watch::monitor(&args, o);
    }
    if let Command::PgTrack(o) = &args.command {
        return audit::track::journal::run(&args, o);
    }
    if let Command::Track(o) = &args.command {
        return audit::track::run(&args, o);
    }
    if matches!(args.fail_on, Policy::Lineage) {
        let selected = match &args.command {
            Command::Audit(o) => o.selection.lineage,
            Command::Postgres(o) => o.selection.lineage,
            _ => false,
        };
        anyhow::ensure!(selected, "--fail-on lineage için --lineage gerekli");
    }
    if let Command::Audit(o) = &args.command {
        return audit::run(&args, o);
    }
    if let Command::Postgres(o) = &args.command {
        return pg::run(&args, o);
    }
    emit(&args, evaluate(&args)?)
}
fn emit(args: &Args, report: Report) -> Result<ExitCode> {
    if let Some(path) = &args.html {
        html::save(path, &report)
            .context("HTML raporu oluşturulamadı. Kullanılmayan bir dosya adı seçin")?;
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    if args.counts_only {
        let safe = serde_json::json!({
            "schema_version":1,"mode":"counts_only","unchanged":report.unchanged,
            "summary_changed":report.summary_changed,"contribution_changed":report.contribution_changed,
            "probe":report.probe.as_ref().map(|p|serde_json::json!({"status":p.status,"evaluated":p.evaluated,"skipped":p.skipped}))
        });
        serde_json::to_writer(&mut out, &safe)?;
        writeln!(out)?;
    } else if args.json {
        serde_json::to_writer_pretty(&mut out, &report)?;
        writeln!(out)?;
    } else {
        print_report(&mut out, &report)?;
    }
    out.flush()?;
    if args.strict
        && ((report.unchanged == 0
            && report.findings.is_empty()
            && report.probe.as_ref().is_none_or(|p| p.witness.is_none()))
            || report
                .probe
                .as_ref()
                .is_some_and(|p| matches!(p.status, "budget_exhausted" | "no_valid_trial")))
    {
        eprintln!("Katı denetim tamamlanamadı. Boş sonuçları ve deneme sınırını kontrol edin.");
        return Ok(ExitCode::from(2));
    }
    let fail = match args.fail_on {
        Policy::Never | Policy::Lineage => false,
        Policy::Summary => report.summary_changed > 0,
        Policy::Any => {
            !report.findings.is_empty()
                || report.probe.as_ref().is_some_and(|s| s.witness.is_some())
        }
    };
    Ok(ExitCode::from(u8::from(fail)))
}

fn main() -> ExitCode {
    let args = Args::parse();
    let private = args.counts_only;
    match run(args) {
        Ok(code) => code,
        Err(error) => {
            if private {
                eprintln!("Değerlendirilemedi. Ayrıntılar gizli.");
            } else {
                eprintln!("Değerlendirilemedi: {error:#}");
            }
            ExitCode::from(2)
        }
    }
}
