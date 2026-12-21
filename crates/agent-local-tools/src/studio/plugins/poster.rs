use super::super::{escape, print, PosterPort};
use agent_proto::{
    workspace::{Material, Product},
    Error, Result,
};
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimitsBuilder};

pub(super) const BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/layout.wasm"));

fn invoke(bytes: &[u8], chars: i32) -> Result<i32> {
    if bytes.len() > 16384 || !(1..=12).contains(&chars) {
        return Err(Error::Invalid);
    }
    let mut config = Config::default();
    config.consume_fuel(true);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, bytes).map_err(|_| Error::Invalid)?;
    if module.imports().next().is_some() || module.exports().count() != 1 {
        return Err(Error::Denied);
    }
    let limits = StoreLimitsBuilder::new()
        .instances(1)
        .memories(0)
        .memory_size(0)
        .tables(0)
        .trap_on_grow_failure(true)
        .build();
    let mut store = Store::new(&engine, limits);
    store.limiter(|s| s);
    store.set_fuel(4096).map_err(|_| Error::Budget)?;
    let instance = Linker::new(&engine)
        .instantiate(&mut store, &module)
        .map_err(|_| Error::Denied)?
        .ensure_no_start(&mut store)
        .map_err(|_| Error::Denied)?;
    let size = instance
        .get_typed_func::<i32, i32>(&store, "layout")
        .map_err(|_| Error::Invalid)?
        .call(&mut store, chars)
        .map_err(|_| Error::Budget)?;
    if !(48..=96).contains(&size) || size * chars > 700 {
        return Err(Error::Invalid);
    }
    Ok(size)
}

pub(crate) fn layout(title: &str) -> Result<i32> {
    invoke(BYTES, title.chars().take(13).count() as i32)
}

/// Opaque result of a metered layout pass. A caller cannot supply a size
/// or change the title between the validation and the rendering phases.
pub struct PreparedLayout {
    title: String,
    size: i32,
}
impl PreparedLayout {
    pub fn new(title: &str) -> Result<Self> {
        Ok(Self {
            title: title.to_owned(),
            size: layout(title)?,
        })
    }
    pub fn render(&self, title: &str, materials: &[Material]) -> Result<Product> {
        if title != self.title {
            return Err(Error::Stale);
        }
        render(title, materials, self.size)
    }
}

pub struct LocalPoster;

impl PosterPort for LocalPoster {
    fn render(&self, title: &str, materials: &[Material]) -> Result<Product> {
        render(title, materials, layout(title)?)
    }
}

pub(crate) fn render(title: &str, materials: &[Material], size: i32) -> Result<Product> {
    let first = materials.first().ok_or(Error::Invalid)?;
    if title.chars().count() > 12 {
        return Err(Error::Invalid);
    }
    let labels = materials
        .iter()
        .map(|m| m.name.as_str())
        .collect::<Vec<_>>()
        .join("  ·  ");
    let Some((mime, data)) = materials
        .iter()
        .find_map(|m| m.raster_base64.as_ref().map(|data| (m.mime.as_str(), data)))
    else {
        return Ok(print(
            title,
            &labels,
            first.hash.as_bytes().first().ok_or(Error::Invalid)? % 2 == 1,
            size,
        ));
    };
    if !matches!(mime, "image/png" | "image/jpeg" | "image/webp")
        || !data
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c))
    {
        return Err(Error::Invalid);
    }
    let header = escape(title);
    let detail = escape(&labels.chars().take(35).collect::<String>());
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="500" viewBox="0 0 800 500">
        <defs><linearGradient id="shade" x1="0" x2="0" y1="0" y2="1">
        <stop offset=".15" stop-color="#0b182c" stop-opacity="0"/><stop offset="1" stop-color="#0b182c" stop-opacity=".95"/></linearGradient></defs>
        <rect width="800" height="500" fill="#1a3461"/>
        <image width="800" height="500" preserveAspectRatio="xMidYMid slice" href="data:{mime};base64,{data}"/>
        <rect width="800" height="500" fill="url(#shade)"/>
        <g font-family="Segoe UI, Microsoft YaHei, sans-serif" fill="white">
        <path d="M46 294h68" stroke="#9bede0" stroke-width="7"/>
        <text x="42" y="391" font-size="{size}" font-weight="700">{header}</text>
        <text x="46" y="450" font-size="19">{detail}</text></g></svg>"##
    );
    Ok(Product {
        name: format!("{title}.svg"),
        mime: "image/svg+xml".into(),
        bytes: svg.into_bytes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn guest(prefix: &str, body: &str) -> Result<i32> {
        let bytes = wat::parse_str(format!(
            r#"(module {prefix} (func (export "layout") (param i32) (result i32) {body}))"#
        ))
        .unwrap();
        invoke(&bytes, 6)
    }
    #[test]
    fn import_start_memory_and_fuel_are_bounded() {
        assert_eq!(
            guest(r#"(import "env" "read" (func))"#, "i32.const 64"),
            Err(Error::Denied)
        );
        assert!(guest("(memory 1)", "i32.const 64").is_err());
        assert!(guest("(func $s) (start $s)", "i32.const 64").is_err());
        assert_eq!(guest("", "(loop $l br $l) unreachable"), Err(Error::Budget));
        assert_eq!(guest("", "i32.const 150"), Err(Error::Invalid));
        assert_eq!(layout("十二个字排成一行试一试啊"), Ok(56));
        assert_eq!(layout("短标题"), Ok(96));
    }
}
