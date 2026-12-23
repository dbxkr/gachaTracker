//! 기록 파일 읽고 쓰기. 계정마다 JSON 파일 하나.
use crate::model::Account;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Store {
    pub root: PathBuf,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Config {
    /// 게임별로 사용자가 직접 고른 설치 폴더
    #[serde(default)]
    pub folders: BTreeMap<String, String>,
    /// 화면 배율(%). 0 이면 창 크기에 맞춰 자동
    #[serde(default)]
    pub zoom: u32,
    /// 게임별 마지막으로 본 UID
    #[serde(default)]
    pub last_uid: BTreeMap<String, String>,
}

fn safe(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// 임시 파일에 다 쓴 다음 바꿔치기해서, 도중에 꺼져도 원본이 깨지지 않게 한다.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("tmp");
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if path.exists() {
            fs::copy(path, path.with_extension("bak"))?;
        }
        fs::rename(&tmp, path)
    };
    run().map_err(|e| format!("기록을 저장하지 못했어요: {e}"))
}

impl Store {
    fn path(&self, game: &str, uid: &str) -> Result<PathBuf, String> {
        if !safe(game) || !safe(uid) {
            return Err("계정 이름이 올바르지 않아요.".into());
        }
        Ok(self.root.join("records").join(game).join(format!("{uid}.json")))
    }

    /// 파일이 없으면 None. 있는데 못 읽으면 백업을 시도하고, 그것도 안 되면 오류(덮어쓰지 않기 위해).
    pub fn load(&self, game: &str, uid: &str) -> Result<Option<Account>, String> {
        let p = self.path(game, uid)?;
        if !p.exists() {
            return Ok(None);
        }
        let read = |p: &Path| -> Result<Account, String> {
            let b = fs::read(p).map_err(|e| e.to_string())?;
            let a: Account = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
            if a.format != 1 {
                return Err("더 새로운 버전에서 만든 파일이에요".into());
            }
            Ok(a)
        };
        match read(&p) {
            Ok(a) => Ok(Some(a)),
            Err(e) => read(&p.with_extension("bak"))
                .map(Some)
                .map_err(|_| format!("저장된 기록 파일을 읽지 못했어요({e}). 파일은 건드리지 않았어요: {}", p.display())),
        }
    }

    pub fn save(&self, acc: &Account) -> Result<(), String> {
        let b = serde_json::to_vec(acc).map_err(|e| e.to_string())?;
        write_atomic(&self.path(&acc.game, &acc.uid)?, &b)
    }

    pub fn accounts(&self, game: &str) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.root.join("records").join(game))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(String::from))
            .filter(|s| safe(s))
            .collect();
        v.sort();
        v
    }

    pub fn config(&self) -> Config {
        fs::read(self.root.join("config.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save_config(&self, c: &Config) -> Result<(), String> {
        write_atomic(&self.root.join("config.json"), &serde_json::to_vec_pretty(c).map_err(|e| e.to_string())?)
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let dst = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dst)?;
        } else {
            fs::copy(e.path(), dst)?;
        }
    }
    Ok(())
}

/// 이름이 바뀌기 전 폴더의 기록·설정·그림을 복사한다. 새 폴더에 기록이 이미 있으면 아무것도 하지 않는다.
pub fn adopt(old: &Path, new: &Path) -> std::io::Result<bool> {
    if new.join("records").exists() || !old.join("records").is_dir() {
        return Ok(false);
    }
    if old.join("data").is_dir() && !new.join("data").exists() {
        copy_dir(&old.join("data"), &new.join("data"))?;
    }
    if old.join("config.json").is_file() {
        fs::create_dir_all(new)?;
        fs::copy(old.join("config.json"), new.join("config.json"))?;
    }
    // 기록은 다 복사한 뒤에 제 이름을 붙인다. 도중에 멈추면 다음 실행 때 처음부터 다시 한다.
    let tmp = new.join("records.partial");
    copy_dir(&old.join("records"), &tmp)?;
    fs::rename(tmp, new.join("records"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adopts_old_folder_once() {
        let d = std::env::temp_dir().join(format!("gt-adopt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (old, new) = (d.join("old"), d.join("new"));
        assert!(!adopt(&old, &new).unwrap());
        fs::create_dir_all(old.join("records/zzz")).unwrap();
        fs::write(old.join("records/zzz/1.json"), "a").unwrap();
        fs::write(old.join("config.json"), "{}").unwrap();
        assert!(adopt(&old, &new).unwrap());
        assert_eq!(fs::read_to_string(new.join("records/zzz/1.json")).unwrap(), "a");
        assert!(old.join("records/zzz/1.json").exists() && new.join("config.json").exists());
        fs::write(old.join("records/zzz/1.json"), "b").unwrap();
        assert!(!adopt(&old, &new).unwrap());
        assert_eq!(fs::read_to_string(new.join("records/zzz/1.json")).unwrap(), "a");
        fs::remove_dir_all(d).unwrap();
    }
}
