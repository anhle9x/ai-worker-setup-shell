//! Runs the shared @@ cases (cases/*.json at the top of this repository, copied from tests/setup-window/cases in the AI Worker
//! repository) through StepRun, and checks each ends in the state the case expects. The same check as run_cases.py there.
//! Chạy các ca @@ dùng chung (cases/*.json ở gốc repo này, chép từ tests/setup-window/cases trong repo AI Worker) qua StepRun,
//! và kiểm mỗi ca ra đúng trạng thái nó chờ. Cùng phép kiểm với run_cases.py bên đó.
use aiw_steps::{Outcome, StepRun};
use serde_json::{json, Map, Value};
use std::path::Path;

/// One run in the shape of the cases, every key filled.
/// Một lượt theo dạng của các ca, đủ mọi khoá.
fn state(run: &StepRun) -> Map<String, Value> {
    let mut log: Vec<&str> = run.log.split('\n').collect();
    if log.last() == Some(&"") {
        log.pop();
    }
    let v = json!({
        "steps": run.steps.iter().map(|s| format!("{}={}", s.id, s.state.word())).collect::<Vec<_>>(),
        "manual": run.manual, "notes": run.notes,
        "codex": run.codex_command, "gemini": run.gemini_command, "page": run.office_page, "locate": run.locate_path,
        "skills": run.skills, "board": run.board_names, "chrome": run.chrome_missing,
        "outcome": run.outcome.map(|o| if o == Outcome::Failed { "fail" } else { o.word() }),
        "log": log,
    });
    v.as_object().unwrap().clone()
}

#[test]
fn shared_cases() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cases");
    let mut files: Vec<_> = std::fs::read_dir(&dir).expect("cases folder").map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut count = 0;
    let mut bad = Vec::new();
    for file in files.iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        for case in doc["cases"].as_array().unwrap() {
            let mut run = StepRun::new();
            for line in case["lines"].as_array().unwrap() {
                run.take(line.as_str().unwrap());
            }
            let got = state(&run);
            let mut want = state(&StepRun::new());
            for (k, v) in case["expect"].as_object().unwrap() {
                assert!(want.contains_key(k), "{}: unknown key {k}", case["name"]);
                want.insert(k.clone(), v.clone());
            }
            count += 1;
            if got != want {
                bad.push(format!("{}: {}\n  got:      {}\n  expected: {}", file.display(), case["name"],
                    Value::Object(got), Value::Object(want)));
            }
        }
    }
    assert!(count > 0, "no cases in {}", dir.display());
    assert!(bad.is_empty(), "{} of {count} cases failed:\n{}", bad.len(), bad.join("\n"));
    println!("{count} cases ok");
}

#[test]
fn end_without_done_is_a_failure() {
    let mut run = StepRun::new();
    for line in ["@@steps a b", "@@step a"] {
        run.take(line);
    }
    run.end(0);
    assert_eq!(run.outcome, Some(Outcome::Failed));
    assert_eq!(state(&run)["steps"], json!(["a=done", "b=waiting"]));
    let mut run = StepRun::new();
    for line in ["@@steps a b", "@@step a"] {
        run.take(line);
    }
    run.end(1);
    assert_eq!(state(&run)["steps"], json!(["a=waiting", "b=waiting"]));
}
