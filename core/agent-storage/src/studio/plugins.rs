//! Fixed packages have independent switches and one workspace-local catalog generation.
use super::*;

pub(super) fn install(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS job_plugins(
        job INTEGER PRIMARY KEY REFERENCES jobs(id), binding TEXT NOT NULL CHECK(json_valid(binding))
    ) STRICT;
    INSERT OR IGNORE INTO preferences(k,v) VALUES('plugin_epoch',random());").map_err(db)?;
    let version: Option<i64> = c
        .query_row(
            "SELECT v FROM preferences WHERE k='plugin_schema'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(db)?;
    match version {
        None => {
            // Validate the legacy preference before publishing either new state row.
            let legacy: i64 = c
                .query_row("SELECT v FROM preferences WHERE k='inspect'", [], |r| {
                    r.get(0)
                })
                .map_err(db)?;
            if !matches!(legacy, 0 | 1) {
                return Err(Error::Invalid);
            }
            c.execute_batch(
                "CREATE TABLE plugin_states(
                id TEXT PRIMARY KEY, enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
                schema_version INTEGER NOT NULL CHECK(schema_version>0)
            ) STRICT;",
            )
            .map_err(db)?;
            c.execute(
                "INSERT INTO plugin_states VALUES(?,?,1),(?,1,1)",
                params![INSPECTOR_ID, legacy, POSTER_ID],
            )
            .map_err(db)?;
            c.execute_batch(
                "UPDATE preferences SET v=random() WHERE k='plugin_epoch';
                INSERT INTO preferences VALUES('plugin_schema',2),('model_source',0);",
            )
            .map_err(db)?;
        }
        Some(2) => (),
        _ => return Err(Error::Invalid),
    }
    Ok(())
}

pub(super) fn generation(c: &Connection) -> Result<i64> {
    c.query_row(
        "SELECT v FROM preferences WHERE k='plugin_epoch'",
        [],
        |r| r.get(0),
    )
    .map_err(db)
}

pub(super) fn enabled(c: &Connection, id: &str) -> Result<bool> {
    // Unsupported private state disables only that package.
    c.query_row(
        "SELECT enabled=1 AND schema_version=1 FROM plugin_states WHERE id=?",
        [id],
        |r| r.get(0),
    )
    .optional()
    .map_err(db)
    .map(|v| v.unwrap_or(false))
}

pub(super) fn status(c: &Connection, packages: &PluginPackages) -> Result<(bool, bool, String)> {
    let inspect = enabled(c, INSPECTOR_ID)?;
    let poster = enabled(c, POSTER_ID)?;
    Ok((
        inspect,
        poster,
        digest(&(packages, generation(c)?, inspect, poster)),
    ))
}

pub(super) fn set(c: &Connection, id: &str, value: bool) -> Result<()> {
    if !matches!(id, INSPECTOR_ID | POSTER_ID) {
        return Err(Error::Denied);
    }
    if enabled(c, id)? != value {
        if c.execute(
            "UPDATE plugin_states SET enabled=? WHERE id=? AND schema_version=1",
            params![value, id],
        )
        .map_err(db)?
            != 1
        {
            return Err(Error::Denied);
        }
        if id == INSPECTOR_ID {
            c.execute("UPDATE preferences SET v=? WHERE k='inspect'", [value])
                .map_err(db)?;
        }
        c.execute(
            "UPDATE preferences SET v=random() WHERE k='plugin_epoch'",
            [],
        )
        .map_err(db)?;
    }
    Ok(())
}

fn resolve(
    c: &Connection,
    packages: &PluginPackages,
    tool: &str,
    board: i64,
    task_mode: TaskMode,
) -> Result<Option<ToolBinding>> {
    if task_mode != TaskMode::Work {
        return Ok(None);
    }
    let (inspect, poster, revision) = status(c, packages)?;
    let package = match tool {
        INSPECT_TOOL if inspect => &packages.inspect,
        POSTER_TOOL if poster => &packages.poster,
        _ => return Ok(None),
    };
    let board_revision = c
        .query_row("SELECT revision FROM boards WHERE id=?", [board], |r| {
            r.get(0)
        })
        .optional()
        .map_err(db)?
        .ok_or(Error::Stale)?;
    Ok(Some(ToolBinding {
        tool: tool.into(),
        package: package.clone(),
        scope: digest(&(
            generation(c)?,
            tool,
            package,
            board,
            board_revision,
            task_mode,
        )),
        revision,
        board,
        board_revision,
        task_mode,
    }))
}

pub(super) fn validate(
    c: &Connection,
    packages: &PluginPackages,
    binding: &ToolBinding,
) -> Result<()> {
    let current = resolve(c, packages, &binding.tool, binding.board, binding.task_mode)?
        .ok_or(Error::Denied)?;
    if &current != binding {
        return Err(Error::Stale);
    }
    Ok(())
}

impl Studio {
    pub fn has_job(&self, key: &str) -> Result<bool> {
        self.0
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE operation=?)",
                [key],
                |r| r.get(0),
            )
            .map_err(db)
    }
    pub fn plugin_status(&self, packages: &PluginPackages) -> Result<(bool, bool, String)> {
        status(&self.0, packages)
    }
    pub fn resolve_tool(
        &self,
        packages: &PluginPackages,
        tool: &str,
        board: i64,
        mode: TaskMode,
    ) -> Result<Option<ToolBinding>> {
        resolve(&self.0, packages, tool, board, mode)
    }
    pub fn validate_tool(&self, packages: &PluginPackages, binding: &ToolBinding) -> Result<()> {
        validate(&self.0, packages, binding)
    }

    /// Resolve permission, board revision and immutable metadata in one read
    /// snapshot. No body, excerpt, image or artifact crosses this boundary.
    pub fn inspect_metadata(
        &mut self,
        packages: &PluginPackages,
        binding: &ToolBinding,
        inputs: &[i64],
    ) -> Result<Vec<Material>> {
        if binding.tool != INSPECT_TOOL || !(1..=8).contains(&inputs.len()) {
            return Err(Error::Denied);
        }
        let tx = self.0.transaction().map_err(db)?;
        validate(&tx, packages, binding)?;
        let scene = get_scene(&tx, binding.board, binding.board_revision)?;
        let mut seen = HashSet::new();
        let mut items = Vec::with_capacity(inputs.len());
        for &id in inputs {
            if id <= 0 || !seen.insert(id) || !scene.nodes.iter().any(|node| node.id == id) {
                return Err(Error::Denied);
            }
            let item = tx
                .query_row(
                    "SELECT name,version,mime,length(bytes),hash FROM assets
                     WHERE id=? AND origin IN ('sample','import','note')",
                    [id],
                    |r| {
                        Ok(Material {
                            id,
                            name: r.get(0)?,
                            version: r.get(1)?,
                            mime: r.get(2)?,
                            bytes: r.get(3)?,
                            hash: r.get(4)?,
                            text: None,
                            raster_base64: None,
                        })
                    },
                )
                .optional()
                .map_err(db)?
                .ok_or(Error::Denied)?;
            items.push(item);
        }
        tx.commit().map_err(db)?;
        Ok(items)
    }

    pub fn model_source(&self) -> Result<ModelSource> {
        let raw: i64 = self
            .0
            .query_row(
                "SELECT v FROM preferences WHERE k='model_source'",
                [],
                |r| r.get(0),
            )
            .map_err(db)?;
        Ok(match raw {
            0 => ModelSource::Bundled,
            1 => ModelSource::Installed,
            _ => ModelSource::Off,
        })
    }
    pub fn set_model_source(&mut self, source: ModelSource) -> Result<()> {
        let value = match source {
            ModelSource::Bundled => 0,
            ModelSource::Installed => 1,
            ModelSource::Off => 2,
        };
        if self
            .0
            .execute(
                "UPDATE preferences SET v=? WHERE k='model_source' AND NOT EXISTS(
            SELECT 1 FROM chief_runs WHERE state IN ('running','stopping'))",
                [value],
            )
            .map_err(db)?
            != 1
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_preserves_disabled_legacy_settings_and_rejects_bad_input() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE preferences(k TEXT PRIMARY KEY,v INTEGER NOT NULL) STRICT;
            INSERT INTO preferences VALUES('inspect',9);",
        )
        .unwrap();
        {
            let tx = c.transaction().unwrap();
            assert!(install(&tx).is_err());
        }
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM preferences", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        c.execute("UPDATE preferences SET v=0", []).unwrap();
        install(&c).unwrap();
        let epoch = generation(&c).unwrap();
        install(&c).unwrap();
        assert_eq!(epoch, generation(&c).unwrap());
        assert!(!enabled(&c, INSPECTOR_ID).unwrap());
        assert!(enabled(&c, POSTER_ID).unwrap());
        c.execute(
            "UPDATE plugin_states SET schema_version=2 WHERE id=?",
            [POSTER_ID],
        )
        .unwrap();
        assert!(!enabled(&c, POSTER_ID).unwrap());
        assert_eq!(set(&c, POSTER_ID, true), Err(Error::Denied));
    }
}
