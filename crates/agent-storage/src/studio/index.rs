//! All selected project files and their canvas placement commit together.
use super::*;

pub(super) fn attach(
    tx: &rusqlite::Transaction<'_>,
    board: i64,
    revision: i64,
    files: Vec<IndexedFile>,
) -> Result<Vec<i64>> {
    let mut scene = get_scene(tx, board, revision)?;
    let existing = scene.nodes.len();
    if !(1..=4).contains(&files.len())
        || existing + files.len() > 250
        || !valid_project_paths(files.iter().map(|f| f.path.as_str()))
        || files.iter().any(|f| !valid_project_text(&f.text, &f.hash))
    {
        return Err(Error::Invalid);
    }

    let left = scene
        .nodes
        .iter()
        .map(|n| n.x)
        .reduce(f64::max)
        .map_or(0., |x| x + 355.);
    let owner_space = board_space(tx, board)?;
    let mut ids = Vec::with_capacity(files.len());
    for (i, file) in files.into_iter().enumerate() {
        let id = insert_product(
            tx,
            Product {
                name: file.path,
                mime: "text/plain".into(),
                bytes: file.text.into_bytes(),
            },
            "import",
            None,
        )?;
        tag_asset(tx, id, None, owner_space.clone())?;
        scene.nodes.push(Node {
            id,
            x: left + 355. * (i / 2) as f64,
            y: 270. * (i % 2) as f64,
            group: None,
        });
        ids.push(id);
    }
    let mut view = fit(&scene.nodes);
    if view.0 <= 0.15 {
        view = fit(&scene.nodes[existing..]);
    }
    (scene.zoom, scene.x, scene.y) = view;
    save(tx, board, revision, &scene)?;
    Ok(ids)
}

// Match the desktop's fitScene dimensions and focus newly added cards when
// fitting every node would place them outside the minimum-zoom viewport.
fn fit(nodes: &[Node]) -> (f64, f64, f64) {
    let (mut left, mut right) = (nodes[0].x, nodes[0].x);
    let (mut top, mut bottom) = (nodes[0].y, nodes[0].y);
    for n in nodes {
        left = left.min(n.x);
        right = right.max(n.x);
        top = top.min(n.y);
        bottom = bottom.max(n.y);
    }
    right += 310.;
    bottom += 231.;
    let zoom = (690. / (right - left))
        .min(540. / (bottom - top))
        .clamp(0.15, 1.);
    (
        zoom,
        (340. - (left + right) / 2.) * zoom,
        (265. - (top + bottom) / 2.) * zoom,
    )
}
