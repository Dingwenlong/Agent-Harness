//! Selected JS/TS modules are reconstructed in memory. The helper has no
//! command, project directory or environment fields in its input protocol.
#[cfg(test)]
mod tests;
use super::*;
use agent_kernel::studio::modes::project::inspect;
use agent_proto::workspace::{CodeProject, Probe, PROBE_PROFILE};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::Instant,
};

pub(super) fn criteria(probes: &[Probe]) -> Vec<Check> {
    if probes.is_empty() {
        return vec![];
    }
    let rule = |criterion_id, key, value| Check {
        criterion_id,
        required: true,
        rule: Rule::RequiredCases {
            expected: BTreeMap::from([(key, value)]),
        },
    };
    let mut checks = vec![rule("选定模块编译通过".into(), "build".into(), "ok".into())];
    for (i, p) in probes.iter().enumerate() {
        let n = i + 1;
        checks.push(rule(
            format!("隔离用例 {n} · {}", p.symbol),
            format!("case{n}"),
            p.expected.to_string(),
        ));
    }
    checks
}

fn unavailable() -> Error {
    Error::Storage("isolated-verification".into())
}

// No PATH search, shell, working tree, inherited NODE_OPTIONS or renderer-supplied executable.
fn launcher() -> Result<Command> {
    let exe = std::env::current_exe().map_err(|_| unavailable())?;
    let bin = exe.parent().ok_or_else(unavailable)?;
    #[cfg(test)]
    let bin = if bin.ends_with("deps") {
        bin.parent().ok_or_else(unavailable)?
    } else {
        bin
    };
    let (engine, dist) = if bin.ends_with("resources") {
        (
            bin.parent().ok_or_else(unavailable)?.join("Centaurus.exe"),
            bin.join("app/dist"),
        )
    } else if bin.ends_with("target/release") || bin.ends_with("target/debug") {
        let desktop = bin
            .ancestors()
            .nth(2)
            .ok_or_else(unavailable)?
            .join("apps/desktop");
        (
            desktop.join("node_modules/electron/dist/electron.exe"),
            desktop.join("dist"),
        )
    } else {
        return Err(unavailable());
    };
    if !engine.is_file()
        || ["verify.cjs", "ecma.json", "emscripten-module.wasm"]
            .iter()
            .any(|name| !dist.join(name).is_file())
    {
        return Err(unavailable());
    }
    let mut cmd = Command::new(engine);
    cmd.current_dir(&dist)
        .env_clear()
        .env("ELECTRON_RUN_AS_NODE", "1")
        .args(["--max-old-space-size=256", "--no-addons", "verify.cjs"]);
    for key in ["SystemRoot", "WINDIR"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    Ok(cmd)
}

fn invoke(payload: Vec<u8>, stop: &AtomicBool) -> Result<Value> {
    if stop.load(Ordering::Acquire) {
        return Err(Error::Denied);
    }
    let mut child = launcher()?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| unavailable())?;
    let _guard = process_guard::attach(&mut child)?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let writer = thread::spawn(move || stdin.write_all(&payload));
    let reader = thread::spawn(move || {
        let mut buf = Vec::new();
        stdout.take(16385).read_to_end(&mut buf).map(|_| buf)
    });
    let started = Instant::now();
    let ok = loop {
        if stop.load(Ordering::Acquire) || started.elapsed() > Duration::from_secs(15) {
            break false;
        }
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(_) => break false,
        }
    };
    if !ok {
        let _ = child.kill();
        let _ = child.wait();
    }
    let wrote = matches!(writer.join(), Ok(Ok(())));
    let bytes = reader
        .join()
        .ok()
        .and_then(|x| x.ok())
        .ok_or_else(unavailable)?;
    if stop.load(Ordering::Acquire) {
        return Err(Error::Denied);
    }
    if !ok || !wrote || bytes.len() > 16384 {
        return Err(unavailable());
    }
    serde_json::from_slice(&bytes).map_err(|_| unavailable())
}

/// Isolated paired checks for the project core. Expectations never cross
/// the sandbox boundary. A missing helper yields no verification evidence.
pub(crate) fn project_cases(
    name: &str,
    base: &str,
    candidate: &str,
    cases: &[Value],
    stop: &AtomicBool,
) -> Result<Value> {
    let before = json!([{"path":name,"text":base}]);
    let after = json!([{"path":name,"text":candidate}]);
    let probes = cases
        .iter()
        .map(|c| json!({"path":name,"symbol":c["symbol"],"args":c["args"]}))
        .collect::<Vec<_>>();
    let binding = digest(&(PROBE_PROFILE, &before, &after, &probes));
    let payload = json!({"binding":binding,"before":before,"after":after,"cases":probes});
    let response = invoke(payload.to_string().into_bytes(), stop)?;
    if response["binding"] != binding {
        return Err(unavailable());
    }
    let mut evidence = vec![];
    let mut failed = vec![];
    for side in ["before", "after"] {
        let result = &response[side];
        if observation(&result["status"], true)? != "ok" {
            if side == "before" {
                return Err(Error::Invalid);
            }
            return Ok(json!({"binding":binding,"failed":"候选未通过隔离编译或执行检查"}));
        }
        let values = result["values"]
            .as_array()
            .filter(|v| v.len() == cases.len())
            .ok_or_else(unavailable)?;
        for (i, (case, v)) in cases.iter().zip(values).enumerate() {
            let actual = observation(v, false)?;
            if (side == "after" || case["keep"] == true) && actual != case["expected"].to_string() {
                if side == "before" {
                    return Err(Error::Invalid);
                }
                failed.push(format!(
                    "第 {} 例（{}）",
                    i + 1,
                    if case["keep"] == true {
                        "旧版兼容"
                    } else {
                        "新行为"
                    }
                ));
            }
            evidence.push(json!({"side":side,"actual":actual}));
        }
    }
    if !failed.is_empty() {
        return Ok(
            json!({"binding":binding,"failed":format!("{}结果不符合预期",failed.join("、"))}),
        );
    }
    Ok(json!({"binding":binding,"verified":cases.len(),"observations":evidence}))
}

fn observation(v: &Value, status: bool) -> Result<String> {
    let s = v.as_str().ok_or_else(unavailable)?;
    if s.is_empty()
        || s.len() > 512
        || s.chars().any(|c| {
            c.is_control() || matches!(c,'\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(unavailable());
    }
    if s.starts_with('!') || (status && s == "ok") {
        return Ok(s.to_owned());
    }
    if !status {
        let scalar: Value = serde_json::from_str(s).map_err(|_| unavailable())?;
        if matches!(
            &scalar,
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)
        ) && scalar.to_string() == s
        {
            return Ok(s.to_owned());
        }
    }
    Err(unavailable())
}

// Compare only with the task manifest. Baseline values explain behavior;
// they cannot change, add or waive any of the required candidate assertions.
fn merge(
    mut report: TestReport,
    probes: &[Probe],
    binding: &str,
    result: &Value,
) -> Result<TestReport> {
    if result["binding"].as_str() != Some(binding) {
        return Err(unavailable());
    }
    report.environment = PROBE_PROFILE.into();
    for (key, prefix, build) in [("before", "base", "base_build"), ("after", "case", "build")] {
        let out = &result[key];
        let status = observation(&out["status"], true)?;
        let passed = status == "ok";
        let values = out["values"].as_array().ok_or_else(unavailable)?;
        if values.len() != probes.len() {
            return Err(unavailable());
        }
        if key == "after" && !passed {
            report.failures += 1;
        }
        report.observed.insert(build.into(), status);
        for (i, (probe, value)) in probes.iter().zip(values).enumerate() {
            let actual = observation(value, false)?;
            if !passed && !actual.starts_with('!') {
                return Err(unavailable());
            }
            if key == "after" && actual != probe.expected.to_string() {
                report.failures += 1;
            }
            report.observed.insert(format!("{prefix}{}", i + 1), actual);
        }
    }
    report.executed = report.observed.len() as u64;
    Ok(report)
}

pub(super) fn verify(
    c: &Candidate,
    project: &CodeProject,
    task: &ChiefTask,
    stop: &AtomicBool,
) -> Result<TestReport> {
    let report = project::verify(c, project, &task.required);
    let Ok(checked) = inspect(project, &c.artifact, &task.required) else {
        // An invalid splice has no runnable candidate. It must fail and may be repaired.
        let skipped = json!({"status":"!候选范围无效","values":vec!["!未执行";task.cases.len()]});
        return merge(
            report,
            &task.cases,
            "invalid",
            &json!({"binding":"invalid","before":skipped,"after":skipped}),
        );
    };
    let mut before = Vec::new();
    let mut after = Vec::new();
    for file in &project.files {
        let text = file.text.as_deref().ok_or(Error::Invalid)?;
        let candidate = checked
            .replacements
            .get(&file.id)
            .map_or(text, String::as_str);
        before.push(json!({"path":file.name,"text":text}));
        after.push(json!({"path":file.name,"text":candidate}));
    }
    let mut cases = Vec::new();
    for p in &task.cases {
        let file = project
            .files
            .iter()
            .find(|f| f.id == p.file)
            .ok_or(Error::Invalid)?;
        cases.push(json!({"path":file.name,"symbol":p.symbol,"args":p.args}));
    }
    let binding = digest(&(
        PROBE_PROFILE,
        task,
        &report.candidate_digest,
        &before,
        &after,
    ));
    let payload = json!({"binding":binding,"before":before,"after":after,"cases":cases});
    let reply = invoke(payload.to_string().into_bytes(), stop)?;
    merge(report, &task.cases, &binding, &reply)
}

fn expected(c: &Check) -> Option<(&String, &String)> {
    match &c.rule {
        Rule::RequiredCases { expected } if expected.len() == 1 => expected.first_key_value(),
        _ => None,
    }
}

pub(super) fn measurement(c: &Check, r: &TestReport) -> Option<String> {
    let (id, want) = expected(c)?;
    let actual = r.observed.get(id)?;
    if id == "build" {
        Some(if actual == "ok" {
            "隔离编译通过".into()
        } else {
            format!("编译失败 · {}", actual.trim_start_matches('!'))
        })
    } else if id.starts_with("case") {
        Some(format!("实际 {actual}，期望 {want}"))
    } else {
        None
    }
}

pub(super) fn summary(criteria: &[Check], r: &TestReport) -> Option<Value> {
    if r.environment != PROBE_PROFILE {
        return None;
    }
    let mut results = Vec::new();
    for c in criteria {
        let (id, want) = expected(c)?;
        if let Some(n) = id.strip_prefix("case") {
            let actual = r.observed.get(id)?;
            results.push(json!({"expected":want, "actual":actual,"before":r.observed.get(&format!("base{n}"))?,
                "passed":actual==want && r.observed.get("build")?=="ok"}));
        }
    }
    Some(
        json!({"environment":PROBE_PROFILE, "digest":r.candidate_digest, "build":r.observed.get("build")?,
        "baseline":r.observed.get("base_build")?, "results":results}),
    )
}
