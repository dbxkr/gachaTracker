//! 캐릭터 이름·그림 자료. 서버의 정적 파일을 받아 PC에 두고, 화면은 항상 PC의 파일로 그린다.
//! 받은 목록은 서명을, 파일은 sha256 을 확인한다. 서버로 보내는 정보는 없다.
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const BASE: &str = "http://myungboong.duckdns.org/tracker_update/";
/// 자료 서버의 공개 키. 이 키로 서명한 자료만 받는다.
const SERVER_KEY: &str = "BH7tBEnYNUKNGyHHKMuHQwQKOdwf30purGBmEhMCy8XzFDinxet1/IAHf/a8TwLSHB8nizqMe0udZncMB0H8Q5w=";
const MAX_FILE: u64 = 8 * 1024 * 1024;

pub trait Files {
    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String>;
}

#[derive(Deserialize)]
struct Envelope {
    manifest: String,
    key: String,
    sig: String,
}

#[derive(Deserialize)]
struct Manifest {
    updated: u64,
    files: BTreeMap<String, String>,
}

/// PC에 받아 둔 상태
#[derive(Serialize, Deserialize, Default)]
struct Local {
    updated: u64,
    files: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Default)]
pub struct Report {
    pub got: usize,
    pub failed: usize,
}

/// 파일 이름으로 써도 안전한 아이템 id: 숫자, 또는 chr_/wpn_/char_ 로 시작하는 소문자 이름
pub fn safe_id(s: &str) -> bool {
    let digits = (1..=10).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    digits || s.len() <= 40 && ["chr_", "wpn_", "char_"].iter().any(|h| s.len() > h.len() && s.starts_with(h)) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// 우리가 쓰는 파일 이름만 통과시킨다: 게임.json, img/게임/ID.png, img/게임/art/ID.png
fn allowed(rel: &str, games: &[&str]) -> bool {
    let num = |s: &str| s.strip_suffix(".png").is_some_and(safe_id);
    let logo = |s: &str| s == "logo.png";
    match rel.split('/').collect::<Vec<_>>()[..] {
        [f] => f.strip_suffix(".json").is_some_and(|g| games.contains(&g)),
        ["img", g, f] => games.contains(&g) && (num(f) || logo(f)),
        ["img", g, "art", f] => games.contains(&g) && num(f),
        _ => false,
    }
}

/// 화면이 요청한 그림의 실제 경로.
pub fn image_path(data: &Path, url_path: &str, games: &[&str]) -> Option<PathBuf> {
    let rel = url_path.trim_start_matches('/');
    (rel.starts_with("img/") && allowed(rel, games)).then(|| data.join(rel))
}

fn hash(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn write(path: &Path, b: &[u8]) -> Result<(), String> {
    let run = || {
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, b)?;
        fs::rename(&tmp, path)
    };
    run().map_err(|e: std::io::Error| format!("그림 자료를 저장하지 못했어요: {e}"))
}

fn open(raw: &[u8], trusted: &str) -> Result<Manifest, String> {
    let bad = |_| "서버 자료의 형식이 맞지 않아요. 서버 스크립트가 새 버전인지 확인해 주세요.".to_string();
    let env: Envelope = serde_json::from_slice(raw).map_err(|e| bad(e.to_string()))?;
    if env.key != trusted {
        return Err("서버의 서명 키가 달라서 자료를 받지 않았어요.".into());
    }
    let ok = || -> Option<()> {
        let key = VerifyingKey::from_sec1_bytes(&B64.decode(&env.key).ok()?).ok()?;
        let sig = Signature::from_der(&B64.decode(&env.sig).ok()?).ok()?;
        key.verify(env.manifest.as_bytes(), &sig).ok()
    };
    ok().ok_or("서버 자료의 서명이 맞지 않아 받지 않았어요.")?;
    serde_json::from_str(&env.manifest).map_err(|e| bad(e.to_string()))
}

/// 서버에 새 자료가 있으면 바뀐 것만 받는다. `step` 은 화면을 다시 그릴 만할 때 불린다.
pub fn update(net: &dyn Files, data: &Path, games: &[&str], step: &dyn Fn()) -> Result<Report, String> {
    update_from(SERVER_KEY, net, data, games, step)
}

fn update_from(trusted: &str, net: &dyn Files, data: &Path, games: &[&str], step: &dyn Fn()) -> Result<Report, String> {
    let state_path = data.join("state.json");
    let mut local: Local = fs::read(&state_path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let m = open(&net.get(&format!("{BASE}version.json"), 2 * 1024 * 1024)?, trusted)?;
    // 예전 목록을 다시 내미는 경우는 무시
    if m.updated < local.updated {
        return Ok(Report::default());
    }
    let mut todo: Vec<(&String, &String)> = m
        .files
        .iter()
        .filter(|(rel, h)| allowed(rel, games) && !(local.files.get(*rel) == Some(h) && data.join(rel).is_file()))
        .collect();
    // 이름표(json) 먼저, 작은 아이콘, 큰 그림 순
    todo.sort_by_key(|(rel, _)| (!rel.ends_with(".json"), rel.contains("/art/")));
    let mut rep = Report::default();
    let mut streak = 0;
    for (rel, want) in todo {
        let path = data.join(rel);
        // 지난번에 받다가 끊긴 파일은 다시 받지 않는다
        let have = fs::read(&path).is_ok_and(|b| &hash(&b) == want);
        let res = if have {
            Ok(())
        } else {
            net.get(&format!("{BASE}{rel}"), MAX_FILE).and_then(|b| {
                if &hash(&b) != want {
                    return Err("파일 내용이 목록과 달라요.".into());
                }
                rep.got += 1;
                write(&path, &b)
            })
        };
        match res {
            Ok(()) => {
                streak = 0;
                local.files.insert(rel.clone(), want.clone());
                if rel.ends_with(".json") || (rep.got > 0 && rep.got % 60 == 0) {
                    step();
                }
            }
            Err(e) if rel.ends_with(".json") => return Err(e),
            Err(_) => {
                rep.failed += 1;
                streak += 1;
                if streak >= 5 {
                    break; // 연결이 끊긴 것으로 보고 다음 실행 때 이어서
                }
            }
        }
    }
    // 빠진 파일이 있으면 시각을 올리지 않아도 된다: 파일별 비교라 다음에 이어 받는다
    local.updated = m.updated;
    write(&state_path, &serde_json::to_vec(&local).unwrap())?;
    Ok(rep)
}

/// 화면에 넣을 게임 로고
pub fn logo(data: &Path, game: &str) -> Option<String> {
    let rel = format!("img/{game}/logo.png");
    data.join(&rel).is_file().then_some(rel)
}

/// 배너마다 확률이 오른 항목 (그런 자료가 있는 게임만)
pub fn ups(data: &Path, game: &str) -> BTreeMap<String, String> {
    let doc: Value = fs::read(data.join(format!("{game}.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    serde_json::from_value(doc["pools"].clone()).unwrap_or_default()
}

/// 화면에 필요한 아이템 정보. 받아 둔 그림이 있는 것만 경로를 붙인다.
pub fn items(data: &Path, game: &str, used: &BTreeSet<&str>) -> Value {
    let doc: Value = fs::read(data.join(format!("{game}.json"))).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut out = Map::new();
    for id in used {
        let x = &doc["items"][*id];
        let pic = |rel: String| data.join(&rel).is_file().then_some(rel);
        let (icon, art) = if x.is_object() && safe_id(id) {
            (pic(format!("img/{game}/{id}.png")), pic(format!("img/{game}/art/{id}.png")))
        } else {
            (None, None)
        };
        out.insert(id.to_string(), json!({"name": x["name"], "kind": x["kind"], "el": x["el"], "job": x["job"], "icon": icon, "art": art}));
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{signature::Signer, SigningKey};
    use std::cell::RefCell;

    struct Srv(RefCell<BTreeMap<String, Vec<u8>>>, RefCell<Vec<String>>);
    impl Files for Srv {
        fn get(&self, url: &str, _: u64) -> Result<Vec<u8>, String> {
            let rel = url.strip_prefix(BASE).unwrap();
            self.1.borrow_mut().push(rel.into());
            self.0.borrow().get(rel).cloned().ok_or("없음".into())
        }
    }
    fn publish(s: &Srv, key: u8, updated: u64) {
        let k = SigningKey::from_slice(&[key; 32]).unwrap();
        let files: BTreeMap<_, _> = s.0.borrow().iter().filter(|(n, _)| *n != "version.json").map(|(n, b)| (n.clone(), hash(b))).collect();
        let m = json!({"version": 1, "updated": updated, "files": files}).to_string();
        let sig: Signature = k.sign(m.as_bytes());
        let env = json!({"manifest": m, "sig": B64.encode(sig.to_der()), "key": B64.encode(k.verifying_key().to_encoded_point(false))});
        s.0.borrow_mut().insert("version.json".into(), env.to_string().into_bytes());
    }
    fn setup(name: &str) -> (Srv, PathBuf) {
        let s = Srv(Default::default(), Default::default());
        for (n, b) in [("zzz.json", r#"{"items":{"1371":{"kind":"agent","el":205,"job":6}}}"#), ("img/zzz/1371.png", "a"), ("img/zzz/art/1371.png", "b"), ("img/zzz/../../x.png", "evil"), ("other.json", "{}")] {
            s.0.borrow_mut().insert(n.into(), b.into());
        }
        publish(&s, 1, 10);
        let d = std::env::temp_dir().join(format!("gn-cat-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        (s, d)
    }
    fn up(s: &Srv, d: &Path, g: &[&str], f: &dyn Fn()) -> Result<Report, String> {
        update_from(&pubkey(1), s, d, g, f)
    }
    fn pubkey(n: u8) -> String {
        B64.encode(SigningKey::from_slice(&[n; 32]).unwrap().verifying_key().to_encoded_point(false))
    }
    const G: &[&str] = &["zzz"];

    #[test]
    fn downloads_once_then_only_changes() {
        let (s, d) = setup("ok");
        assert_eq!(up(&s, &d, G, &|| {}), Ok(Report { got: 3, failed: 0 }));
        assert_eq!(s.1.borrow()[..], ["version.json", "zzz.json", "img/zzz/1371.png", "img/zzz/art/1371.png"]);
        let it = items(&d, "zzz", &["1371", "9999"].into());
        assert_eq!((it["1371"]["art"].as_str(), it["1371"]["el"].as_u64(), it["9999"]["icon"].is_null()), (Some("img/zzz/art/1371.png"), Some(205), true));
        s.1.borrow_mut().clear();
        assert_eq!(up(&s, &d, G, &|| {}), Ok(Report::default()));
        assert_eq!(s.1.borrow()[..], ["version.json"]);
        s.0.borrow_mut().insert("img/zzz/1661.png".into(), b"new".to_vec());
        publish(&s, 1, 11);
        assert_eq!(up(&s, &d, G, &|| {}).unwrap().got, 1);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn rejects_tampering() {
        let (s, d) = setup("bad");
        // 파일만 바꿔치기
        s.0.borrow_mut().insert("img/zzz/1371.png".into(), b"swapped".to_vec());
        assert_eq!(up(&s, &d, G, &|| {}), Ok(Report { got: 2, failed: 1 }));
        assert!(!d.join("img/zzz/1371.png").exists());
        // 다른 키로 서명한 목록
        publish(&s, 2, 99);
        assert!(up(&s, &d, G, &|| {}).unwrap_err().contains("키가 달라서"));
        // 목록 글자만 고침
        publish(&s, 1, 99);
        let t = String::from_utf8(s.0.borrow()["version.json"].clone()).unwrap().replace("\\\"updated\\\":99", "\\\"updated\\\":98");
        s.0.borrow_mut().insert("version.json".into(), t.into_bytes());
        assert!(up(&s, &d, G, &|| {}).unwrap_err().contains("서명이"));
        // 옛 목록 재전송은 무시
        publish(&s, 1, 5);
        assert_eq!(up(&s, &d, G, &|| {}), Ok(Report::default()));
        // 서명이 없는 예전 형식
        s.0.borrow_mut().insert("version.json".into(), br#"{"version":1,"files":{}}"#.to_vec());
        assert!(up(&s, &d, G, &|| {}).unwrap_err().contains("스크립트"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn paths() {
        for (p, ok) in [("/img/zzz/1.png", true), ("/img/zzz/art/1371.png", true), ("/img/zzz/../1.png", false), ("/img/hsr/1.png", false), ("/state.json", false), ("/img/zzz/a.png", false), ("/img/zzz\\1.png", false), ("/img/zzz/chr_0016_laevat.png", true), ("/img/zzz/chr_.png", false), ("/img/zzz/chr_A.png", false), ("/img/zzz/char_1052_kalts2.png", true), ("/img/zzz/char_002_amiya_epoque#4.png", false), ("/img/zzz/logo.png", true), ("/img/zzz/art/logo.png", false), ("/img/zzz/con.png", false), ("/img/zzz/wpn_..png", false)] {
            assert_eq!(image_path(Path::new("d"), p, G).is_some(), ok, "{p}");
        }
    }
    /// 실제 파이썬 스크립트가 만든 서명 확인 (GT_ENV 에 version.json 경로)
    #[test]
    fn reads_python_output() {
        if let Ok(p) = std::env::var("GT_ENV") {
            let raw = fs::read(p).unwrap();
            let key = serde_json::from_slice::<Envelope>(&raw).unwrap().key;
            assert!(open(&raw, &key).unwrap().files.contains_key("zzz.json"));
        }
    }
    #[test]
    fn server_key_is_valid() {
        assert!(VerifyingKey::from_sec1_bytes(&B64.decode(SERVER_KEY).unwrap()).is_ok());
    }
}
