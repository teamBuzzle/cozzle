//! 설치된 언어 서버로 완성 요청·응답을 확인한다. 서버가 없으면 건너뛴다.
//!
//! node로 도는 서버는 `COZZLE_LSP_TEST_DIR`(node_modules가 있는 폴더) 아래에
//! 임시 프로젝트를 만들어 프로젝트 node_modules/.bin 찾기까지 함께 본다.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lsp_types::CompletionItem;
use serde_json::{Value, json};

use super::convert::{self, Encoding};
use super::provider::{self, merge};
use super::rpc::Client;
use super::servers;

/// 신뢰 값은 프로세스 전체가 함께 쓰므로 신뢰 테스트끼리는 차례로 돈다.
pub(super) static TRUST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A command that never initializes gives way to the next one at once; a crash after
/// initializing waits longer each time, and the registry gives up after `MAX_RESTARTS`.
#[test]
fn failed_start_tries_next_command_then_backs_off() {
    use super::{Registry, backoff_wait};
    let mut reg = Registry::default();
    let key = ("typescript", PathBuf::from("/w"));
    reg.on_death(&key, "typescript", Some("no tsserver".into()), false, 2);
    assert_eq!(reg.candidate.get(&key), Some(&1));
    assert!(!reg.retry_at.contains_key(&key));
    assert_eq!(reg.failures.get("typescript").map(String::as_str), Some("no tsserver"));
    // The last command failing too, or a crash, waits.
    reg.on_death(&key, "typescript", None, false, 2);
    assert_eq!(reg.restarts.get(&key), Some(&1));
    assert!(reg.retry_at.contains_key(&key));
    reg.on_death(&key, "typescript", None, true, 2);
    assert_eq!(reg.restarts.get(&key), Some(&2));
    assert_eq!(backoff_wait(1).as_secs(), 2);
    assert_eq!(backoff_wait(2).as_secs(), 4);
    assert_eq!(backoff_wait(9).as_secs(), 32);
}

/// Servers that answer diagnostics on request: a full answer gives its items, unchanged nothing.
#[test]
fn pulled_diagnostics_items() {
    let full = json!({"kind": "full", "items": [{"message": "x"}]});
    assert_eq!(super::pulled_items(&full), Some(json!([{"message": "x"}])));
    assert_eq!(super::pulled_items(&json!({"kind": "unchanged", "resultId": "1"})), None);
}

/// 신뢰하지 않은 폴더에서는 서버를 띄우지 않고 띠로 묻는다. 신뢰하면 띠가 사라지고 서버가 뜬다.
#[test]
fn untrusted_folder_starts_no_server() {
    use super::{Doc, trust, trust_banner_folder, with_registry};
    let _guard = TRUST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("cozzle-lsp-trust-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.c");
    std::fs::write(&file, "int x;\n").unwrap();
    let started =
        |dir: &Path| with_registry(|reg| reg.running.keys().any(|(_, root)| root.starts_with(dir)));

    trust::set_for_test(trust::Store::default());
    let doc = Doc::new(&file, Some(&dir), "int x;\n");
    assert!(doc.client().is_none());
    assert!(!started(&dir));
    assert_eq!(trust_banner_folder(&doc), Some(dir.clone()));

    trust::set_for_test(trust::Store {
        trusted: vec![dir.clone()],
        ..Default::default()
    });
    assert_eq!(trust_banner_folder(&doc), None);
    let server = servers::for_language("c").unwrap();
    if servers::find(server, Some(&dir), None, &trust::get()).is_some() {
        assert!(doc.client().is_some());
        assert!(started(&dir));
    }
    drop(doc);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 워크스페이스가 없으면 서버 루트(상위 폴더일 수 있다)가 아니라 파일이 든 폴더만 신뢰 대상이고,
/// 홈 같은 넓은 폴더는 묻지도 띄우지도 않는다.
#[test]
fn trust_unit_is_file_folder_and_never_too_wide() {
    use super::{Doc, trust, trust_banner_folder};
    let _guard = TRUST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let base = std::env::temp_dir().join(format!("cozzle-lsp-unit-{}", std::process::id()));
    let file = base.join("crate/src/main.rs");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // 서버 루트 표시는 위쪽에 있다.
    std::fs::write(base.join("Cargo.toml"), "").unwrap();
    trust::set_for_test(trust::Store::default());
    let doc = Doc::new(&file, None, "fn main() {}\n");
    assert_eq!(doc.folder, base.join("crate/src"));
    assert_eq!(trust_banner_folder(&doc), Some(base.join("crate/src")));
    // 서버 루트도 신뢰 단위 안으로 줄인다.
    assert!(doc.server.as_ref().unwrap().1.starts_with(&doc.folder));
    drop(doc);

    // 홈을 워크스페이스로 열면 띠도 서버도 없다. 목록에 홈이 있어도 마찬가지.
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap();
    trust::set_for_test(trust::Store {
        trusted: vec![home.clone()],
        ..Default::default()
    });
    let doc = Doc::new(&home.join("a.c"), Some(&home), "int x;\n");
    assert_eq!(trust_banner_folder(&doc), None);
    assert!(doc.client().is_none());
    drop(doc);
    std::fs::remove_dir_all(&base).unwrap();
}

/// The answer, or the server's reason for giving none.
fn ask(client: &Arc<Client>, method: &str, params: Value) -> Result<Value, String> {
    let pending = client.request(method, params);
    smol::block_on(smol::future::or(
        pending.wait(),
        async {
            smol::Timer::after(Duration::from_secs(60)).await;
            Err("no answer in 60 seconds".into())
        },
    ))
}

fn wait(client: &Arc<Client>, method: &str, params: Value) -> Option<Value> {
    ask(client, method, params).ok()
}

/// Asks again for up to 10 seconds while the answer is empty: the server answers null to one question
/// while it still loads the project, even after it answered others. An error fails at once, except
/// the one for a project that changed meanwhile.
fn ask_while_loading(
    client: &Arc<Client>,
    method: &str,
    params: Value,
    is_empty: impl Fn(&Value) -> bool,
) -> Result<Value, String> {
    let give_up = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let answer = ask(client, method, params.clone());
        let may_still_load = match &answer {
            Ok(found) => is_empty(found),
            Err(reason) => reason == "content modified",
        };
        if !may_still_load || std::time::Instant::now() >= give_up {
            return answer;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// `text`의 `|` 자리에서 완성을 받아 편집기용으로 합친 목록과, 커서를 뺀 글.
fn complete(
    server_id: &str,
    dir: &Path,
    file: &str,
    text: &str,
) -> Option<(String, Vec<CompletionItem>)> {
    let server = servers::SERVERS.iter().find(|s| s.id == server_id)?;
    let path = dir.join(file);
    let offset = text.find('|').unwrap();
    let text = text.replacen('|', "", 1);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, &text).unwrap();
    let root = servers::root_for(server, &path);
    // 워크스페이스는 테스트 폴더의 부모(COZZLE_LSP_TEST_DIR, node_modules가 있는 곳)로 본다.
    let workspace = dir.parent().unwrap_or(dir);
    let store = super::trust::Store {
        local_servers: true,
        ..Default::default()
    };
    let Some((program, args)) = servers::find(server, Some(workspace), Some(&root), &store) else {
        eprintln!("{server_id}: 서버가 없어 건너뜀");
        return None;
    };
    let client = Client::start(
        server.id,
        &program,
        args,
        &root,
        &servers::path_env(Some(workspace), &store),
        serde_json::Value::Null,
        Arc::new(|_, _| {}),
    )
    .ok()?;
    let started = Instant::now();
    while !client.is_ready() {
        if client.is_dead() || started.elapsed() > Duration::from_secs(30) {
            eprintln!("{server_id}: 시작 실패 {:?}", client.error.lock().unwrap());
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let uri = convert::file_uri(&path);
    let language = servers::language_id(&path).unwrap();
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": uri, "languageId": language, "version": 0, "text": text}}),
    );
    let encoding = Encoding::from_capabilities(client.capabilities());
    let position = convert::to_position(&text, offset, encoding);
    // 서버가 프로젝트를 읽는 동안 빈 목록이 올 수 있어 몇 번 묻는다.
    let mut items = vec![];
    for _ in 0..20 {
        let reply = wait(
            &client,
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": position, "context": {"triggerKind": 1}}),
        )?;
        items = match serde_json::from_value::<lsp_types::CompletionResponse>(reply).ok()? {
            lsp_types::CompletionResponse::Array(items) => items,
            lsp_types::CompletionResponse::List(list) => list.items,
        };
        if !items.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    client.shutdown();
    let _ = std::fs::remove_dir_all(dir);
    let merged = merge(&text, offset, encoding, Some(items), vec![], vec![]);
    Some((text, merged))
}

fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("COZZLE_LSP_TEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("cozzle-live-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn applied(text: &str, items: &[CompletionItem], label: &str) -> String {
    let item = items
        .iter()
        .find(|i| {
            let name = i
                .label
                .split_once(' ')
                .map_or(i.label.as_str(), |(_, n)| n)
                .trim();
            name == label || name.starts_with(&format!("{label}("))
        })
        .unwrap_or_else(|| {
            panic!(
                "{label} 없음: {:?}",
                items.iter().take(20).map(|i| &i.label).collect::<Vec<_>>()
            )
        });
    eprintln!(
        "{label}: {:?} · {:?}",
        item.detail,
        item.documentation.is_some()
    );
    provider::apply(text, item)
}

#[test]
fn clangd_completes_libc() {
    let dir = scratch("c");
    let Some((text, items)) = complete(
        "c",
        &dir,
        "main.c",
        "#include <stdio.h>\nint main(void) { prin| }\n",
    ) else {
        return;
    };
    assert!(applied(&text, &items, "printf").contains("{ printf"));
}

#[test]
fn typescript_member_completion_replaces_only_the_word() {
    let dir = scratch("ts");
    let Some((text, items)) = complete("typescript", &dir, "a.ts", "console.l|\n") else {
        return;
    };
    assert_eq!(applied(&text, &items, "log").trim(), "console.log");
}

#[test]
fn pyright_completes_module_members() {
    let dir = scratch("py");
    let Some((text, items)) = complete("python", &dir, "a.py", "import os\nos.pa|\n") else {
        return;
    };
    assert_eq!(applied(&text, &items, "path").trim(), "import os\nos.path");
}

#[test]
fn rust_analyzer_completes_std() {
    let dir = scratch("rs");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let result = complete(
        "rust",
        &dir,
        "src/main.rs",
        "fn main() { let v: Vec<i32> = Vec::new(); v.pu| }\n",
    );
    let _ = std::fs::remove_dir_all(&dir);
    let Some((text, items)) = result else {
        return;
    };
    assert!(applied(&text, &items, "push").contains("v.push("));
}

/// Writes `files` into `dir`, starts `server_id` there and opens the files it handles.
fn open_project(server_id: &str, dir: &Path, files: &[(&str, &str)]) -> Option<(Arc<Client>, Encoding)> {
    let server = servers::SERVERS.iter().find(|s| s.id == server_id)?;
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
    }
    let opened: Vec<_> = files
        .iter()
        .filter(|(name, _)| servers::language_id(Path::new(name)).is_some())
        .collect();
    let root = servers::root_for(server, &dir.join(opened.first()?.0));
    let store = super::trust::Store::default();
    let Some((program, args)) = servers::find(server, Some(dir), Some(&root), &store) else {
        eprintln!("{server_id}: no server, skipped");
        return None;
    };
    let env = servers::path_env(Some(dir), &store);
    let client = Client::start(server.id, &program, args, &root, &env, serde_json::Value::Null, Arc::new(|_, _| {})).ok()?;
    let started = Instant::now();
    while !client.is_ready() {
        if client.is_dead() || started.elapsed() > Duration::from_secs(30) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    for (name, text) in opened {
        let path = dir.join(name);
        client.notify(
            "textDocument/didOpen",
            json!({"textDocument": {
                "uri": convert::file_uri(&path),
                "languageId": servers::language_id(&path).unwrap(),
                "version": 0,
                "text": text,
            }}),
        );
    }
    let encoding = Encoding::from_capabilities(client.capabilities());
    Some((client, encoding))
}

/// References, rename across files, workspace symbols and formatting answer in shapes the
/// editor reads. Asks a few times while the server indexes.
#[test]
fn rust_analyzer_refactors_across_files() {
    use super::nav;
    let dir = scratch("rs-nav");
    let lib = "pub fn total_count(a: i32) -> i32 {\n    a\n}\n";
    let main = "mod lib2;\nfn main() {\n    let x   =  lib2::total_count(1);\n    println!(\"{x}\");\n}\n";
    let files = [
        ("Cargo.toml", "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        ("src/main.rs", main),
        ("src/lib2.rs", lib),
    ];
    let Some((client, encoding)) = open_project("rust", &dir, &files) else {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    let lib_uri = convert::file_uri(&dir.join("src/lib2.rs"));
    let main_uri = convert::file_uri(&dir.join("src/main.rs"));
    let at = json!({"textDocument": {"uri": lib_uri}, "position": {"line": 0, "character": 8}});
    let mut found = Vec::new();
    for _ in 0..60 {
        let mut params = at.clone();
        params["context"] = json!({"includeDeclaration": true});
        if let Some(v) = wait(&client, "textDocument/references", params) {
            found = nav::locations(&v, encoding);
        }
        if found.len() >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    if found.len() < 2 {
        eprintln!("rust-analyzer: references not ready in time, skipped");
    } else {
        assert!(found.iter().any(|l| l.path.ends_with("src/main.rs") && l.line == 2), "{found:?}");
        let mut params = at.clone();
        params["newName"] = json!("sum");
        // The server can answer null while it is still indexing; ask again for a while.
        let edit = (0..20)
            .find_map(|_| {
                let found = wait(&client, "textDocument/rename", params.clone()).filter(|v| !v.is_null());
                if found.is_none() {
                    std::thread::sleep(Duration::from_millis(500));
                }
                found
            })
            .unwrap_or_default();
        let changed = nav::workspace_edits(&edit);
        assert_eq!(changed.len(), 2, "{edit}");
        let main_edit = changed.iter().find(|f| f.uri == main_uri).unwrap();
        let renamed = nav::apply_edits(main, &main_edit.edits, encoding).unwrap();
        assert!(renamed.contains("lib2::sum(1)"), "{renamed}");
        let symbols = ask_while_loading(&client, "workspace/symbol", json!({"query": "total_count"}), |found| {
            nav::symbols(found, encoding).is_empty()
        });
        let names = symbols.as_ref().map(|found| nav::symbols(found, encoding)).unwrap_or_default();
        assert!(names.iter().any(|(n, _, _)| n == "total_count"), "{symbols:?}");
        // Inside `total_count(` on line 2 of main.rs.
        let help = ask_while_loading(
            &client,
            "textDocument/signatureHelp",
            json!({"textDocument": {"uri": main_uri}, "position": {"line": 2, "character": 33}}),
            |help| nav::signature_markdown(help).is_none(),
        );
        let card = help.as_ref().ok().and_then(nav::signature_markdown).unwrap_or_default();
        assert!(card.contains("total_count(a: i32)"), "{help:?}");
        let formatted = wait(
            &client,
            "textDocument/formatting",
            json!({"textDocument": {"uri": main_uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
        );
        // rustfmt may be missing; when the server formats, the spacing is fixed.
        if let Some(v) = formatted.filter(|v| v.is_array()) {
            let edits: Vec<lsp_types::TextEdit> = serde_json::from_value(v).unwrap();
            let tidy = nav::apply_edits(main, &edits, encoding).unwrap();
            assert!(tidy.contains("let x = lib2::"), "{tidy}");
        }
    }
    client.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
