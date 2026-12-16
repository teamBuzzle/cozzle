//! Subagents of agents other than Claude Code and Codex, from the records each agent keeps.
//!
//! | Agent | Record | Finished when |
//! |---|---|---|
//! | Qwen Code | `projects/<p>/subagents/<session>/agent-<id>.jsonl`, `.meta.json` | `status` in the meta file |
//! | Gemini CLI | `tmp/<project>/chats/<session>/<id>.jsonl` | its `complete_task` call succeeded |
//! | GitHub Copilot CLI | events with an `agentId` in `session-state/<session>/events.jsonl` | `subagent.completed` / `subagent.failed` |
//! | OpenCode | `session` rows with a `parent_id` in `opencode.db` | its last reply has a finish reason or an error |
//!
//! Copilot and OpenCode keep several subagents in one file, so a subagent's `path` there is
//! `<file>/<subagent id>`, a name no real file can have. Checked with Qwen Code 0.30.2, Gemini CLI 0.73.0,
//! GitHub Copilot CLI 1.0.127 and OpenCode 1.19.6 in an empty home with a stand-in model server.

use super::*;
use crate::agent_files::Homes;
use crate::session_db;

const OPENCODE_DB: &str = "opencode.db";
const EVENTS: &str = "events.jsonl";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Store {
    Qwen,
    Gemini,
    Copilot,
    OpenCode,
}

/// The store a session or subagent path belongs to, by the folder it lies in.
fn store(homes: &Homes, path: &Path) -> Option<Store> {
    [
        (Store::Qwen, homes.place(".qwen/projects")),
        (Store::Gemini, homes.place(".gemini/tmp")),
        (Store::Copilot, homes.place(".copilot/session-state")),
        (Store::OpenCode, homes.place(".local/share/opencode").join(OPENCODE_DB)),
    ]
    .into_iter()
    .find_map(|(store, dir)| path.starts_with(dir).then_some(store))
}

pub fn is_record(homes: &Homes, path: &Path) -> bool {
    store(homes, path).is_some()
}

/// The record of session `id` that agent `agent` runs in `cwd`.
pub fn session(homes: &Homes, agent: &str, id: &str, cwd: &Path) -> Option<PathBuf> {
    if !sessions::safe_id(id) {
        return None;
    }
    match agent {
        "qwen" => Some(crate::agent_files::qwen_chats(homes, cwd).join(format!("{id}.jsonl"))),
        "gemini" => Some(crate::agent_files::gemini_chats(homes, cwd)?.join(id)),
        "copilot" => Some(homes.place(".copilot/session-state").join(id).join(EVENTS)),
        "opencode" => Some(homes.place(".local/share/opencode").join(OPENCODE_DB).join(id)),
        _ => None,
    }
}

/// The subagents of a session named by `session`, or `None` when it is not one of these agents'.
pub fn list(homes: &Homes, session: &Path, leader: Option<Leader>) -> Option<Vec<Subagent>> {
    let now = SystemTime::now();
    Some(match store(homes, session)? {
        Store::Qwen => {
            let id = session.file_stem()?;
            let dir = session.parent()?.parent()?.join("subagents").join(id);
            let mut files = Vec::new();
            collect(&dir, &mut files);
            files.iter().filter_map(|p| qwen(p, now, leader)).collect()
        }
        Store::Gemini => fs::read_dir(session)
            .into_iter()
            .flatten()
            .flatten()
            .take(MAX_FILES)
            .filter_map(|e| gemini(&e.path(), now, leader))
            .collect(),
        Store::Copilot => copilot(session, now, leader),
        Store::OpenCode => opencode(homes, session, now, leader),
    })
}

/// One subagent read again, for the transcript view.
pub fn agent(homes: &Homes, path: &Path, leader: Option<Leader>) -> Option<Subagent> {
    let now = SystemTime::now();
    match store(homes, path)? {
        Store::Qwen => qwen(path, now, leader),
        Store::Gemini => gemini(path, now, leader),
        Store::Copilot => copilot(path.parent()?, now, leader)
            .into_iter()
            .find(|a| a.path == path),
        Store::OpenCode => {
            let rows = opencode_rows(homes, &format!("where id = '{}'", id_of(path)?));
            opencode_agent(path.parent()?, rows.first()?, now, leader)
        }
    }
}

/// The transcript of a subagent, or `None` when it is not one of these agents'.
pub fn log(homes: &Homes, path: &Path) -> Option<Vec<Entry>> {
    let store = store(homes, path)?;
    let mut entries: Vec<Entry> = match store {
        Store::Qwen => tail_lines(path, LOG_TAIL).iter().flat_map(qwen_entries).collect(),
        Store::Gemini => gemini_entries(tail_lines(path, LOG_TAIL)),
        Store::Copilot => {
            let id = id_of(path)?;
            tail_lines(path.parent()?, COPILOT_TAIL)
                .iter()
                .filter(|v| v["agentId"] == id)
                .flat_map(copilot_entries)
                .collect()
        }
        Store::OpenCode => opencode_entries(homes, id_of(path)?),
    };
    let skip = entries.len().saturating_sub(MAX_ENTRIES);
    entries.drain(..skip);
    Some(entries)
}

/// Whether a saved tab may show this path: a record inside an agent's own folder, links resolved.
pub fn readable(homes: &Homes, path: &Path) -> bool {
    if path.components().any(|c| c == std::path::Component::ParentDir) {
        return false;
    }
    let Some(store) = store(homes, path) else {
        return false;
    };
    let name_ends = |suffix: &str| path.file_name().is_some_and(|n| n.to_string_lossy().ends_with(suffix));
    let (root, file) = match store {
        Store::Qwen if name_ends(".jsonl") && path.components().any(|c| c.as_os_str() == "subagents") => {
            (homes.place(".qwen/projects"), path)
        }
        Store::Gemini if name_ends(".jsonl") => (homes.place(".gemini/tmp"), path),
        Store::Copilot | Store::OpenCode if id_of(path).is_some() => {
            let Some(file) = path.parent() else { return false };
            let root = if store == Store::Copilot {
                homes.place(".copilot/session-state")
            } else {
                homes.place(".local/share/opencode")
            };
            (root, file)
        }
        _ => return false,
    };
    file.strip_prefix(&root)
        .ok()
        .and_then(|rel| session_db::inside(&root, &rel.to_string_lossy()))
        .is_some()
}

/// The file that changes when a subagent in a shared file writes.
pub fn changing_file(path: &Path) -> Option<PathBuf> {
    let file = path.parent()?;
    if file.file_name()? == OPENCODE_DB {
        // SQLite writes to the log beside the database first.
        let wal = file.with_file_name(format!("{OPENCODE_DB}-wal"));
        return Some(if wal.is_file() { wal } else { file.to_path_buf() });
    }
    (file.file_name()? == EVENTS).then(|| file.to_path_buf())
}

const MAX_FILES: usize = 500;
/// One Copilot file holds the session and all its subagents, so more of it is read.
const COPILOT_TAIL: u64 = 4 << 20;

fn id_of(path: &Path) -> Option<&str> {
    let id = path.file_name()?.to_str()?;
    sessions::safe_id(id).then_some(id)
}

/// When a subagent whose record has no end works (`working`).
enum Works {
    /// While its tab's agent is in a turn.
    InTurn,
    /// On its own: when it wrote lately, or while a tool call of its own has no result (`calling`).
    Alone { calling: bool },
}

/// The state of a subagent whose record has no end.
fn open_state(leader: Option<Leader>, started: SystemTime, at: SystemTime, now: SystemTime, works: Works) -> State {
    let quiet = now.duration_since(at).unwrap_or_default() > QUIET_LIMIT;
    let (outlives, calling) = match works {
        Works::InTurn => (false, false),
        Works::Alone { calling } => (true, calling),
    };
    let runs = |l: &Leader| owned(Some(l.start), started, at) && working(l.turn, outlives, quiet, calling);
    if leader.as_ref().is_some_and(runs) {
        State::Running
    } else {
        State::Unknown
    }
}

struct Found<'a> {
    id: &'a str,
    name: Option<&'a str>,
    kind: Option<&'a str>,
    started: SystemTime,
    /// Its last write.
    at: SystemTime,
    path: PathBuf,
    parent: Option<&'a str>,
}

fn subagent(found: Found<'_>, state: State, now: SystemTime) -> Option<Subagent> {
    if !sessions::safe_id(found.id) {
        return None;
    }
    let kind = found.kind.map(first_line).filter(|k| !k.is_empty()).unwrap_or_else(|| "agent".into());
    let end = if state == State::Running { now } else { found.at };
    Some(Subagent {
        id: found.id.to_owned(),
        name: found.name.map(first_line).filter(|n| !n.is_empty()).unwrap_or_else(|| kind.clone()),
        kind,
        state,
        started: found.started,
        elapsed: end.duration_since(found.started).unwrap_or_default(),
        path: found.path,
        pane: None,
        parent: found.parent.map(str::to_owned),
        depth: if found.parent.is_some() { 2 } else { 1 },
    })
}

fn time(value: &Value) -> Option<SystemTime> {
    sessions::parse_time(value.as_str()?)
}

// Qwen Code.

fn qwen(path: &Path, now: SystemTime, leader: Option<Leader>) -> Option<Subagent> {
    let meta: Value = {
        let mut text = String::new();
        File::open(path.with_extension("meta.json"))
            .ok()?
            .take(FIRST_LINE_MAX)
            .read_to_string(&mut text)
            .ok()?;
        serde_json::from_str(&text).ok()?
    };
    let started = time(&meta["createdAt"])?;
    let written = fs::metadata(path).and_then(|m| m.modified()).ok();
    let ended = time(&meta["lastUpdatedAt"]);
    let at = written.max(ended).unwrap_or(started);
    let state = match meta["status"].as_str() {
        Some("completed") => State::Done,
        Some("failed") => State::Failed,
        Some("cancelled") => State::Cancelled,
        _ if meta["isBackgrounded"] == true => {
            open_state(leader, started, at, now, Works::Alone { calling: qwen_calling(path) })
        }
        _ => open_state(leader, started, at, now, Works::InTurn),
    };
    let found = Found {
        id: meta["agentId"].as_str()?,
        name: meta["description"].as_str(),
        kind: meta["agentType"].as_str(),
        started,
        at,
        path: path.to_path_buf(),
        parent: meta["parentAgentId"].as_str().filter(|p| !p.is_empty()),
    };
    subagent(found, state, now)
}

/// Whether a tool call of the last turn has no result yet.
fn qwen_calling(path: &Path) -> bool {
    static CALLING: sessions::VersionCache<bool> = sessions::VersionCache::new();
    let Ok(file) = fs::metadata(path) else {
        return false;
    };
    CALLING.get(path, &file, || {
        let mut open: HashSet<String> = HashSet::new();
        for line in tail_lines(path, LOG_TAIL) {
            if line["type"] == "user" {
                open.clear();
            }
            for part in line["message"]["parts"].as_array().into_iter().flatten() {
                if let Some(id) = part["functionCall"]["id"].as_str() {
                    open.insert(id.to_owned());
                } else if let Some(id) = part["functionResponse"]["id"].as_str() {
                    open.remove(id);
                }
            }
        }
        !open.is_empty()
    })
}

fn qwen_entries(value: &Value) -> Vec<Entry> {
    match value["type"].as_str() {
        Some(role @ ("user" | "assistant" | "tool_result")) => {
            parts(&value["message"]["parts"], role == "user")
        }
        _ => Vec::new(),
    }
}

/// `Content.parts` of the Gemini API: text, calls and their answers.
fn parts(parts: &Value, user: bool) -> Vec<Entry> {
    let entry = |part: &Value| {
        if part["thought"] == true {
            return None;
        }
        if let Some(text) = part["text"].as_str() {
            let text = clean(text)?;
            return Some(if user { Entry::Prompt(text) } else { Entry::Text(text) });
        }
        let call = &part["functionCall"];
        if let Some(name) = call["name"].as_str() {
            return Some(Entry::Tool { name: first_line(name), summary: tool_summary(&call["args"]) });
        }
        let response = &part["functionResponse"]["response"];
        let failed = response["error"].is_string();
        let text = response["error"].as_str().or_else(|| response["output"].as_str())?;
        Some(result_entry(text, failed))
    };
    parts.as_array().into_iter().flatten().filter_map(entry).collect()
}

// Gemini CLI.

fn gemini(path: &Path, now: SystemTime, leader: Option<Leader>) -> Option<Subagent> {
    if path.extension()? != "jsonl" {
        return None;
    }
    let head = first_json(path).filter(|h| h["kind"] == "subagent")?;
    let started = time(&head["startTime"])?;
    let at = fs::metadata(path).ok()?.modified().ok()?;
    let lines = tail_lines(path, LOG_TAIL);
    let finished = lines.iter().any(|v| {
        v["toolCalls"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|c| c["name"] == "complete_task" && c["status"] == "success")
    });
    // Its task is the only name the record has.
    let task = sessions::json_lines(path)
        .take(8)
        .find(|v| v["type"] == "user")
        .and_then(|v| v["content"][0]["text"].as_str().map(str::to_owned));
    // A Gemini CLI subagent runs inside a tool call, so it ends with the turn.
    let state = if finished { State::Done } else { open_state(leader, started, at, now, Works::InTurn) };
    let found = Found {
        id: head["sessionId"].as_str()?,
        name: task.as_deref(),
        kind: None,
        started,
        at,
        path: path.to_path_buf(),
        parent: None,
    };
    subagent(found, state, now)
}

/// A message is written again each time it changes, so only its last version counts.
fn gemini_entries(lines: Vec<Value>) -> Vec<Entry> {
    let mut last: HashMap<String, usize> = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        if let Some(id) = line["id"].as_str() {
            last.insert(id.to_owned(), i);
        }
    }
    let latest = |(i, line): (usize, &Value)| line["id"].as_str().is_some_and(|id| last.get(id) == Some(&i));
    lines
        .iter()
        .enumerate()
        .filter(|l| latest((l.0, l.1)))
        .flat_map(|(_, line)| {
            if line["type"] == "user" {
                return parts(&line["content"], true);
            }
            let text = line["content"].as_str().and_then(clean).map(Entry::Text);
            let calls = line["toolCalls"].as_array().into_iter().flatten().filter_map(|c| {
                let name = c["name"].as_str()?;
                // The final answer is the argument of this call.
                let result = &c["args"]["result"];
                if name == "complete_task"
                    && let Some(answer) = result.as_str().or_else(|| result["response"].as_str()).and_then(clean)
                {
                    return Some(Entry::Text(answer));
                }
                Some(Entry::Tool { name: first_line(name), summary: tool_summary(&c["args"]) })
            });
            text.into_iter().chain(calls).collect()
        })
        .collect()
}

// GitHub Copilot CLI.

fn copilot(events: &Path, now: SystemTime, leader: Option<Leader>) -> Vec<Subagent> {
    static CACHE: sessions::VersionCache<Vec<Value>> = sessions::VersionCache::new();
    let Ok(meta) = fs::metadata(events) else {
        return Vec::new();
    };
    // Only what the list needs is kept: start and end events, and each subagent's last write and open calls.
    let found = CACHE.get(events, &meta, || {
        let mut found: Vec<Value> = Vec::new();
        for event in tail_lines(events, COPILOT_TAIL) {
            let Some(id) = event["agentId"].as_str() else {
                continue;
            };
            let kind = event["type"].as_str().unwrap_or_default();
            if kind == "subagent.started" && found.iter().all(|f| f["id"] != id) {
                found.push(serde_json::json!({
                    "id": id,
                    "name": event["data"]["agentDescription"].as_str().map(first_line),
                    "kind": event["data"]["agentName"].as_str().map(first_line),
                    "background": event["data"]["executionMode"] != "sync",
                    "started": event["timestamp"],
                    "calls": {},
                }));
            }
            if let Some(f) = found.iter_mut().find(|f| f["id"] == id) {
                f["at"] = event["timestamp"].clone();
                if let (Some(call), Some(calls)) = (event["data"]["toolCallId"].as_str(), f["calls"].as_object_mut()) {
                    if kind == "tool.execution_start" {
                        calls.insert(call.to_owned(), Value::Null);
                    } else if kind == "tool.execution_complete" {
                        calls.remove(call);
                    }
                }
                // More work after an end opens it again.
                f["end"] = match kind {
                    "subagent.completed" => "done".into(),
                    "subagent.failed" => "failed".into(),
                    _ => Value::Null,
                };
            }
        }
        found
    });
    let read = |f: &Value| {
        let started = time(&f["started"])?;
        let at = time(&f["at"]).unwrap_or(started);
        let state = match f["end"].as_str() {
            Some("done") => State::Done,
            Some(_) => State::Failed,
            None if f["background"] == true => {
                let calling = f["calls"].as_object().is_some_and(|c| !c.is_empty());
                open_state(leader, started, at, now, Works::Alone { calling })
            }
            None => open_state(leader, started, at, now, Works::InTurn),
        };
        let id = f["id"].as_str()?;
        let found = Found {
            id,
            name: f["name"].as_str(),
            kind: f["kind"].as_str(),
            started,
            at,
            path: events.join(id),
            parent: None,
        };
        subagent(found, state, now)
    };
    found.iter().filter_map(read).collect()
}

fn copilot_entries(event: &Value) -> Vec<Entry> {
    let data = &event["data"];
    match event["type"].as_str().unwrap_or_default() {
        "user.message" => data["content"].as_str().and_then(clean).map(Entry::Prompt).into_iter().collect(),
        "assistant.message" => data["content"].as_str().and_then(clean).map(Entry::Text).into_iter().collect(),
        "tool.execution_start" => data["toolName"]
            .as_str()
            .map(|name| Entry::Tool { name: first_line(name), summary: tool_summary(&data["arguments"]) })
            .into_iter()
            .collect(),
        "tool.execution_complete" => {
            let failed = data["success"] == false;
            let text = data["result"]["content"].as_str().or_else(|| data["error"]["message"].as_str());
            text.map(|t| result_entry(t, failed)).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

// OpenCode.

/// The lists are read every few seconds, so a query runs again only after the database changed.
fn opencode_rows(homes: &Homes, filter: &str) -> Vec<Value> {
    type Stamp = Option<(u64, SystemTime)>;
    static LAST: std::sync::Mutex<Option<(PathBuf, [Stamp; 2], String, Vec<Value>)>> = std::sync::Mutex::new(None);
    let db = homes.place(".local/share/opencode").join(OPENCODE_DB);
    let stamp = |path: &Path| fs::metadata(path).and_then(|m| Ok((m.len(), m.modified()?))).ok();
    let version = [stamp(&db), stamp(&db.with_file_name(format!("{OPENCODE_DB}-wal")))];
    let last = || LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((of, at, query, rows)) = &*last()
        && (of, at, query.as_str()) == (&db, &version, filter)
    {
        return rows.clone();
    }
    let rows = read_opencode_rows(homes, filter);
    *last() = Some((db, version, filter.to_owned(), rows.clone()));
    rows
}

fn read_opencode_rows(homes: &Homes, filter: &str) -> Vec<Value> {
    session_db::rows(
        &homes.place(".local/share/opencode"),
        OPENCODE_DB,
        "session",
        "substr(id, 1, 100) as id, substr(parent_id, 1, 100) as parent, substr(title, 1, 200) as title, \
         substr(agent, 1, 60) as agent, time_created, time_updated, \
         (select substr(coalesce(json_extract(m.data, '$.error.name'), json_extract(m.data, '$.finish'), \
         json_extract(m.data, '$.role')), 1, 60) \
         from message m where m.session_id = session.id order by m.id desc limit 1) as last",
        filter,
    )
}

fn opencode(homes: &Homes, session: &Path, now: SystemTime, leader: Option<Leader>) -> Vec<Subagent> {
    let (Some(root), Some(db)) = (id_of(session), session.parent()) else {
        return Vec::new();
    };
    let rows = opencode_rows(homes, "where parent_id is not null order by time_created desc");
    // Follow the parents down from this session.
    let mut ours: HashSet<&str> = HashSet::from([root]);
    loop {
        let before = ours.len();
        ours.extend(rows.iter().filter_map(|r| {
            let parent = r["parent"].as_str()?;
            ours.contains(parent).then(|| r["id"].as_str())?
        }).collect::<Vec<_>>());
        if ours.len() == before {
            break;
        }
    }
    rows.iter()
        .filter(|r| r["id"].as_str().is_some_and(|id| id != root && ours.contains(id)))
        .filter_map(|r| {
            let mut agent = opencode_agent(db, r, now, leader)?;
            if agent.parent.as_deref() == Some(root) {
                (agent.parent, agent.depth) = (None, 1);
            }
            Some(agent)
        })
        .collect()
}

fn opencode_agent(db: &Path, row: &Value, now: SystemTime, leader: Option<Leader>) -> Option<Subagent> {
    let ms = |v: &Value| Some(SystemTime::UNIX_EPOCH + Duration::from_millis(v.as_u64()?));
    let started = ms(&row["time_created"])?;
    let at = ms(&row["time_updated"])?.max(started);
    let state = match row["last"].as_str() {
        Some("MessageAbortedError") => State::Cancelled,
        Some(error) if error.ends_with("Error") => State::Failed,
        // A reply that asks for tools goes on; a user message waits for a reply.
        Some("user" | "assistant" | "tool-calls" | "unknown") | None => {
            open_state(leader, started, at, now, Works::InTurn)
        }
        Some(_) => State::Done,
    };
    let id = row["id"].as_str()?;
    let found = Found {
        id,
        // OpenCode appends "(@general subagent)" to the title.
        name: row["title"].as_str().map(|t| t.split(" (@").next().unwrap_or(t)),
        kind: row["agent"].as_str(),
        started,
        at,
        path: db.join(id),
        parent: row["parent"].as_str(),
    };
    subagent(found, state, now)
}

fn opencode_entries(homes: &Homes, id: &str) -> Vec<Entry> {
    // Newest first, so the row limit keeps the end of a long transcript.
    let mut rows = session_db::rows(
        &homes.place(".local/share/opencode"),
        OPENCODE_DB,
        "part",
        "json_extract(data, '$.type') as type, \
         (select json_extract(m.data, '$.role') from message m where m.id = part.message_id) as role, \
         substr(json_extract(data, '$.text'), 1, 4000) as text, \
         substr(json_extract(data, '$.tool'), 1, 60) as tool, \
         substr(coalesce(json_extract(data, '$.state.input.command'), json_extract(data, '$.state.input.filePath'), \
         json_extract(data, '$.state.input.pattern'), json_extract(data, '$.state.input.url'), \
         json_extract(data, '$.state.title'), json_extract(data, '$.state.input.description')), 1, 200) as summary, \
         substr(json_extract(data, '$.state.output'), 1, 1000) as output, \
         substr(json_extract(data, '$.state.error'), 1, 1000) as error",
        &format!("where session_id = '{id}' and json_extract(data, '$.type') in ('text', 'tool') order by id desc"),
    );
    rows.reverse();
    rows.iter()
        .flat_map(|r| {
            if let Some(text) = r["text"].as_str().and_then(clean) {
                return vec![if r["role"] == "user" { Entry::Prompt(text) } else { Entry::Text(text) }];
            }
            let Some(name) = r["tool"].as_str() else {
                return Vec::new();
            };
            let summary = r["summary"].as_str().map(first_line).unwrap_or_default();
            let mut entries = vec![Entry::Tool { name: first_line(name), summary }];
            let error = r["error"].as_str();
            if let Some(text) = error.or_else(|| r["output"].as_str()) {
                entries.push(result_entry(text, error.is_some()));
            }
            entries
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::fixtures;

    const QWEN: &str = ".qwen/projects/-work-shop/subagents/lead/agent-a.jsonl";
    const GEMINI: &str = ".gemini/tmp/shop/chats/lead/child.jsonl";
    const COPILOT: &str = ".copilot/session-state/lead/events.jsonl";
    const OPENCODE: &str = ".local/share/opencode/opencode.db";
    const OPENCODE_LEAD: &str = "ses_d8576730cffePLhV5PTDoHmLBq";

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-other-subagents-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dunce::canonicalize(dir).unwrap())
        }

        fn homes(&self) -> Homes {
            Homes::plain(&self.0)
        }

        fn write(&self, rel: &str, text: &str) -> PathBuf {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        /// False on a computer without `sqlite3`.
        fn write_db(&self) -> bool {
            let path = self.write(OPENCODE, "");
            fs::remove_file(&path).unwrap();
            std::process::Command::new("sqlite3")
                .arg(&path)
                .arg(fixture("opencode/db.sql"))
                .status()
                .is_ok_and(|s| s.success())
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(rel: &str) -> String {
        fixtures::text(&format!("subagents/{rel}"))
    }

    /// Name, kind and state of the subagents of the session `id`, and what the first one wrote.
    fn read(home: &Home, agent: &str, id: &str) -> (Vec<(String, String, State)>, Vec<Entry>) {
        let homes = home.homes();
        let session = session(&homes, agent, id, Path::new("/work/shop")).unwrap();
        let agents = list(&homes, &session, None).unwrap();
        for a in &agents {
            assert!(readable(&homes, &a.path), "{:?}", a.path);
            assert_eq!(super::agent(&homes, &a.path, None).unwrap().state, a.state);
        }
        let entries = agents.first().map(|a| log(&homes, &a.path).unwrap()).unwrap_or_default();
        (agents.into_iter().map(|a| (a.name, a.kind, a.state)).collect(), entries)
    }

    fn check(entries: &[Entry]) {
        let has = |want: &str| entries.iter().any(|e| format!("{e:?}").contains(want));
        assert!(matches!(&entries[0], Entry::Prompt(p) if p.contains("CHILDWORK")), "{entries:?}");
        assert!(has("echo child-output") && has("child-output") && has("Child report"), "{entries:?}");
    }

    fn one(name: &str, kind: &str, state: State) -> Vec<(String, String, State)> {
        vec![(name.into(), kind.into(), state)]
    }

    /// Each agent's own records, from a run with a stand-in model server.
    #[test]
    fn contract_recorded_subagents() {
        let home = Home::new("recorded");
        home.write(QWEN, &fixture("qwen/agent.jsonl"));
        let meta = home.write(&QWEN.replace(".jsonl", ".meta.json"), &fixture("qwen/agent.meta.json"));
        let (agents, entries) = read(&home, "qwen", "lead");
        assert_eq!(agents, one("Check the example", "general-purpose", State::Done));
        check(&entries);
        for (status, state) in
            [("failed", State::Failed), ("cancelled", State::Cancelled), ("running", State::Unknown)]
        {
            fs::write(&meta, fixture("qwen/agent.meta.json").replace("completed", status)).unwrap();
            assert_eq!(read(&home, "qwen", "lead").0[0].2, state);
        }

        home.write(".gemini/projects.json", r#"{"projects":{"/work/shop":"shop"}}"#);
        home.write(GEMINI, &fixture("gemini/agent.jsonl"));
        let (agents, entries) = read(&home, "gemini", "lead");
        assert_eq!(agents, one("CHILDWORK check the example", "agent", State::Done));
        check(&entries);

        home.write(COPILOT, &fixture("copilot/events.jsonl"));
        let (agents, entries) = read(&home, "copilot", "lead");
        assert_eq!(agents, one("Check the example", "explore", State::Done));
        check(&entries);

        if home.write_db() {
            let (agents, entries) = read(&home, "opencode", OPENCODE_LEAD);
            assert_eq!(agents, one("Check the example", "general", State::Done));
            check(&entries);
        }
    }

    /// An open record counts as running only while its tab's agent is in a turn.
    #[test]
    fn an_open_record_runs_only_with_its_turn() {
        let home = Home::new("open");
        let text: String = fixture("copilot/events.jsonl")
            .lines()
            .filter(|l| !l.contains("subagent.completed"))
            .map(|l| format!("{l}\n"))
            .collect();
        let session = home.write(COPILOT, &text);
        let start = sessions::parse_time("2026-12-15T16:00:00.000Z").unwrap();
        let state = |turn| list(&home.homes(), &session, Some(Leader { start, turn })).unwrap()[0].state;
        assert_eq!((state(true), state(false)), (State::Running, State::Unknown));
    }

    /// A background one does not depend on the turn. Quiet for long, it works only inside a tool call.
    #[test]
    fn a_quiet_background_record_runs_only_in_a_tool_call() {
        let home = Home::new("background");
        let start = sessions::parse_time("2026-12-15T16:00:00.000Z").unwrap();
        let later = SystemTime::now() + QUIET_LIMIT + Duration::from_secs(60);
        let without = |text: &str, marks: &[&str]| -> String {
            text.lines()
                .filter(|l| !marks.iter().any(|m| l.contains(m)))
                .map(|l| format!("{l}\n"))
                .collect()
        };
        let events = fixture("copilot/events.jsonl").replace("\"sync\"", "\"background\"");
        let mut meta: Value = serde_json::from_str(&fixture("qwen/agent.meta.json")).unwrap();
        (meta["status"], meta["isBackgrounded"]) = ("running".into(), true.into());
        home.write(&QWEN.replace(".jsonl", ".meta.json"), &meta.to_string());
        let cases: [(&[&str], State); 2] = [
            (&["subagent.completed"], State::Unknown),
            (&["subagent.completed", "tool.execution_complete", "functionResponse"], State::Running),
        ];
        for (marks, want) in cases {
            let events = home.write(COPILOT, &without(&events, marks));
            let log = home.write(QWEN, &without(&fixture("qwen/agent.jsonl"), marks));
            for turn in [false, true] {
                let leader = Some(Leader { start, turn });
                assert_eq!(copilot(&events, later, leader)[0].state, want, "copilot, {turn}");
                assert_eq!(qwen(&log, later, leader).unwrap().state, want, "qwen, {turn}");
            }
        }
    }

    #[test]
    fn only_records_inside_the_agents_folders_are_readable() {
        let home = Home::new("readable");
        let homes = home.homes();
        home.write(QWEN, "");
        home.write(COPILOT, "");
        home.write("secret.jsonl", "");
        let is = |rel: &str| readable(&homes, &home.0.join(rel));
        assert!(is(QWEN));
        assert!(is(&format!("{COPILOT}/child")));
        for rel in [
            COPILOT,
            "secret.jsonl",
            ".qwen/projects/../../secret.jsonl",
            ".qwen/projects/-work-shop/chats/lead.jsonl",
            ".copilot/session-state/lead/events.jsonl/..",
            ".local/share/opencode/opencode.db/a' or 1",
        ] {
            assert!(!is(rel), "{rel}");
        }
        #[cfg(unix)]
        {
            let link = ".qwen/projects/-work-shop/subagents/lead/agent-link.jsonl";
            std::os::unix::fs::symlink(home.0.join("secret.jsonl"), home.0.join(link)).unwrap();
            assert!(!is(link));
        }
        assert_eq!(super::session(&homes, "copilot", "../x", Path::new("/work/shop")), None);
        assert_eq!(super::session(&homes, "amp", "lead", Path::new("/work/shop")), None);
    }

    /// Records are untrusted: whatever they hold, reading them must not panic.
    #[test]
    fn malformed_records_never_panic() {
        let home = Home::new("malformed");
        let homes = home.homes();
        home.write(".gemini/projects.json", r#"{"projects":{"/work/shop":"shop"}}"#);
        let mut seed = 7u64;
        for round in 0..300 {
            // Cuts and replaces pieces of a real record.
            let change = |text: String, seed: &mut u64| {
                let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
                for _ in 0..3 {
                    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let n = (*seed >> 33) as usize;
                    let i = n % lines.len();
                    lines[i] = match n % 5 {
                        0 => "[]".into(),
                        1 => "null".into(),
                        2 => lines[i].chars().take(n % 200).collect(),
                        3 => lines[i].replace('{', "[").replace('}', "]"),
                        _ => lines[i].replacen(":\"", ":[\"", 1).replacen("\",", "\"],", 1),
                    };
                }
                lines.join("\n")
            };
            home.write(QWEN, &change(fixture("qwen/agent.jsonl"), &mut seed));
            let meta = if round % 2 == 0 { fixture("qwen/agent.meta.json") } else { change(fixture("qwen/agent.meta.json"), &mut seed) };
            home.write(&QWEN.replace(".jsonl", ".meta.json"), &meta);
            home.write(GEMINI, &change(fixture("gemini/agent.jsonl"), &mut seed));
            home.write(COPILOT, &change(fixture("copilot/events.jsonl"), &mut seed));
            for agent in ["qwen", "gemini", "copilot"] {
                let Some(session) = session(&homes, agent, "lead", Path::new("/work/shop")) else { continue };
                for a in list(&homes, &session, None).unwrap() {
                    log(&homes, &a.path);
                }
            }
            for path in [QWEN, GEMINI] {
                log(&homes, &home.0.join(path));
            }
        }
        home.write(OPENCODE, "not a database");
        let session = session(&homes, "opencode", "ses_a", Path::new("/work/shop")).unwrap();
        assert_eq!(list(&homes, &session, None), Some(Vec::new()));
    }
}
