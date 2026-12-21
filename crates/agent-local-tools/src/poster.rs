//! Project adapter for the bundled layout.wasm package. The Wasm guest sees
//! the title length only. The verified host draws text; no raster bytes, DOM,
//! image decoder, SVG interpreter, path, or network resource is exposed.

use crate::studio::{self, PosterPort};
use agent_proto::{
    local_tasks::{poster_title as title, Draft, Output, Result, POSTER as ID},
    sha256,
    workspace::Material,
};
const MISSING: &str = "ERR_EXECUTOR_UNAVAILABLE";
const INVALID: &str = "ERR_INVALID_REQUEST";

fn material(index: usize, name: &str, text: &str) -> Material {
    Material {
        id: (index + 1) as i64,
        version: 1,
        name: name.to_owned(),
        mime: "text/plain".into(),
        bytes: text.len() as i64,
        hash: sha256(text.as_bytes()),
        text: None,
        raster_base64: None,
    }
}

pub(super) fn render(d: &Draft) -> Result<Output> {
    let title = title(d)?;
    let package = &studio::plugins::catalog()
        .map_err(|_| MISSING)?
        .package
        .poster;
    // The original message is the only source for a title-only request.
    // The fixed caption is never derived from a missing or rejected file.
    let inputs = if d.sources.is_empty() {
        vec![material(0, "本机排版", &d.goal)]
    } else {
        d.sources
            .iter()
            .enumerate()
            .map(|(n, s)| material(n, &s.name, &s.text))
            .collect()
    };
    let product = studio::LocalPoster
        .render(title, &inputs)
        .map_err(|_| MISSING)?;
    if product.mime != "image/svg+xml" || product.bytes.len() > 65536 {
        return Err(INVALID);
    }
    let output = String::from_utf8(product.bytes).map_err(|_| INVALID)?;
    let evidence = format!("{ID} · 800 × 500 · 已核对标题与 {} 份文本文件名，无图片。仅生成 SVG 文本，未渲染。插件包 SHA-256 {package}",d.sources.len());
    Ok(Output {
        output,
        filename: "poster.svg".into(),
        evidence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_proto::local_tasks::criterion;
    use serde_json::json;
    const TITLE: &str = "ERR_POSTER_TITLE";
    const SOURCES: &str = "ERR_POSTER_SOURCES";
    fn draft(goal: &str, files: &[&str]) -> Draft {
        let sources = files
            .iter()
            .map(|name| json!({"name":name,"text":"机密正文不会出现在海报中"}))
            .collect::<Vec<_>>();
        serde_json::from_value(
            json!({"space":"a".repeat(32),"id":"b".repeat(32),"session":"c".repeat(32),
            "revision":1,"generation":1,"mode":"work","goal":goal,"policy":2,"executor":"poster",
            "action":if files.is_empty(){"checklist"}else{"report"},"sources":sources}),
        )
        .unwrap()
    }
    #[test]
    fn plugin_uses_escaped_text_metadata_only() {
        let title = draft("制作海报：夏日 & 海岸", &[]);
        assert!(criterion(&title).unwrap().contains("夏日 & 海岸"));
        let first = render(&title).unwrap();
        assert_eq!(first.filename, "poster.svg");
        assert!(first.output.contains("夏日 &amp; 海岸") && first.output.contains("本机排版"));
        let selected = draft("海报：<script>", &["a.txt", "b.md"]);
        let card = render(&selected).unwrap();
        assert!(card.output.contains("&lt;script&gt;"));
        assert!(card.output.contains("a.txt  ·  b.md"));
        assert!(
            !card.output.contains("机密正文")
                && !card.output.contains("<script")
                && !card.output.contains("<image")
        );
        assert_eq!(render(&selected).unwrap().output, card.output);
    }
    #[test]
    fn no_clipping_or_silent_attachment_loss() {
        for goal in [
            "制作海报：",
            "海报：1234567890123",
            "多行\n标题",
            "无效\u{ffff}字符",
        ] {
            assert_eq!(criterion(&draft(goal, &[])), Err(TITLE))
        }
        for files in [
            &["a.txt", "poster.PNG"],
            &["foo.svg", "b.md"],
            &["0123456789012345.md", "123456789012345.md"],
        ] {
            assert_eq!(criterion(&draft("海报：例子", files)), Err(SOURCES))
        }
        let mut message = draft("海报：例子", &[]);
        message.delivery = Some("message".into());
        assert_eq!(criterion(&message), Err(INVALID))
    }
}
