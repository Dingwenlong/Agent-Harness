//! Owner-local profile. The home space anchors the foreign keys, not the scope.
//! "personal" cannot be a session ID. Only the two typed defaults may cross
//! into a local task. Notes stay out of session memory, FTS and outbound data.
use super::*;

const MAX_REVISION: i64 = (1 << 53) - 1; // Number.MAX_SAFE_INTEGER in the renderer.

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Read {},
    Save(Profile),
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    revision: i64,
    // An omitted field must not silently clear a saved preference.
    #[serde(deserialize_with = "Option::deserialize")]
    verbosity: Option<Preference>,
    #[serde(deserialize_with = "Option::deserialize")]
    format: Option<Preference>,
    items: Vec<Item>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Item {
    id: String,
    text: String,
}

impl Profile {
    fn validate(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        if !(0..=MAX_REVISION).contains(&self.revision)
            || self.verbosity.is_some_and(|v| v.slot() != "verbosity")
            || self.format.is_some_and(|f| f.slot() != "format")
            || self.items.len() > 32
            || self.items.iter().any(|item| {
                !valid_id(&item.id)
                    || !ids.insert(&item.id)
                    || item.text.trim().is_empty()
                    || item.text.chars().count() > 240
                    || item.text.chars().any(char::is_control)
            })
        {
            return Err(INVALID);
        }
        Ok(())
    }
}

fn profile_id(owner: &str) -> String {
    digest(&("personal.profile.v1", owner))
}

fn current(db: &Connection, owner: &str, space: &str) -> Result<Profile> {
    let row = db
        .query_row(
            "SELECT value_json,value_hash,revision,scope_json,
            scope_id='personal' AND slot_key='profile' AND origin='explicit_default'
            AND privacy_mode='local_only' AND is_head=1 AND state='current'
            AND deleted_at_ms IS NULL AND search_tokens='' AND profile_revision=revision
         FROM memories WHERE owner_id=? AND space_id=? AND memory_id=?
         ORDER BY revision DESC LIMIT 1",
            params![owner, space, profile_id(owner)],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db_error)?;
    let Some((body, hash, revision, stored_scope, valid)) = row else {
        return Ok(Profile::default());
    };
    let profile: Profile = serde_json::from_str(&body).map_err(|_| DENIED)?;
    if !valid
        || profile.revision != revision
        || profile.validate().is_err()
        || digest(&profile) != hash
        || record::parse(&stored_scope)? != scope(owner, space, json!([]))
    {
        return Err(DENIED);
    }
    Ok(profile)
}

fn append(db: &Connection, owner: &str, space: &str, profile: &Profile) -> Result<()> {
    let id = profile_id(owner);
    let revision = profile.revision;
    let previous = (revision > 1).then_some(revision - 1);
    if let Some(old) = previous {
        let changed = db
            .execute(
                "UPDATE memories SET is_head=0 WHERE owner_id=? AND space_id=? AND memory_id=?
             AND scope_id='personal' AND revision=? AND is_head=1",
                params![owner, space, id, old],
            )
            .map_err(db_error)?;
        if changed != 1 {
            return Err(REVISION);
        }
    }
    let op = digest(&(&id, revision));
    let local = scope(owner, space, json!([])).to_string();
    let metadata = json!({"revision":revision});
    db.execute(
        "INSERT INTO feedback_events
            (owner_id,space_id,event_id,event_type,payload_json,privacy_mode,scope_json)
         VALUES(?,?,?,'personal.saved',?,'local_only',?)",
        params![owner, space, op, metadata.to_string(), local],
    )
    .map_err(db_error)?;
    db.execute(
        "INSERT INTO memories(owner_id,space_id,memory_id,scope_id,slot_key,value_json,value_hash,
            origin,source_event_id,profile_revision,is_head,state,privacy_mode,scope_json,
            revision,base_revision,operation_id,origin_device_id)
         VALUES(?1,?2,?3,'personal','profile',?4,?5,'explicit_default',?6,?7,1,'current',
            'local_only',?8,?7,?9,?6,?10)",
        params![
            owner,
            space,
            id,
            json!(profile).to_string(),
            digest(profile),
            op,
            revision,
            local,
            previous,
            digest(&(owner, "device"))
        ],
    )
    .map_err(db_error)?;
    event(
        db,
        owner,
        space,
        None,
        &format!("personal.saved.{op}"),
        metadata,
    )
}

impl Store {
    pub fn personal_memory(&mut self, input: Value) -> Result<Value> {
        let cmd: Command = serde_json::from_value(input).map_err(|_| INVALID)?;
        let owner = &self.owner;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let space = home(&tx, owner)?;
        let existing = current(&tx, owner, &space)?;
        let result = match cmd {
            Command::Read {} => existing,
            Command::Save(mut next) => {
                for item in &mut next.items {
                    // Reject control characters even at the edge before trimming.
                    if item.text.encode_utf16().count() > 480
                        || item.text.chars().any(char::is_control)
                    {
                        return Err(INVALID);
                    }
                    item.text = item
                        .text
                        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                        .to_owned();
                }
                next.validate()?;
                if next.revision != existing.revision {
                    return Err(REVISION);
                }
                if next.revision == MAX_REVISION {
                    return Err(INVALID);
                }
                next.revision += 1;
                append(&tx, owner, &space, &next)?;
                next
            }
        };
        tx.commit().map_err(db_error)?;
        Ok(json!(result))
    }
}

impl MemoryPort<'_> {
    pub(super) fn personal_defaults(&self, entries: &[Entry]) -> Result<Vec<Preference>> {
        Ok(self.personal_defaults_versioned(entries)?.0)
    }
    pub(super) fn personal_defaults_versioned(
        &self,
        entries: &[Entry],
    ) -> Result<(Vec<Preference>, i64)> {
        let p = current(self.db, self.owner, &home(self.db, self.owner)?)?;
        Ok((
            [p.verbosity, p.format]
                .into_iter()
                .flatten()
                .filter(|v| {
                    !entries
                        .iter()
                        .any(|e| e.active() && e.value.slot() == v.slot())
                })
                .collect(),
            p.revision,
        ))
    }
}
