// Shared by the legacy desktop and the dual-entry release measurements.
// Callers may already have an R1 checklist with a recoverable receipt.
use agent_storage::local_tasks::store::Store;
use serde_json::json;
use std::{
    thread,
    time::{Duration, Instant},
};

pub fn populate(db: &mut Store, history: usize) -> (String, Vec<(String, i64, String)>) {
    populate_across(db, history, None)
}

pub fn populate_across(
    db: &mut Store,
    history: usize,
    other: Option<&str>,
) -> (String, Vec<(String, i64, String)>) {
    let initial = db.list().unwrap();
    let space = initial["home"].as_str().unwrap().to_owned();
    let mut ready = Vec::new();
    for n in 0..history {
        let space = if n % 2 == 0 {
            space.as_str()
        } else {
            other.unwrap_or(&space)
        };
        let session = format!("{:032x}", n + 10000);
        let id = format!("{:032x}", n + 1);
        let goal = format!("核对项目清单第 {n} 组；确认库存");
        let generation = db
            .write_session(
                serde_json::from_value(json!({"space":space,"id":session,
            "generation":0,"goal":"","model":"auto","kind":"","sources":[],
            "message":{"goal":goal,"response":"保存目标","edit":false}}))
                .unwrap(),
            )
            .unwrap();
        let draft =
            serde_json::from_value(json!({"space":space,"session":session,"id":id,"revision":1,
            "generation":generation,"goal":goal,"mode":"work","action":"checklist","sources":[]}))
            .unwrap();
        let preview = db.preview(&draft).unwrap();
        let task = db
            .submit(&draft, preview["digest"].as_str().unwrap())
            .unwrap();
        db.control_async(
            serde_json::from_value(json!({"space":space,"id":id,"revision":task["revision"],
            "action":"advance","op_key":format!("{:032x}",n+20000)}))
            .unwrap(),
        )
        .unwrap();
        let start = Instant::now();
        loop {
            let result = db.detail(space, &id).unwrap();
            if result["state"] == "completed" {
                ready.push((
                    id,
                    result["revision"].as_i64().unwrap(),
                    result["hash"].as_str().unwrap().to_owned(),
                ));
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "{result}");
            thread::sleep(Duration::from_millis(2));
        }
    }
    // Also keep two visible, unclaimed roots with live approval deadlines.
    for n in 0..2 {
        let session = format!("{:032x}", n + 30000);
        let goal = "核对库存；复核清单";
        let generation = db
            .write_session(
                serde_json::from_value(json!({"space":space,"id":session,
            "generation":0,"goal":"","model":"auto","kind":"","sources":[],
            "message":{"goal":goal,"response":"保存目标","edit":false}}))
                .unwrap(),
            )
            .unwrap();
        let draft=serde_json::from_value(json!({"space":space,"session":session,"id":format!("{:032x}",n+31000),
            "revision":1,"generation":generation,"goal":goal,"mode":"work","action":"checklist","sources":[]})).unwrap();
        let preview = db.preview(&draft).unwrap();
        db.submit(&draft, preview["digest"].as_str().unwrap())
            .unwrap();
    }
    (space, ready)
}
