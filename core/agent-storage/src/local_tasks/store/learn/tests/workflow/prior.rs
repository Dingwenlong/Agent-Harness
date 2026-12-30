use super::*;

#[test]
fn workflow_promotion_keeps_earlier_rejections_across_published_gaps() {
    for middle in [json!([]), json!(["scope"]), json!(["coverage"])] {
        let (_profile, mut db, c, original, _live) = fixture();
        call(&mut db, json!({"op":"unload"})).unwrap();
        // The new publications have an independent source. The restriction
        // comes solely from this skill's earlier published checks.
        let source = local(&mut db, 81, true);
        let draft = |db: &mut Store, checks: Value| {
            call(
                db,
                json!({"op":"draft","task":source,"name":"核对","checks":checks}),
            )
            .unwrap()
        };
        let publish = |db: &mut Store, checks: Value| {
            let skill = draft(db, checks);
            call(db, cmd("approve", &skill)).unwrap();
            assert_eq!(skill["slug"], original["slug"]);
            skill
        };
        let bot = bots::call(&mut db, None, json!({"action":"bot.create","label":"复核"}))
            ["bot_id"]
            .clone();
        let grant = |skill: &Value| {
            json!({"action":"learning.propose","domain":"project","expected":0,"kind":"method",
                "method":{"kind":"skill","id":skill["slug"],"version":skill["version"],
                "digest":skill["digest"]},"usage":"shared","recipient":bot})
        };
        assert_eq!(publish(&mut db, middle)["version"], 2);
        let wider = publish(&mut db, json!(["coverage"]));
        assert_eq!(wider["version"], 3);
        call(&mut db, cmd("load", &wider)).unwrap();
        local(&mut db, 82, true);
        local_goal(&mut db, 83, true, "重复；重复；另项");
        local(&mut db, 84, false);
        let rows = list(&db, &c);
        assert_eq!(rows[0]["version"], 3);
        assert_eq!(rows[0]["scenarios"], 2);
        assert_eq!(rows[0]["gate"], "regression");
        assert!(prepare(&db, &c, &grant(&wider)).is_err());

        // A cancelled draft leaves a version gap but no published obligation.
        let cancelled = draft(&mut db, json!(["scope"]));
        call(&mut db, cmd("cancel", &cancelled)).unwrap();
        let fixed = publish(&mut db, json!(["order"]));
        assert_eq!(fixed["version"], 5);
        call(&mut db, cmd("load", &fixed)).unwrap();
        local(&mut db, 85, true);
        local_goal(&mut db, 86, true, "复验；复验；签字");
        submit(&mut db, &c, grant(&fixed));
    }
}
