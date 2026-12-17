use super::{db, list};
use agent_proto::{
    workspace::{AtomDecision, AtomDraft, Citation},
    Error, Result,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) fn install(tx: &Connection) -> Result<()> {
    let installed: Option<i64> = tx
        .query_row(
            "SELECT v FROM preferences WHERE k='knowledge_schema'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(db)?;
    match installed {
        None => tx
            .execute_batch(include_str!("../../migrations/studio-knowledge-001.sql"))
            .map_err(db),
        Some(1) => Ok(()),
        _ => Err(Error::Invalid),
    }
}

pub(super) fn snapshot(tx: &Connection) -> Result<Vec<Value>> {
    list(
        tx,
        "SELECT json_object(
        'id',id,'board',board,'name',name,'version',version,'previous',previous,
        'kind',kind,'aliases',json(aliases),'body',body,'source',source,'quote',quote,
        'requires',requires,'state',state,'fresh',fresh,'created',created,'reviewed',reviewed,
        'uses',(SELECT count(*) FROM job_knowledge WHERE atom=k.id))
        FROM knowledge_status k ORDER BY id DESC",
    )
}

fn key(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn valid_label(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control)
}

pub(super) fn propose(tx: &Connection, board: i64, d: AtomDraft) -> Result<i64> {
    let name_key = key(&d.name);
    let mut unique = HashSet::from([name_key.clone()]);
    if !valid_label(&d.name)
        || d.aliases.len() > 12
        || d.aliases
            .iter()
            .any(|a| !valid_label(a) || !unique.insert(key(a)))
        || d.body.trim().is_empty()
        || d.body.chars().count() > 2400
        || d.body.contains('\0')
        || d.quote.trim().is_empty()
        || d.quote.chars().count() > 2400
    {
        return Err(Error::Invalid);
    }
    // The renderer can propose a summary, but cannot invent the quoted source.
    let valid:bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM assets s WHERE s.id=?1 AND instr(replace(s.body,char(13)||char(10),char(10)),?2)>0
         AND NOT EXISTS(SELECT 1 FROM assets newer WHERE newer.series=s.series AND newer.version>s.version)
         AND (s.origin!='output' OR EXISTS(SELECT 1 FROM jobs WHERE output=s.id AND state='accepted')))",
         params![d.source,d.quote],|r|r.get(0)
    ).map_err(db)?;
    if !valid {
        return Err(Error::Invalid);
    }
    let (last,current,pending):(i64,Option<i64>,i64)=tx.query_row(
        "SELECT coalesce(max(version),0),max(id) FILTER(WHERE state='active'),count(*) FILTER(WHERE state='candidate')
         FROM knowledge_atoms WHERE board=? AND name_key=?",
        params![board,name_key],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))
    ).map_err(db)?;
    if d.previous != current || pending != 0 {
        return Err(Error::NeedsReview);
    }
    if let Some(id) = d.requires {
        let ok:bool=tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM knowledge_status WHERE board=? AND id=? AND state='active'
             AND fresh AND requires IS NULL AND name_key!=?)",
            params![board,id,name_key],|r|r.get(0)
        ).map_err(db)?;
        if !ok {
            return Err(Error::Denied);
        }
    }
    tx.execute("INSERT INTO knowledge_atoms(board,name,name_key,version,previous,kind,aliases,body,source,quote,requires,state)
        VALUES(?,?,?,?,?,?,?,?,?,?,?,'candidate')",
        params![board,d.name.trim(),name_key,last+1,current,json!(d.kind).as_str(),json!(d.aliases).to_string(),
            d.body.trim(),d.source,d.quote,d.requires]).map_err(db)?;
    Ok(tx.last_insert_rowid())
}

pub(super) fn review(tx: &Connection, board: i64, id: i64, decision: AtomDecision) -> Result<()> {
    let (expected, next) = match decision {
        AtomDecision::Approve => {
            let previous:Option<i64>=tx.query_row(
                "SELECT previous FROM knowledge_status WHERE board=? AND id=? AND state='candidate' AND fresh",
                params![board,id],|r|r.get(0)
            ).optional().map_err(db)?.ok_or(Error::Stale)?;
            if let Some(old) = previous {
                if tx.execute("UPDATE knowledge_atoms SET state='superseded' WHERE board=? AND id=? AND state='active'",
                    params![board,old]).map_err(db)?!=1 {return Err(Error::Stale)}
            }
            ("candidate", "active")
        }
        AtomDecision::Reject => ("candidate", "rejected"),
        AtomDecision::Retire => ("active", "retired"),
    };
    if tx.execute("UPDATE knowledge_atoms SET state=?,reviewed=coalesce(reviewed,CAST(unixepoch('subsec')*1000 AS INTEGER))
        WHERE board=? AND id=? AND state=?",params![next,board,id,expected]).map_err(db)?!=1 {
        return Err(Error::Stale);
    }
    Ok(())
}

/// An explicit list is required even for a related rule. Never expand the user's selection silently.
pub(super) fn resolve(tx: &Connection, board: i64, ids: &[i64]) -> Result<Vec<Citation>> {
    if ids.len() > 16 || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err(Error::Invalid);
    }
    ids.iter().map(|&id|{
        let (citation,parent):(Citation,Option<i64>)=tx.query_row(
            "SELECT k.name,k.version,k.body,s.name,s.version,k.requires FROM knowledge_status k
             JOIN assets s ON s.id=k.source WHERE k.id=? AND k.board=? AND k.state='active' AND k.fresh",
            params![id,board],|r|Ok((Citation{id,name:r.get(0)?,version:r.get(1)?,body:r.get(2)?,source:r.get(3)?,
                source_version:r.get(4)?},r.get(5)?))
        ).optional().map_err(db)?.ok_or(Error::Denied)?;
        if parent.is_some_and(|p|!ids.contains(&p)) {return Err(Error::Denied)}
        Ok(citation)
    }).collect()
}
