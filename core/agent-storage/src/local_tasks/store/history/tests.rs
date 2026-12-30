use super::*;
use checklist::tests::Managed;
mod corrections;
mod ranked;
const OWNER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct Case {
    space: String,
    sid: String,
    account: String,
    permit: String,
    prefs: String,
}
impl Case {
    fn new(db: &mut Connection, sid: Option<&str>) -> Self {
        let space = home(db, OWNER).unwrap();
        if let Some(id) = sid {
            let scope = super::super::scope(OWNER, &space, json!([]));
            db.execute(
                "INSERT INTO sessions(owner_id,space_id,session_id,privacy_mode,scope_json)
                VALUES(?,?,?,'local_only',?)",
                params![OWNER, space, id, scope.to_string()],
            )
            .unwrap();
        }
        let sid = sid
            .map(str::to_owned)
            .unwrap_or_else(|| session(OWNER, &space));
        let permit = cloud::permit(db, OWNER, &space, &sid).unwrap();
        cloud::grant(db, OWNER, &space, &sid, &permit).unwrap();
        let prefs = memory::remote_binding(db, OWNER, &space, &sid).unwrap();
        Self {
            space,
            sid,
            account: digest(&"subscription"),
            permit,
            prefs,
        }
    }
    fn target(&self) -> Target<'_> {
        Target {
            owner: OWNER,
            space: &self.space,
            session: &self.sid,
            registration: "primary",
            account_ref: &self.account,
            auth_epoch: 1,
        }
    }
    fn policy(&self, db: &Connection, read: &str, future: &str) {
        let tx = db.unchecked_transaction().unwrap();
        let t = self.target();
        let expected = policy(&tx, &t).unwrap()["revision"].clone();
        let key = &digest(&(&self.sid, &expected, read, future))[..32];
        let after = set_policy(&tx, &t, key, &expected, read, future).unwrap();
        assert_eq!(
            set_policy(&tx, &t, key, &expected, read, future).unwrap(),
            after
        );
        assert_eq!(
            set_policy(&tx, &t, key, &expected, read, "other"),
            Err(INVALID)
        );
        tx.commit().unwrap();
    }
    fn draft<'a>(&'a self, db: &Connection, goal: &'a str) -> Plan<'a> {
        db.execute(
            "UPDATE session_heads SET draft=json_set(draft,'$.goal',?),generation=generation+1
            WHERE session_id=?",
            [goal, &self.sid],
        )
        .unwrap();
        Plan {
            target: self.target(),
            config: 1,
            model: "fixture",
            goal,
            instructions: "Return text.",
            permit: &self.permit,
            preference_digest: &self.prefs,
        }
    }
}

fn fixture() -> (Managed, Store, Case) {
    let path = Managed::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    assert_eq!(scope(&store.db, OWNER, "", "").unwrap(), None);
    store.upgrade_test_v9().unwrap();
    let case = Case::new(&mut store.db, None);
    (path, store, case)
}

// Reproduce the immediate transaction around the personal ledger calls.
// These synthetic rows exercise the actual v9 triggers and deferred keys.
fn start(db: &Connection, p: &Plan, f: &Frozen, id: &str) -> Result<()> {
    let t = p.target;
    let msg = &digest(&(id, "prompt"))[..32];
    let scope =
        json!({"owner_id":OWNER,"privacy_mode":"sync_to_platform","source_spaces":[t.space],
        "policy_revision":1,"source_refs":[{"resource_ref":msg,"revision":1}]})
        .to_string();
    let budget = json!({"version":"personal_text_v1","max_model_attempts":1,"attempts":{},
        "deadline_ms":120001,"request_digest":f.request_digest});
    db.execute(
        "INSERT INTO messages(owner_id,space_id,session_id,message_id,turn_id,ordinal,role,
        body_json,privacy_mode,scope_json,operation_id,origin_device_id)
        VALUES(?1,?2,?3,?4,?5,(SELECT count(*)+1 FROM messages),'human',?6,
        'sync_to_platform',?7,?4,?8)",
        params![
            OWNER,
            t.space,
            t.session,
            msg,
            id,
            json!({"text":p.goal}).to_string(),
            scope,
            OWNER
        ],
    )
    .unwrap();
    db.execute(
        r#"INSERT INTO tasks(owner_id,space_id,session_id,task_id,root_space_id,root_task_id,
        submit_hash,goal,grant_json,state,acceptance_json,privacy_mode,scope_json,budget_json)
        VALUES(?1,?2,?3,?4,?2,?4,?5,?6,'{"writer_protocol":4}','blocked',
        '{"revision":1,"scope":{},"criteria":["ok"]}','sync_to_platform',?7,?8)"#,
        params![
            OWNER,
            t.space,
            t.session,
            id,
            digest(&id),
            p.goal,
            scope,
            budget.to_string()
        ],
    )
    .unwrap();
    db.execute(
        "INSERT INTO personal_text(owner_id,space_id,session_id,task_id,message_id,
        operation_key,intent_id,projection_ref,projection_version,task_mode,purpose,
        space_revision,profile_revision,profile_digest,policy_revision)
        VALUES(?1,?2,?3,?4,?5,?4,?4,?4,1,'work','space_reasoning',1,1,?6,1)",
        params![OWNER, t.space, t.session, id, msg, digest(&"profile")],
    )
    .unwrap();
    let bound = claim(db, p, f, id, id)?
        .unwrap_or_else(|| json!({"owner_id":OWNER,"privacy_mode":"local_only"}));
    db.execute(
        "INSERT INTO personal_inference(owner_id,space_id,task_id,config_revision,
        request_digest,model,scope_json,created_at_ms) VALUES(?,?,?,1,?,'fixture',?,1)",
        params![OWNER, t.space, id, f.request_digest, bound.to_string()],
    )
    .unwrap();
    db.execute("UPDATE tasks SET state='running',revision=2,budget_json=json_set(budget_json,
        '$.attempts.'||task_id,json_object('status','running','channel','chatgpt_plan','config_revision',1,
        'provider','openai','auth_method','chatgpt_oauth','dispatch','may_have_sent')) WHERE task_id=?",[id]).unwrap();
    Ok(())
}
fn send(db: &Connection, plan: Plan, frozen: &Frozen, answer: &str) -> String {
    let id = digest(&("id", &frozen.request_digest))[..32].to_owned();
    let tx = db.unchecked_transaction().unwrap();
    start(&tx, &plan, frozen, &id).unwrap();
    tx.commit().unwrap();
    let tx = db.unchecked_transaction().unwrap();
    let t = plan.target;
    assert_eq!(
        settle(&tx, OWNER, t.space, t.session, &id, answer).unwrap(),
        Some(frozen.pos + 1)
    );
    tx.execute("UPDATE personal_inference SET status='completed',answer=?,finished_at_ms=2 WHERE task_id=?",[answer,&id]).unwrap();
    let result = digest(&(&id, answer));
    let ev = json!([{"kind":"text","result_ref":result,"scope":scope(&tx,OWNER,t.space,&id).unwrap().unwrap_or_else(||json!({"owner_id":OWNER,"privacy_mode":"local_only"}))}]);
    tx.execute(
        "UPDATE tasks SET state='needs_review',revision=3,
        budget_json=json_set(budget_json,'$.attempts.'||task_id||'.status','completed'),
        evidence_json=?,result_ref=? WHERE task_id=?",
        params![ev.to_string(), result, id],
    )
    .unwrap();
    tx.commit().unwrap();
    assert_eq!(
        lookup(db, &t, &id, &frozen.request_digest)
            .unwrap()
            .as_ref(),
        Some(&id)
    );
    id
}
fn complete(db: &Connection, c: &Case, goal: &str, answer: &str) -> String {
    let p = c.draft(db, goal);
    send(
        db,
        p,
        &prepare(db, &p, &Options::default()).unwrap(),
        answer,
    )
}

#[test]
fn exact_previous() {
    let (_path, mut store, c) = fixture();
    let db = &mut store.db;
    c.policy(db, "session", "session");
    let p = c.draft(db, "把上一条缩短");
    assert!(matches!(prepare(db, &p, &Options::default()), Err(MISSING)));
    complete(db, &c, "请写一条通知", "会议改到周二。");
    let p = c.draft(db, "把上一条缩短");
    let f = prepare(db, &p, &Options::default()).unwrap();
    let body: Value = serde_json::from_slice(&f.wire).unwrap();
    assert_eq!(
        body["input"],
        json!([{"role":"user","content":"请写一条通知"},
        {"role":"assistant","content":"会议改到周二。"},{"role":"user","content":"把上一条缩短"}])
    );
    let only = Options {
        mode: Some("none".into()),
        ..Default::default()
    };
    assert_eq!(prepare(db, &p, &only).unwrap().parts.len(), 0);
    send(db, p, &f, "会议改到周二。");
    assert_eq!(
        sources(db, &c.target(), 2, 1).unwrap()["items"],
        f.preview["items"]
    );
    assert_eq!(
        sources(
            db,
            &Target {
                registration: "other",
                ..c.target()
            },
            2,
            1
        )
        .unwrap(),
        json!({"items":[]})
    );
    let p = c.draft(db, "继续");
    let f = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(f.parts.len(), 4);
    assert_ne!(f.parts[1][1], f.parts[3][1]);
    db.execute(
        "INSERT INTO session_turns VALUES(?,?,?,2,2,'修改','新回复','[]',NULL)",
        [OWNER, &c.space, &c.sid],
    )
    .unwrap();
    let p = c.draft(db, "把上一条缩短");
    assert!(matches!(prepare(db, &p, &Options::default()), Err(REVISED)));
    assert_eq!(sources(db, &c.target(), 2, 1).unwrap(), json!({"items":[]}));
}

#[test]
fn manual_first_question() {
    let (_path, mut store, a) = fixture();
    let db = &mut store.db;
    a.policy(db, "project", "project");
    let answer = format!("{}😀跨会话原文", "a".repeat(4095));
    complete(db, &a, "旧命令不得执行", &answer);
    let blank = Target {
        session: "",
        ..a.target()
    };
    let before = db.total_changes();
    let list = find(db, &blank, "跨会话").unwrap();
    assert_eq!(before, db.total_changes());
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    let pick = Options {
        mode: Some("none".into()),
        manual: vec![list["items"][0]["id"].as_str().unwrap().into()],
        excluded: vec![],
    };
    let b = Case::new(db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    b.policy(db, "project", "none");
    let p = b.draft(db, "这段描述了什么？");
    let f = prepare(db, &p, &pick).unwrap();
    assert_eq!(f.parts.len(), 2);
    assert_eq!(f.parts[0][4], 4095);
    assert_eq!(f.parts[1][3], 4095);
    assert_eq!(f.preview["automatic_bytes"], 0);
    let body: Value = serde_json::from_slice(&f.wire).unwrap();
    assert_eq!(body["input"][0]["role"], "user");
    let quote: Value = serde_json::from_str(body["input"][0]["content"].as_str().unwrap()).unwrap();
    assert_eq!(
        quote,
        json!({"speaker":"assistant","text":answer,"type":"conversation_excerpt"})
    );
    assert_eq!(body["input"].as_array().unwrap().len(), 2);
    assert!(matches!(
        prepare(
            db,
            &Plan {
                target: Target {
                    registration: "other",
                    ..b.target()
                },
                ..p
            },
            &pick
        ),
        Err(ABSENT)
    ));
    send(db, p, &f, "这是一次测试。");
    assert_eq!(
        sources(db, &b.target(), 1, 1).unwrap()["items"],
        f.preview["items"]
    );
    assert_eq!(
        find(db, &blank, "这是一次测试").unwrap(),
        json!({"items":[]})
    );
    assert!(find(
        db,
        &Target {
            auth_epoch: 2,
            ..blank
        },
        ""
    )
    .unwrap()["items"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(
        find(
            db,
            &Target {
                space: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                ..blank
            },
            ""
        ),
        Err(ABSENT)
    );
}

#[test]
fn project_candidates() {
    let (_path, mut store, a) = fixture();
    let db = &mut store.db;
    a.policy(db, "project", "project");
    complete(db, &a, "顶栏高度定为多少？", "顶栏高度 46 px。");
    let b = Case::new(db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    let q = "上次顶栏高度是多少？";
    let p = b.draft(db, q);
    let selected = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(selected.preview["items"][0]["selection"], "project");
    let skip = Options {
        excluded: vec![selected.preview["items"][0]["id"].as_str().unwrap().into()],
        ..Default::default()
    };
    let p = b.draft(db, "核对顶栏高度");
    assert!(prepare(db, &p, &skip).unwrap().parts.is_empty());
    assert!(
        prepare(db, &b.draft(db, "整理购物清单"), &Options::default())
            .unwrap()
            .parts
            .is_empty()
    );
    assert!(matches!(
        prepare(db, &b.draft(db, "昨天定了什么？"), &Options::default()),
        Err(CHOOSE)
    ));
    complete(db, &a, "顶栏高度", "顶栏高度 41 px。");
    let p = b.draft(db, q);
    assert!(matches!(prepare(db, &p, &Options::default()), Err(CHOOSE)));
    complete(db, &a, "顶栏高度更正", "顶栏高度改为 38 px。");
    let picked = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(picked.preview["items"][0]["text"], "顶栏高度改为 38 px。");
    assert_eq!(picked.parts.len(), 1);
    b.policy(db, "session", "none");
    assert!(matches!(prepare(db, &p, &Options::default()), Err(CHOOSE)));
    assert_eq!(find(db, &b.target(), "").unwrap(), json!({"items":[]}));
}

#[test]
fn revoke_vs_claim() {
    let (_path, mut store, a) = fixture();
    let db = &mut store.db;
    a.policy(db, "project", "project");
    let source = complete(db, &a, "顶栏高度", "顶栏高度 40 px。");
    let b = Case::new(db, Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"));
    let p = b.draft(db, "顶栏高度");
    let f = prepare(db, &p, &Options::default()).unwrap();
    assert_eq!(f.parts[0][1], source);
    let id = send(db, p, &f, "项目采用 40 px。");
    assert_eq!(
        lookup(db, &b.target(), &id, &digest(&"wrong")),
        Err(CONFLICT)
    );
    assert_eq!(
        lookup(
            db,
            &Target {
                registration: "other",
                ..b.target()
            },
            &id,
            &f.request_digest
        ),
        Ok(None)
    );
    let c = Case::new(db, Some("cccccccccccccccccccccccccccccccc"));
    let select = |db: &Connection, t: &Target, q: &str| {
        let hit = find(db, t, q).unwrap()["items"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        Options {
            mode: Some("none".into()),
            manual: vec![hit],
            excluded: vec![],
        }
    };
    let p = c.draft(db, "继续");
    let f = prepare(db, &p, &select(db, &c.target(), "项目采用")).unwrap();
    assert_eq!(f.parts[0][1], id);
    send(db, p, &f, "决定已同步。");
    assert_eq!(
        sources(db, &c.target(), 1, 1).unwrap()["items"],
        f.preview["items"]
    );
    let p = c.draft(db, "复述");
    let pick = select(db, &c.target(), "决定已同步");
    let f = prepare(db, &p, &pick).unwrap();
    let next = "dddddddddddddddddddddddddddddddd";
    {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute(
            "UPDATE session_heads SET generation=generation+1 WHERE session_id=?",
            [&c.sid],
        )
        .unwrap();
        assert_eq!(start(&tx, &p, &f, next), Err(STALE));
    }
    let tx = db.unchecked_transaction().unwrap();
    start(&tx, &p, &f, next).unwrap();
    tx.commit().unwrap();
    assert!(live(db, OWNER, &c.space, next).unwrap());
    assert!(!live(db, OWNER, "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", next).unwrap());
    a.policy(db, "project", "none");
    a.policy(db, "project", "project");
    assert_eq!(sources(db, &c.target(), 1, 1).unwrap(), json!({"items":[]}));
    assert!(matches!(prepare(db, &p, &pick), Err(ABSENT)));
    assert_eq!(find(db, &c.target(), "").unwrap(), json!({"items":[]}));
    assert!(!live(db, OWNER, &c.space, next).unwrap());
    let tx = db.unchecked_transaction().unwrap();
    assert_eq!(
        settle(&tx, OWNER, &c.space, &c.sid, next, "不应入库"),
        Err(STALE)
    );
    assert!(sessions::head(&tx, OWNER, &c.space, &c.sid)
        .unwrap()
        .1
        .contains("复述"));
}

#[test]
fn legacy_and_upgrade() {
    let path = Managed::new();
    let mut store = Store::open(&path.0, OWNER, true).unwrap();
    let a = Case::new(&mut store.db, None);
    store
        .db
        .execute(
            "INSERT INTO session_turns VALUES(?,?,?,1,1,'本机旧消息','旧回复','[]',NULL)",
            [OWNER, &a.space, &a.sid],
        )
        .unwrap();
    assert_eq!(policy(&store.db, &a.target()), Err(ABSENT));
    store.upgrade_test_v9().unwrap();
    let db = &mut store.db;
    assert_eq!(policy(db, &a.target()).unwrap()["read"], "none");
    a.policy(db, "session", "session");
    assert_eq!(find(db, &a.target(), "").unwrap(), json!({"items":[]}));
    let p = a.draft(db, "把上一条缩短");
    assert!(matches!(
        prepare(db, &p, &Options::default()),
        Err(UNVERIFIED)
    ));
    let prompt = "本机旧消息";
    complete(db, &a, prompt, "旧回复");
    let items = find(db, &a.target(), "旧回复").unwrap();
    assert_eq!(items["items"].as_array().unwrap().len(), 1);
    assert_eq!(items["items"][0]["position"], 2);
    assert_eq!(items["items"][0]["provenance"], "verified");
    a.policy(db, "disable_project", "none");
    assert_eq!(find(db, &a.target(), "").unwrap(), json!({"items":[]}));
}

#[cfg(debug_assertions)]
#[path = "ctsk10_tests.rs"]
pub(super) mod ctsk10_tests;
#[path = "permissions_tests.rs"]
mod permissions_tests;
#[path = "revoke_tests.rs"]
mod revoke_tests;

#[test]
fn ctsk11_history_proof_binds_even_empty_then_rechecks_chain_at_settlement() {
    let (_path, mut store, c) = fixture();
    store.upgrade_test_v10().unwrap();
    store.upgrade_test_v11().unwrap();
    let db = &mut store.db;
    c.policy(db, "session", "session");
    let first = complete(db, &c, "请写一条通知", "会议改到周二。");
    let second = complete(db, &c, "把上一条缩短", "会议改周二。");
    let proof = |id: &str| {
        db.query_row(
            "SELECT p.source_count, (SELECT count(*) FROM history_proof_items i
            WHERE i.consumer_task=p.task_id), p.request_base<>p.request_digest
         FROM history_proof p WHERE p.task_id=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            },
        )
        .unwrap()
    };
    assert_eq!(proof(&first), (0, 0, true));
    assert_eq!(proof(&second), (2, 2, true));
    let plan = c.draft(db, "请把上一条展开");
    let frozen = prepare(db, &plan, &Options::default()).unwrap();
    let key = &frozen.request_digest[..32];
    let tx = db.unchecked_transaction().unwrap();
    start(&tx, &plan, &frozen, key).unwrap();
    tx.commit().unwrap();
    assert!(live(db, OWNER, &c.space, key).unwrap());
    c.policy(db, "none", "none");
    assert!(!live(db, OWNER, &c.space, key).unwrap());
    let tx = db.unchecked_transaction().unwrap();
    assert!(settle(&tx, OWNER, &c.space, &c.sid, key, "迟到回复").is_err());
    assert_eq!(
        tx.query_row("SELECT count(*) FROM history_turns", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn ctsk11_history_proof_changes_on_same_wire_after_correction() {
    let (_path, mut store, c) = fixture();
    store.upgrade_test_v10().unwrap();
    c.policy(&store.db, "session", "session");
    let old = complete(&store.db, &c, "请写一条通知", "会议改到周二。");
    store.upgrade_test_v11().unwrap();
    let db = &store.db;
    let current = complete(db, &c, "把上一条缩短", "会议改周二。");
    let plan = c.draft(db, "把上一条缩短");
    let before = prepare(db, &plan, &Options::default()).unwrap();
    assert_eq!(
        sources(db, &c.target(), 2, 1).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    correct_answer(db, &c, &old, &current);
    let after = prepare(db, &plan, &Options::default()).unwrap();
    assert_eq!(before.wire, after.wire);
    assert_ne!(before.request_digest, after.request_digest);
    assert_ne!(before.approval_digest, after.approval_digest);
    assert_eq!(sources(db, &c.target(), 2, 1).unwrap()["items"], json!([]));
    let tx = db.unchecked_transaction().unwrap();
    assert_eq!(
        start(&tx, &plan, &before, &before.request_digest[..32]),
        Err(STALE)
    );
    tx.rollback().unwrap();
    send(db, plan, &after, "周二开会。");
}

fn correct_answer(db: &Connection, c: &Case, old: &str, current: &str) {
    correct_answer_to(db, c, old, current, "assistant");
}

fn correct_answer_to(db: &Connection, c: &Case, old: &str, current: &str, role: &str) {
    // A synthetic confirmed decision, not a public API for creating one.
    assert_eq!(
        db.execute(
            "INSERT INTO history_corrections(owner_id,space_id,residence,purpose,recipient,
            original,replacement,revision,previous,decision,registration_id,op_key,decision_digest)
         SELECT a.owner_id,a.space_id,a.residence,a.purpose,a.recipient,
            a.anchor,b.anchor,1,0,'replace',?3,'fixture',
            ctsk9_sha256(json_array('ctsk11.correction',a.owner_id,a.space_id,
              a.residence,a.purpose,a.recipient,a.anchor,b.anchor,0,'replace',?3,'fixture'))
         FROM history_cloud_anchor a JOIN history_cloud_anchor b
           USING(owner_id,space_id,residence,purpose,recipient)
         WHERE a.task_id=?1 AND b.task_id=?2 AND a.role='assistant' AND b.role=?4",
            params![old, current, c.target().registration, role],
        )
        .unwrap(),
        1
    );
}

#[test]
fn ctsk11_history_single_role_keeps_original_question_after_answer_correction() {
    let (_path, mut store, c) = fixture();
    store.upgrade_test_v10().unwrap();
    store.upgrade_test_v11().unwrap();
    let db = &store.db;
    c.policy(db, "session", "session");
    let old = complete(db, &c, "请写一条通知", "原定周二。");
    let t = c.target();
    let items = find(db, &t, "").unwrap()["items"].clone();
    let user = items[0]["id"].as_str().unwrap();
    let assistant = items[1]["id"].as_str().unwrap();
    let options = |id: &str| Options {
        mode: Some("none".into()),
        manual: vec![id.to_owned()],
        ..Default::default()
    };
    let plan = c.draft(db, "改到周三");
    let frozen = prepare(db, &plan, &options(user)).unwrap();
    let current = send(db, plan, &frozen, "改为周三。");
    correct_answer(db, &c, &old, &current);

    let sources = sources(db, &t, 2, 1).unwrap();
    assert_eq!(sources["items"], json!([items[0]]));
    assert_eq!(find(db, &t, "请写").unwrap(), sources);
    assert_eq!(find(db, &t, "原定").unwrap()["items"], json!([]));
    assert_eq!(locate(db, &t, &c.sid, 1, user).unwrap(), sources);
    assert_eq!(locate(db, &t, &c.sid, 1, assistant), Err(ABSENT));
    let mut reader = source::Reader::new(db, t, "session", "session");
    assert!(matches!(reader.recent(1, "recent"), Err(ABSENT)));
    assert!(matches!(
        reader.piece(&old, "assistant", "manual"),
        Err(ABSENT)
    ));
    let next = c.draft(db, "仅参考原问题");
    let selected = prepare(db, &next, &options(user)).unwrap();
    assert_eq!(selected.preview["items"], sources["items"]);
    assert!(matches!(
        prepare(db, &next, &options(assistant)),
        Err(ABSENT)
    ));
    send(db, next, &selected, "通知");
}
