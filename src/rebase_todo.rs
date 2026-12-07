//! 그래프의 커밋 지우기·합치기·메시지 고치기. 앱이 `git rebase -i`를 돌리면서 `cozzle-cli`를 편집기로
//! 세우고, git이 그것을 부르면 여기서 할 일 목록과 메시지를 쓴다. 파일 경로는 환경 변수로만 받아
//! 셸 문자열에 값이 끼지 않게 한다.

/// 할 일(`drop|squash|reword <전체 해시>`) 한 줄이 든 파일.
pub const PLAN_ENV: &str = "COZZLE_REBASE_PLAN";
/// 합치거나 고친 커밋에 쓸 메시지 파일.
pub const MESSAGE_ENV: &str = "COZZLE_REBASE_MESSAGE";

/// 할 일 목록에서 `hash`의 pick 줄 동사를 계획대로 바꾼다. 맞는 줄이 꼭 하나여야 한다.
pub fn apply(todo: &str, plan: &str) -> Result<String, String> {
    let bad = || crate::i18n::tr("graph.error.rebase_plan").to_owned();
    let (verb, hash) = plan.trim().split_once(' ').ok_or_else(bad)?;
    if !matches!(verb, "drop" | "squash" | "reword") || hash.len() < 7 {
        return Err(bad());
    }
    let mut hits = 0;
    let mut out: Vec<String> = todo
        .lines()
        .map(|line| {
            let mut words = line.split_whitespace();
            match (words.next(), words.next()) {
                (Some("pick" | "p"), Some(sha))
                    if sha.len() >= 4
                        && sha.bytes().all(|b| b.is_ascii_hexdigit())
                        && hash.starts_with(sha) =>
                {
                    hits += 1;
                    let rest = line
                        .trim_start()
                        .split_once(char::is_whitespace)
                        .map_or("", |r| r.1);
                    format!("{verb} {}", rest.trim_start())
                }
                _ => line.to_owned(),
            }
        })
        .collect();
    if hits != 1 {
        return Err(bad());
    }
    out.push(String::new());
    Ok(out.join("\n"))
}

/// `cozzle-cli rebase-todo <할 일 파일>`: git이 덧붙인 마지막 인자가 할 일 파일이다.
pub fn edit_todo(args: &[String]) -> Result<(), String> {
    let path = args.last().ok_or("")?;
    let plan_path = std::env::var_os(PLAN_ENV).ok_or("")?;
    let plan = std::fs::read_to_string(plan_path).map_err(|e| e.to_string())?;
    let todo = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    std::fs::write(path, apply(&todo, &plan)?).map_err(|e| e.to_string())
}

/// `cozzle-cli rebase-message <메시지 파일>`: 준비한 메시지가 있으면 덮어쓰고, 없으면 git이 쓴 대로 둔다.
pub fn write_message(args: &[String]) -> Result<(), String> {
    let Some(source) = std::env::var_os(MESSAGE_ENV) else {
        return Ok(());
    };
    let path = args.last().ok_or("")?;
    let message = std::fs::read_to_string(source).map_err(|e| e.to_string())?;
    std::fs::write(path, message).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::apply;

    #[test]
    fn rewrites_exactly_one_pick() {
        let todo = "pick 1111aaa first\npick 2222bbb second\n# comment\n";
        let hash = "2222bbbccc";
        assert_eq!(
            apply(todo, &format!("squash {hash}")).unwrap(),
            "pick 1111aaa first\nsquash 2222bbb second\n# comment\n"
        );
        assert_eq!(
            apply("p 2222bbb second\n", &format!("drop {hash}\n")).unwrap(),
            "drop 2222bbb second\n"
        );
        // 없는 커밋, 모르는 동사, 같은 줄이 둘이면 거절한다(git이 리베이스를 그만둔다).
        assert!(apply(todo, "drop 3333cccddd").is_err());
        assert!(apply(todo, &format!("exec {hash}")).is_err());
        assert!(apply("pick 2222 a\npick 2222b b\n", "drop 2222bbbccc").is_err());
    }
}

#[cfg(test)]
mod prop_tests {
    use super::apply;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn apply_never_panics(todo in "[pickdrsqu a-f0-9가\n\t]{0,60}", plan in "[pickdrsqu a-f0-9가]{0,20}") {
            let _ = apply(&todo, &plan);
        }
    }
}
