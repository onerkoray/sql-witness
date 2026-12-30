//! Offline, self-contained review. All external strings are rendered as text.
use crate::{
    engine::{Key, Report, Summary},
    label,
};
use anyhow::Result;
use base64::prelude::{BASE64_STANDARD, Engine};
use std::{fmt::Write as _, fs::OpenOptions, io::Write, path::Path};

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn id(k: &Option<Key>) -> Result<String> {
    Ok(escape(&label(k)?))
}

fn stat(s: &Summary) -> String {
    if s.count == 0 {
        return "<strong>Grup yok</strong>".to_owned();
    }
    format!(
        "<strong>{}</strong><small>{} kayıt · Min {} · Maks {}</small>",
        s.sum,
        s.count,
        s.min.unwrap_or_default(),
        s.max.unwrap_or_default()
    )
}

// A downloaded report must not contact a server, even for its typefaces.
pub(crate) fn header() -> String {
    let mut kit = include_str!("../web/kit.css").to_owned();
    macro_rules! embed {
        ($font:literal) => {
            kit = kit.replace(
                concat!("url(fonts/", $font, ")"),
                &format!(
                    "url(data:font/woff2;base64,{})",
                    BASE64_STANDARD.encode(include_bytes!(concat!("../web/fonts/", $font)))
                ),
            );
        };
    }
    embed!("inter-latin-wght-normal.woff2");
    embed!("inter-latin-ext-wght-normal.woff2");
    embed!("jetbrains-mono-latin-wght-normal.woff2");
    embed!("jetbrains-mono-latin-ext-wght-normal.woff2");
    let mark = include_str!("../web/favicon.svg").trim();
    include_str!("header.html")
        .replace("__FAVICON__", &BASE64_STANDARD.encode(mark))
        .replace("__BRAND__", mark)
        .replace("__REPORT_CSS__", include_str!("report.css"))
        .replace(
            "__LICENSES__",
            concat!(
                include_str!("../web/kit-LICENSE.txt"),
                "\n",
                include_str!("../web/fonts/OFL-Inter.txt"),
                "\n",
                include_str!("../web/fonts/OFL-JetBrainsMono.txt")
            ),
        )
        .replace("__KIT_CSS__", &kit)
}

pub(crate) fn footer(note: &str) -> String {
    include_str!("footer.html")
        .replace("__VERSION__", env!("CARGO_PKG_VERSION"))
        .replace("__NOTE__", note)
}

pub fn save(path: &Path, r: &Report) -> Result<()> {
    let mut h = header();
    let total = r.unchanged + r.summary_changed + r.contribution_changed;
    write!(
        h,
        "<header><h1>Sorgu karşılaştırması</h1><p>{total} grup incelendi · Kimlikler {}</p></header><section class=\"grid metrics\">",
        if r.keys_included {
            "görünür"
        } else {
            "gizli"
        }
    )?;
    for (name, count) in [
        ("Özet aynı, katkı farklı", r.contribution_changed),
        ("Özet farklı", r.summary_changed),
        ("Aynı", r.unchanged),
    ] {
        write!(h, "<div><span>{name}</span><strong>{count}</strong></div>")?;
    }
    h.push_str("</section>");
    if let Some(s) = &r.probe {
        write!(
            h,
            "<section class=\"panel\"><div class=\"eyebrow\">TEK HÜCRE DENEMESİ &nbsp; / &nbsp; {}</div>",
            escape(&s.target)
        )?;
        write!(
            h,
            "<small>Aralık ±{} · En çok {} aday ve {} deneme</small>",
            s.radius, s.candidate_limit, s.trial_limit
        )?;
        if let Some(w) = &s.witness {
            write!(
                h,
                "<h2>Karşı örnek doğrulandı</h2><p>Grup <code>{}</code> · Kayıt <code>{}</code> · Değer <b>{} → {}</b></p><div class=\"grid\"><div>İlk toplam · iki sorgu{}</div><div>Değişiklik sonrası · eski sorgu{}</div><div>Değişiklik sonrası · yeni sorgu{}</div></div><p>Kaynak korunarak bellek kopyası geri alındı. İkinci çalıştırma aynı sonucu verdi.</p>",
                id(&w.group_key)?,
                id(&w.row_id)?,
                w.original,
                w.replacement,
                stat(&w.baseline),
                stat(&w.before),
                stat(&w.after)
            )?;
        } else {
            let status = match s.status {
                "budget_exhausted" => "Deneme bütçesi tükendi. Arama tamamlanamadı.",
                "already_different" => "Özetler zaten farklı. Deneme yapılmadı.",
                "no_valid_trial" => "Geçerli deneme yapılamadı.",
                _ => "Sınanan değerlerde karşı örnek bulunamadı. Eşdeğerlik kanıtlanmadı.",
            };
            write!(h, "<h2>{status}</h2>")?;
        }
        write!(
            h,
            "<small>{} aday kayıt · {} geçerli deneme · {} atlandı</small></section>",
            s.rows_tried, s.evaluated, s.skipped
        )?;
    }
    h.push_str("<h2>Grup farkları</h2>");
    if r.findings.is_empty() {
        h.push_str(if total == 0 {
            "<p>Her iki sorgu da boş. Karşılaştırılacak kayıt yok.</p>"
        } else {
            "<p>Başlangıç verisinde fark bulunmadı.</p>"
        });
    } else {
        h.push_str(r#"<section id="list"><div class="tools"><label>Filtre <select id="kind"><option value="">Tüm farklar</option><option value="contribution_changed">Katkı farkları</option><option value="summary_changed">Özet farkları</option></select></label><input type="search" id="search" aria-label="Grup veya kayıt ara" placeholder="Grup veya kayıt ara"><output aria-live="polite" id="count"></output></div>"#);
        for (i, g) in r.findings.iter().enumerate() {
            let name = if g.status == "summary_changed" {
                "Özet farklı"
            } else {
                "Özet aynı, katkı farklı"
            };
            write!(
                h,
                "<details data-kind=\"{}\" {}><summary><b>#{}</b> &nbsp; Grup {} <span>{name}</span></summary><p>Önce {} · Sonra {}</p>",
                g.status,
                if i == 0 { "open" } else { "" },
                i + 1,
                id(&g.group_key)?,
                escape(&crate::summary(&g.before)),
                escape(&crate::summary(&g.after))
            )?;
            if !g.changes.is_empty() {
                h.push_str("<div class=\"scroll\"><table><thead><tr><th>Kayıt</th><th>Değer</th><th>Önce</th><th>Sonra</th><th>Tekrar farkı</th></tr></thead><tbody>");
                for c in &g.changes {
                    write!(
                        h,
                        "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:+}</td></tr>",
                        id(&c.row_id)?,
                        c.value,
                        c.before,
                        c.after,
                        i128::from(c.after) - i128::from(c.before)
                    )?;
                }
                h.push_str("</tbody></table></div>");
            }
            if g.changed_pairs > g.changes.len() {
                write!(
                    h,
                    "<p>Gösterilmeyen fark sayısı {}. Ayrıntılar için --limit değerini artırın.</p>",
                    g.changed_pairs - g.changes.len()
                )?;
            }
            h.push_str("</details>");
        }
        h.push_str("</section>");
    }
    if let Some(p) = &r.plans {
        h.push_str("<h2>SQLite yürütme planları</h2><section class=\"plans\">");
        for (name, plan) in [("Önce", &p.before), ("Sonra", &p.after)] {
            write!(
                h,
                "<div><b>{name}</b><pre>{}</pre></div>",
                escape(&plan.join("\n"))
            )?;
        }
        h.push_str("</section>");
    }
    h.push_str(&footer(
        "Farkların beklenen iş kuralına uyup uymadığını inceleyin.",
    ));
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(h.as_bytes())?;
    f.sync_all()?;
    Ok(())
}
