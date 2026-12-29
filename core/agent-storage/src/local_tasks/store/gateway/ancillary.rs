//! Non-authority writes have their own object CAS. No grant or revision is
//! manufactured when importing a draft, pinning a card or deleting a board.
use super::*;
fn package(kind: &str) -> bool {
    matches!(kind, "skills" | "tools")
}
impl Gateway<'_> {
    fn board(&self, v: &Value, deleted: bool) -> Result<()> {
        let board = number(v, "board")?;
        let library = field(v, "library")?;
        ensure(board > 0 && hex(library, 64))?;
        let q = json!({"mode":if deleted{"deleted"}else{"board"},"board":board});
        let row = self
            .tasks
            .query_row("SELECT directory_source(?)", [q.to_string()], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|_| STALE)?;
        let target: Value = serde_json::from_str(&row).map_err(|_| STALE)?;
        ensure(target["library"] == library)?;
        if deleted {
            return ensure(target["deleted"] == true);
        }
        ensure(
            target["space"] == self.space
                || (target.get("space") == Some(&Value::Null)
                    && project_id(self.owner) == self.space),
        )
    }
    pub(super) fn ancillary(&self, dir: &Connection, v: &Value) -> Result<Value> {
        let s = self.scope.as_str();
        let action = field(v, "action")?;
        let board = matches!(
            action,
            "board.begin" | "board.finish" | "saveLayout" | "layout"
        );
        let mut rev = 0i64;
        let mut layout = json!({"cards":[],"folded":[]});
        let mut id = 0;
        let mut lib = "";
        if board {
            self.board(v, action == "board.finish")?;
            lib = field(v, "library")?;
            id = number(v, "board")?;
            if let Some((n,raw))=dir.query_row("SELECT revision,layout FROM board_links WHERE scope=? AND library=? AND board=?",
                params![s,lib,id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).optional().map_err(db_error)?{
                rev=n;
                layout=serde_json::from_str(&raw).map_err(|_|STALE)?;
                ensure(layout.is_object())?;
            }
            if action != "board.finish" {
                ensure(!dir.query_row("SELECT EXISTS(SELECT 1 FROM dir3_quarantine WHERE scope=? AND library=? AND board=?)",
                    params![s,lib,id],|r|r.get::<_,bool>(0)).map_err(db_error)?)?;
            }
        }
        if !action.starts_with("board.") {
            transition::enabled(self.tasks, self.owner, self.space)?;
        }
        if action == "layout" {
            exact(v, &["action", "revision", "board", "library"])?;
            layout["revision"] = json!(rev);
            return Ok(layout);
        }
        if action == "draft" {
            exact(v, &["action", "revision", "id"])?;
            let content: String = dir
                .query_row(
                    "SELECT content FROM package_drafts WHERE scope=? AND id=?",
                    [s, field(v, "id")?],
                    |r| r.get(0),
                )
                .map_err(|_| STALE)?;
            return Ok(json!({"content":content}));
        }
        let op = field(v, "operation")?;
        ensure(valid_id(op))?;
        let writer = self.writer()?;
        let db = Transaction::new_unchecked(&writer.db, TransactionBehavior::Immediate)
            .map_err(db_error)?;
        ensure(registry::revision(&db, s)? == number(v, "revision")?)?;
        match action {
            "retain" => {
                exact(
                    v,
                    &[
                        "action",
                        "revision",
                        "operation",
                        "id",
                        "kind",
                        "slug",
                        "version",
                        "content",
                    ],
                )?;
                let content = field(v, "content")?;
                let key = field(v, "id")?;
                ensure(
                    content.len() <= 1024 * 1024
                        && valid_id(key)
                        && package(field(v, "kind")?)
                        && field(v, "slug")?.len() <= 80
                        && field(v, "version")?.len() <= 64,
                )?;
                let draft: Value = serde_json::from_str(content).map_err(|_| INVALID)?;
                ensure(
                    ["kind", "slug", "version"]
                        .iter()
                        .all(|k| draft["draft"][k] == v[k]),
                )?;
                ensure(
                    db.query_row(
                        "SELECT count(*)<32 FROM package_drafts WHERE scope=?",
                        [s],
                        |r| r.get(0),
                    )
                    .map_err(db_error)?,
                )?;
                db.execute(
                    "INSERT INTO package_drafts VALUES(?,?,?,?,?,?)",
                    [
                        s,
                        key,
                        field(v, "kind")?,
                        field(v, "slug")?,
                        field(v, "version")?,
                        content,
                    ],
                )
                .map_err(db_error)?;
            }
            "discard" => {
                exact(v, &["action", "revision", "operation", "id"])?;
                ensure(
                    db.execute(
                        "DELETE FROM package_drafts WHERE scope=? AND id=?",
                        [s, field(v, "id")?],
                    )
                    .map_err(db_error)?
                        == 1,
                )?;
            }
            "saveLayout" => {
                exact(
                    v,
                    &[
                        "action",
                        "revision",
                        "operation",
                        "library",
                        "board",
                        "layout",
                    ],
                )?;
                let next = &v["layout"];
                exact(next, &["revision", "cards", "folded"])?;
                ensure(number(next, "revision")? == rev)?;
                let cards = next["cards"]
                    .as_array()
                    .filter(|a| a.len() <= 64)
                    .ok_or(INVALID)?;
                let folded = next["folded"]
                    .as_array()
                    .filter(|a| a.len() <= 2)
                    .ok_or(INVALID)?;
                ensure(folded.iter().all(|k| k.as_str().is_some_and(package)))?;
                let mut seen = BTreeSet::new();
                for c in cards {
                    exact(c, &["key", "digest", "grant"])?;
                    let key = field(c, "key")?;
                    let r = self.live(key)?;
                    ensure(
                        seen.insert(key)
                            && r["revision"] == c["grant"]
                            && r["digest"] == c["digest"]
                            && package(field(&r, "kind")?),
                    )?;
                }
                let data = json!({"cards":cards,"folded":folded}).to_string();
                ensure(db.execute("INSERT INTO board_links VALUES(?,?,?,?,?) ON CONFLICT(scope,library,board)
                  DO UPDATE SET revision=excluded.revision,layout=excluded.layout WHERE board_links.revision=excluded.revision-1",
                  params![s,lib,id,rev+1,data]).map_err(db_error)?==1)?;
            }
            "board.begin" | "board.finish" => {
                exact(v, &["action", "revision", "operation", "library", "board"])?;
                if action == "board.begin" {
                    db.execute(
                        "INSERT INTO dir3_quarantine VALUES(?,?,?,?,?)",
                        params![s, lib, id, rev, op],
                    )
                    .map_err(db_error)?;
                } else {
                    ensure(db.execute("DELETE FROM dir3_quarantine WHERE scope=? AND library=? AND board=? AND revision=? AND operation=?",
                      params![s,lib,id,rev,op]).map_err(db_error)?==1)?;
                    db.execute("DELETE FROM board_links WHERE scope=? AND library=? AND board=? AND revision=?",params![s,lib,id,rev]).map_err(db_error)?;
                }
            }
            _ => return Err(INVALID),
        }
        self.verify()?;
        db.commit().map_err(db_error)?;
        Ok(json!({"ok":true}))
    }
}
