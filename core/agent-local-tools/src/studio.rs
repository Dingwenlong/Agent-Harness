//! Deterministic, device-only work. No authority to dispatch external jobs.
pub mod modes;
pub mod plugins;

use agent_proto::{workspace::*, Error, Result};
use std::fmt::Write;

fn document(name: &str, text: &str) -> Product {
    Product {
        name: name.into(),
        mime: "text/markdown".into(),
        bytes: text.as_bytes().to_vec(),
    }
}

fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn print(title: &str, subtitle: &str, alternate: bool, size: i32) -> Product {
    let (sky, water, ink, sun) = if alternate {
        ("#ffc59e", "#b43758", "#642043", "#fff1c6")
    } else {
        ("#89d6fa", "#153cad", "#122f71", "#fff0c4")
    };
    let mut waves = String::new();
    for i in 0..36 {
        let y = 232 + i * 9;
        let l = 145 + i * 7;
        let r = 325 + i * 8;
        let _ = write!(
            waves,
            r#"<path d="M-10 {y} Q145 {l} 365 {y} T810 {r} V520 H-10Z" fill="{water}" stroke="{sky}" stroke-width="1.35"/>"#
        );
    }
    let head = escape(&title.chars().take(12).collect::<String>());
    let detail = escape(&subtitle.chars().take(35).collect::<String>());
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="500" viewBox="0 0 800 500">
        <defs><linearGradient id="sky" x1="0" x2="0" y1="0" y2="1">
        <stop stop-color="{sky}"/><stop offset=".59" stop-color="#f5ede0"/></linearGradient></defs>
        <rect width="800" height="500" fill="url(#sky)"/>
        <circle cx="614" cy="197" r="118" fill="{sun}"/>
        <circle cx="614" cy="197" r="145" fill="none" stroke="{sun}" stroke-width="2"/>
        <g font-family="Segoe UI, Microsoft YaHei, sans-serif" fill="{ink}">
        <text x="43" y="65" font-size="17" font-weight="600" letter-spacing="5">STUDIO   /   LOCAL</text>
        <text x="39" y="171" font-size="{size}" font-weight="800">{head}</text>
        {waves}
        <text x="44" y="455" fill="white" font-size="19" font-weight="600">{detail}</text>
        </g></svg>"##
    );
    Product {
        name: format!("{title}.svg"),
        mime: "image/svg+xml".into(),
        bytes: svg.into_bytes(),
    }
}

pub fn samples() -> Vec<(Product, f64, f64)> {
    let mut first = print("TIDE", "潮汐计划    /    海岸系列     01", false, 100);
    first.name = "潮汐 · 清晨主视觉.svg".into();
    let mut second = print("DUSK", "潮汐计划    /    海岸系列     02", true, 100);
    second.name = "潮汐 · 暮色主视觉.svg".into();
    vec![
        (first,0.,0.),
        (document("创意方向","海岸线的两种时刻\n\n用清晨的海蓝和落日的珊瑚色，呈现同一片海的两种情绪。保留地平线，画面以潮汐的节奏连接。"),364.,22.),
        (document("发布清单","发布前要确认的事\n\n□  比较两版主视觉\n□  确认活动文案与署名\n□  汇总资料，交付简报"),38.,292.),
        (second,358.,274.)
    ]
}

/// Local SVG composition only. This port performs no asynchronous or billable work.
pub trait PosterPort {
    fn render(&self, title: &str, materials: &[Material]) -> Result<Product>;
}

pub use plugins::poster::LocalPoster;

pub fn produce(
    kind: Work,
    title: &str,
    materials: &[Material],
    citations: &[Citation],
) -> Result<Product> {
    if (materials.is_empty() && citations.is_empty())
        || (!citations.is_empty() && kind != Work::Brief)
    {
        return Err(Error::Invalid);
    }
    let mut text = format!("# {title}\n\n");
    match kind {
        Work::Brief => {
            if !citations.is_empty() {
                let _ = writeln!(text, "## 已确认的知识依据 · {} 条\n", citations.len());
                for c in citations {
                    let _ = writeln!(
                        text,
                        "### {} · v{}\n\n{}\n\n来源：{} · v{} · K{}\n",
                        c.name, c.version, c.body, c.source, c.source_version, c.id
                    );
                }
            }
            if !materials.is_empty() {
                let _ = writeln!(text, "共 {} 份资料 · 按选中版本整理\n", materials.len());
            }
            for (i, m) in materials.iter().enumerate() {
                let _ = writeln!(text, "## {}. {} · v{}\n", i + 1, m.name, m.version);
                if let Some(s) = &m.text {
                    let _ = writeln!(text, "{}\n", s.trim());
                } else {
                    let _ = writeln!(text, "{} · {} 字节，列入附件清单\n", m.mime, m.bytes);
                }
            }
        }
        Work::Inspect => plugins::report(&mut text, materials)?,
        Work::Poster => return LocalPoster.render(title, materials),
        Work::Todo => return Err(Error::Invalid),
    }
    Ok(document(&format!("{title}.md"), &text))
}
