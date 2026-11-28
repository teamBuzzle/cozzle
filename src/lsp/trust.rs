//! 언어 기능 사용자 설정: 신뢰한 폴더, 워크스페이스 안 서버 허용, 서버 경로.
//!
//! `~/.config/cozzle/language.json`에 둔다. 언어 서버는 프로젝트의 빌드 스크립트·
//! 매크로·플러그인을 실행할 수 있어서, 사용자가 신뢰한 폴더에서만 띄운다.
//! 워크스페이스 안 파일로는 이 값을 바꿀 수 없다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    /// 신뢰한 폴더. 그 안의 파일 모두에 언어 서버를 띄운다.
    pub trusted: Vec<PathBuf>,
    /// 워크스페이스 안 node_modules/.bin 서버도 쓴다. 기본 끔.
    pub local_servers: bool,
    /// 서버 id → 실행 파일 절대 경로.
    pub servers: BTreeMap<String, String>,
}

impl Store {
    fn from_json(value: &Value) -> Self {
        Self {
            trusted: value["trusted"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(PathBuf::from)
                        .filter(|p| p.is_absolute())
                        .collect()
                })
                .unwrap_or_default(),
            local_servers: value["localServers"].as_bool().unwrap_or(false),
            servers: value["servers"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .filter_map(|(id, p)| Some((id.clone(), p.as_str()?.trim().to_owned())))
                        .filter(|(_, p)| !p.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "trusted": self.trusted,
            "localServers": self.local_servers,
            "servers": self.servers,
        })
    }

    /// `folder`가 신뢰한 폴더이거나 그 안에 있다.
    pub fn is_trusted(&self, folder: &Path) -> bool {
        self.trusted.iter().any(|t| folder.starts_with(t))
    }
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/cozzle/language.json"))
}

/// 처음 읽은 뒤로는 메모리 값을 쓴다. 바꿀 때는 `update`로 파일과 함께 바꾼다.
static CACHE: Mutex<Option<Store>> = Mutex::new(None);

pub fn get() -> Store {
    CACHE
        .lock()
        .unwrap()
        .get_or_insert_with(|| {
            path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .map(|v| Store::from_json(&v))
                .unwrap_or_default()
        })
        .clone()
}

/// 바꾸고 저장한다. 저장에 실패해도 이번 실행 동안은 바뀐 값을 쓴다.
pub fn update(f: impl FnOnce(&mut Store)) -> Result<(), String> {
    let mut store = get();
    f(&mut store);
    *CACHE.lock().unwrap() = Some(store.clone());
    let path = path().ok_or("홈 폴더를 찾지 못했습니다")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&store.to_json()).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// 테스트에서 사용자 파일을 건드리지 않고 값을 바꾼다.
#[cfg(test)]
pub fn set_for_test(store: Store) {
    *CACHE.lock().unwrap() = Some(store);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_covers_subfolders_and_round_trips() {
        let store = Store {
            trusted: vec![PathBuf::from("/w/app")],
            local_servers: true,
            servers: BTreeMap::from([("rust".into(), "/opt/ra".into())]),
        };
        assert!(store.is_trusted(Path::new("/w/app")));
        assert!(store.is_trusted(Path::new("/w/app/crates/x")));
        assert!(!store.is_trusted(Path::new("/w/application")));
        assert!(!store.is_trusted(Path::new("/w")));
        assert_eq!(Store::from_json(&store.to_json()), store);
        // 상대 경로 신뢰는 받지 않고, 로컬 서버는 기본 끔.
        let odd = Store::from_json(&json!({"trusted": ["rel"]}));
        assert!(odd.trusted.is_empty() && !odd.local_servers);
    }
}
