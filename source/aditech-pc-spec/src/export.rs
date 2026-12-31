//! Report export: plain text (for chat / forums) and a self-contained HTML page.

use crate::model::*;

/// Display width: Thai vowel/tone marks above or below a letter take no column.
fn cols(s: &str) -> usize {
    s.chars().filter(|c| !matches!(*c as u32, 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E)).count()
}

pub fn to_text(r: &Report) -> String {
    let mut o = String::new();
    o.push_str(&crate::i18n::tf("Aditech PC Spec v{0} — รายงานสเปกเครื่อง\n", &[(env!("ADITECH_VERSION")).to_string()]));
    o.push_str(&crate::i18n::tf("สร้างเมื่อ {0}  ·  เครื่อง {1}\n", &[(r.generated).to_string(), (r.summary.computer).to_string()]));
    o.push_str(&"=".repeat(64));
    o.push('\n');
    let s = &r.summary;
    for (k, v, d) in [
        (crate::i18n::t("ซีพียู"), &s.cpu, &s.cpu_detail),
        (crate::i18n::t("แรม"), &s.ram, &s.ram_detail),
        (crate::i18n::t("การ์ดจอ"), &s.gpu, &s.gpu_detail),
        (crate::i18n::t("เมนบอร์ด"), &s.board, &s.board_detail),
        (crate::i18n::t("ดิสก์"), &s.storage, &s.storage_detail),
        (crate::i18n::t("จอ"), &s.display, &s.display_detail),
        (crate::i18n::t("ระบบ"), &s.os, &s.os_detail),
    ] {
        if !v.is_empty() {
            o.push_str(&format!("{}{} {}{}\n", k, " ".repeat(10usize.saturating_sub(cols(k))), v, if d.is_empty() { String::new() } else { format!("  ({d})") }));
        }
    }
    for sec in &r.sections {
        o.push_str(&format!("\n\n## {}\n", sec.title));
        for g in &sec.groups {
            o.push_str(&format!("\n[{}]{}\n", g.title, g.badge.as_ref().map(|b| format!("  <{}>", b.0)).unwrap_or_default()));
            let w = g.rows.iter().map(|r| cols(&r.key)).max().unwrap_or(0).min(34);
            for row in &g.rows {
                let pad = w.saturating_sub(cols(&row.key));
                o.push_str(&format!("  {}{}  : {}\n", row.key, " ".repeat(pad), row.value));
            }
        }
    }
    o.push_str(crate::i18n::t("\n\n— สร้างด้วย Aditech PC Spec (ฟรี) https://aditech-free.pages.dev/\n"));
    o
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn lv_class(l: Option<Level>) -> &'static str {
    match l {
        Some(Level::Good) => "good",
        Some(Level::Warn) => "warn",
        Some(Level::Bad) => "bad",
        Some(Level::Info) => "info",
        None => "",
    }
}

pub fn to_html(r: &Report) -> String {
    let s = &r.summary;
    let mut cards = String::new();
    for (k, v, d) in [
        (crate::i18n::t("ซีพียู"), &s.cpu, &s.cpu_detail),
        (crate::i18n::t("แรม"), &s.ram, &s.ram_detail),
        (crate::i18n::t("การ์ดจอ"), &s.gpu, &s.gpu_detail),
        (crate::i18n::t("เมนบอร์ด"), &s.board, &s.board_detail),
        (crate::i18n::t("ดิสก์"), &s.storage, &s.storage_detail),
        (crate::i18n::t("ระบบ"), &s.os, &s.os_detail),
    ] {
        if v.is_empty() {
            continue;
        }
        cards.push_str(&format!("<div class=card><div class=k>{}</div><div class=v>{}</div><div class=d>{}</div></div>", esc(k), esc(v), esc(d)));
    }
    let mut toc = String::new();
    let mut body = String::new();
    for sec in &r.sections {
        toc.push_str(&format!("<a href=\"#{}\">{}</a>", sec.id, esc(sec.title)));
        body.push_str(&format!("<section id=\"{}\"><h2>{}</h2>", sec.id, esc(sec.title)));
        for g in &sec.groups {
            body.push_str("<div class=group><div class=gh>");
            body.push_str(&format!("<h3>{}</h3>", esc(&g.title)));
            if let Some((t, l)) = &g.badge {
                body.push_str(&format!("<span class=\"badge {}\">{}</span>", lv_class(Some(*l)), esc(t)));
            }
            body.push_str("</div>");
            if let Some((f, l, label)) = &g.meter {
                body.push_str(&format!("<div class=meter><div class=\"fill {}\" style=\"width:{:.0}%\"></div></div><div class=ml>{}</div>", lv_class(Some(*l)), f * 100.0, esc(label)));
            }
            body.push_str("<table>");
            for row in &g.rows {
                body.push_str(&format!("<tr><th>{}</th><td class=\"{}\">{}</td></tr>", esc(&row.key), lv_class(row.level), esc(&row.value)));
            }
            body.push_str("</table></div>");
        }
        body.push_str("</section>");
    }
    format!(
        r#"<!doctype html>
<html lang="{lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>{t_title} {computer} — Aditech PC Spec</title>
<style>
body{{margin:0;background:#0d1016;color:#e6eaf2;font-family:"Leelawadee UI","Segoe UI",Tahoma,sans-serif;line-height:1.55}}
.wrap{{max-width:1000px;margin:0 auto;padding:32px 20px 60px}}
header h1{{margin:0;font-size:28px}} header h1 b{{color:#2dd4bf}} header p{{margin:6px 0 0;color:#8c96aa}}
.cards{{display:grid;grid-template-columns:repeat(auto-fit,minmax(280px,1fr));gap:12px;margin:24px 0}}
.card{{background:#161a23;border:1px solid #262c3a;border-radius:12px;padding:14px 16px}}
.card .k{{color:#8c96aa;font-size:13px}} .card .v{{font-size:17px;font-weight:600}} .card .d{{color:#a9b2c3;font-size:13px}}
nav{{display:flex;flex-wrap:wrap;gap:8px;margin-bottom:8px}} nav a{{color:#c3cad8;text-decoration:none;border:1px solid #262c3a;border-radius:999px;padding:4px 12px;font-size:14px}}
h2{{margin:36px 0 12px;font-size:22px;border-bottom:1px solid #262c3a;padding-bottom:8px}}
.group{{background:#161a23;border:1px solid #262c3a;border-radius:12px;padding:14px 16px;margin-bottom:12px;break-inside:avoid}}
.gh{{display:flex;justify-content:space-between;gap:12px;align-items:center}} h3{{margin:0 0 8px;font-size:16px}}
table{{width:100%;border-collapse:collapse;font-size:14px}} th{{text-align:left;font-weight:400;color:#8c96aa;width:34%;padding:4px 12px 4px 0;vertical-align:top}} td{{padding:4px 0;word-break:break-word}}
.good{{color:#34d399}} .warn{{color:#fbbf24}} .bad{{color:#f87171}} .info{{color:#93c5fd}}
.badge{{font-size:12px;border:1px solid currentColor;border-radius:999px;padding:1px 10px}}
.meter{{height:8px;background:#1e2330;border-radius:4px;overflow:hidden;margin:4px 0}} .fill{{height:100%;background:#34d399}} .fill.warn{{background:#fbbf24}} .fill.bad{{background:#f87171}}
.ml{{color:#8c96aa;font-size:12px;margin-bottom:8px}}
footer{{margin-top:40px;color:#8c96aa;font-size:13px}} footer a{{color:#2dd4bf}}
@media print{{body{{background:#fff;color:#000}} .card,.group{{background:#fff;border-color:#ccc}} th,.card .k,.ml{{color:#555}} nav{{display:none}}}}
</style></head><body><div class=wrap>
<header><h1><b>Aditech</b> PC Spec — {computer}</h1><p>{t_gen} {gen}</p></header>
<div class=cards>{cards}</div>
<nav>{toc}</nav>
{body}
<footer>{t_made} · <a href="https://aditech-free.pages.dev/">aditech-free.pages.dev</a></footer>
</div></body></html>"#,
        computer = esc(&s.computer),
        gen = esc(&r.generated),
        lang = crate::i18n::code(),
        t_title = crate::i18n::t("สเปกเครื่อง"),
        t_gen = crate::i18n::t("รายงานสร้างเมื่อ"),
        t_made = crate::i18n::tf("สร้างด้วย Aditech PC Spec v{0} (ฟรี)", &[env!("ADITECH_VERSION")]),
    )
}
