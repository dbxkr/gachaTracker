use super::*;
use crate::stats::{pool_stats, PoolStats};
use serde_json::json;
use std::cell::{Cell, RefCell};

/// 요스타 로그인 창 흉내
#[derive(Default)]
struct Fake {
    types: BTreeMap<&'static str, Vec<Value>>,
    /// 이만큼 물어본 뒤에 로그인된 것으로 친다
    login_after: Cell<u32>,
    never: bool,
    closed: Cell<bool>,
    shown: Cell<bool>,
    log: RefCell<Vec<String>>,
    /// n번째 쪽 요청 직후 새 기록이 끼어든다
    insert_after: Cell<u32>,
    extra: RefCell<Option<Value>>,
}
impl Http for Fake {
    fn get(&self, _: &str) -> Result<String, String> {
        panic!("창 밖으로 요청하면 안 된다")
    }
    fn pause(&self, _: u64) {}
}
impl Web for Fake {
    fn open(&self, o: &'static Site) -> Result<(), String> {
        assert_eq!(o.origin, "https://account.yostar.kr");
        self.closed.set(false);
        Ok(())
    }
    fn show(&self) {
        self.shown.set(true);
        if self.never {
            self.closed.set(true);
        }
    }
    fn hide(&self) {}
    fn close(&self) {
        self.log.borrow_mut().push("close".into());
    }
    fn closed(&self) -> bool {
        self.closed.get()
    }
    fn get(&self, path: &str) -> Result<String, String> {
        self.log.borrow_mut().push(path.into());
        let q = |k: &str| path.split(['?', '&']).find_map(|x| x.strip_prefix(&format!("{k}="))).unwrap_or("").to_string();
        if self.login_after.get() > 0 {
            self.login_after.set(self.login_after.get() - 1);
            return Ok(r#"{"code":401,"message":"noLogin","data":null}"#.into());
        }
        Ok(match path.split('?').next().unwrap() {
            "/api/user/game-list" => json!({"code":0,"data":[{"key":"bluearchive"},{"key":"ark","playerInfo":{"uid":"12345678","nickname":"박사"}}]}),
            "/api/game/gacha-types" => json!({"code":0,"data":{"types":self.types.keys().collect::<Vec<_>>(),"default":0}}),
            "/api/game/gachas" => {
                let name = self.types.keys().find(|k| k.bytes().map(|b| format!("%{b:02X}")).collect::<String>() == q("type")).unwrap();
                let mut all = self.types[name].clone();
                let n = self.insert_after.get();
                if n == 1 {
                    self.insert_after.set(0);
                } else if n > 1 {
                    self.insert_after.set(n - 1);
                }
                if n == 0 {
                    all.splice(0..0, self.extra.borrow().clone());
                }
                let (i, s): (usize, usize) = (q("index").parse().unwrap(), q("size").parse().unwrap());
                json!({"code":0,"data":{"count":all.len(),"rows":all.iter().skip((i-1)*s).take(s).collect::<Vec<_>>()}})
            }
            p => panic!("{p}"),
        }
        .to_string())
    }
}
const T0: u64 = 1_790_000_000;
/// 10연차 하나(최신순). `six` 는 몇 번째로 뽑힌 것이 6성인지
fn ten(n: u64, pool: &str, six: Option<usize>) -> Vec<Value> {
    (1..=10).rev().map(|k| {
        let top = six == Some(k);
        json!({"at":T0+n*60,"atStr":"2026-09-21 23:13:20","charId":if top {"char_1052_kalts2"} else {"char_502_nblade"},"charName":if top {"켈시"} else {"야토"},
            "star":if top {"6성"} else {"3성"},"poolId":pool,"poolName":format!("이름 {pool}"),"typeName":"상시"})
    }).collect()
}
struct Env { dir: PathBuf, store: Store }
impl Drop for Env { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
fn env(name: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("gt-ark-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    Env { store: Store { root: dir.clone() }, dir }
}
fn run(e: &Env, f: &Fake) -> Result<Done, Fail> {
    Arknights.collect(&Ctx { http: f, web: f, store: &e.store, folder: None, home: PathBuf::new(), full: false, now: 5, progress: &|_| {}, log: &|_| {} })
}
fn stats(e: &Env, key: &str) -> PoolStats {
    let a = e.store.load("arknights", "12345678").unwrap().unwrap();
    pool_stats(GAME.pools.iter().find(|p| p.key == key).unwrap(), &a, &|_| None)
}
fn newest(v: Vec<Vec<Value>>) -> Vec<Value> {
    v.into_iter().rev().flatten().collect()
}

#[test]
fn logs_in_and_reads_everything() {
    let e = env("flow");
    let mut f = Fake { login_after: Cell::new(3), ..Default::default() };
    // 표준은 배너가 바뀌어도 이어지고, 한정은 배너마다 새로 센다
    let mut std: Vec<Vec<Value>> = (0..12).map(|n| ten(n, if n < 6 { "DOUBLE_KR_1" } else { "SINGLE_KR_2" }, (n == 7).then_some(4))).collect();
    f.types.insert("상시", newest(std.clone()));
    f.types.insert("한정", newest(vec![ten(100, "LIMITED_KR_1", None), ten(101, "LIMITED_KR_2", Some(10)), ten(102, "LIMITED_KR_2", None), ten(103, "CLASSIC_ATTAIN_KR_1", None), ten(104, "FESCLASSIC_KR_1", None)]));
    assert_eq!(run(&e, &f).unwrap(), Done { uid: "12345678".into(), added: 170, warning: None });
    assert!(f.shown.get() && f.log.borrow().last().unwrap() == "close");
    let s = stats(&e, "standard");
    assert_eq!((s.total, s.tops[0].count, s.pity, s.pity_at_least, s.banner.as_str()), (120, 74, 46, false, ""));
    let s = stats(&e, "limited");
    assert_eq!((s.total, s.tops[0].count, s.pity, s.banner.as_str()), (30, 10, 10, "이름 LIMITED_KR_2"));
    let sp = s.spark.unwrap();
    assert_eq!((sp.count, sp.at, sp.done), (20, 300, false));
    assert_eq!((stats(&e, "kernel").total, stats(&e, "etc").total), (10, 10));

    // 다시 받으면 새 것만 추가되고, 로그인돼 있으면 창을 보이지 않는다
    std.push(ten(200, "SINGLE_KR_2", None));
    f.types.insert("상시", newest(std));
    f.shown.set(false);
    assert_eq!(run(&e, &f).unwrap().added, 10);
    assert!(!f.shown.get());
    assert_eq!(run(&e, &f).unwrap().added, 0);
}

#[test]
fn new_pull_while_reading_does_not_shift_pages() {
    let e = env("shift");
    let mut f = Fake { insert_after: Cell::new(1), extra: RefCell::new(Some(ten(500, "DOUBLE_KR_1", None)[0].clone())), ..Default::default() };
    f.types.insert("상시", newest((0..25).map(|n| ten(n, "DOUBLE_KR_1", None)).collect()));
    assert_eq!(run(&e, &f).unwrap().added, 251);
}

#[test]
fn same_list_for_every_type_is_counted_once() {
    let e = env("dup");
    let mut f = Fake::default();
    let v = newest((0..3).map(|n| ten(n, "DOUBLE_KR_1", None)).collect());
    f.types.insert("상시", v.clone());
    f.types.insert("한정", v);
    assert_eq!(run(&e, &f).unwrap().added, 30);
}

#[test]
fn closing_the_window_stops() {
    let e = env("close");
    let f = Fake { login_after: Cell::new(99), never: true, ..Default::default() };
    assert!(matches!(run(&e, &f), Err(Fail::Other(m)) if m.contains("닫혀서")));
}

#[test]
fn imports_page_backup() {
    let e = env("import");
    let raw = |v: Vec<Value>| json!({"app":"ark-gacha","v":1,"rows":v}).to_string().into_bytes();
    assert!(Arknights.import(&e.store, "12345678", &raw(ten(1, "NORM_KR_1", None))).is_err());
    let mut f = Fake::default();
    f.types.insert("상시", newest((50..53).map(|n| ten(n, "DOUBLE_KR_1", None)).collect()));
    run(&e, &f).unwrap();
    // 예전 백업과 겹치는 부분은 한 번만, 이어지면 빈틈이 없다
    let back = newest((40..52).map(|n| ten(n, "DOUBLE_KR_1", (n == 41).then_some(1))).collect());
    assert_eq!(Arknights.import(&e.store, "12345678", &raw(back.clone())), Ok(100));
    let s = stats(&e, "standard");
    assert_eq!((s.total, s.pity, s.pity_at_least, s.has_gap), (130, 119, false, false));
    assert_eq!(Arknights.import(&e.store, "12345678", &raw(back)), Ok(0));
    // 이어지지 않는 더 옛날 기록은 사이를 빈틈으로 본다
    assert_eq!(Arknights.import(&e.store, "12345678", &raw(ten(1, "NORM_KR_1", Some(5)))), Ok(10));
    let s = stats(&e, "standard");
    assert!(s.has_gap && s.tops[0].at_least);
    // 기간은 겹치는데 맞는 기록이 하나도 없으면 남의 백업
    let other: Vec<Value> = [ten(39, "NORM_KR_1", None), ten(60, "NORM_KR_1", None)].into_iter().rev().flatten().map(|mut r| { r["at"] = json!(r["at"].as_u64().unwrap() + 7); r }).collect();
    assert!(Arknights.import(&e.store, "12345678", &raw(other)).unwrap_err().contains("다른 계정"));
    assert!(Arknights.import(&e.store, "12345678", b"{}").is_err());
}

#[test]
fn reads_both_time_units_and_old_rarity() {
    let r = json!({"at":1_790_000_000_123u64,"charId":"char_002_amiya","charName":"","rarity":4,"poolId":"BOOT_0_1_1"});
    let (p, _) = convert(&[r]).unwrap();
    let x = &p["etc"][0];
    assert_eq!((x.id.as_str(), x.tier, x.time.as_str(), x.name.as_str()), ("17900000000001", Tier::Mid, "2026-09-21 23:13:20", "char_002_amiya"));
    assert!(convert(&[json!({"at":1,"charId":"char_002_amiya","star":"6성"})]).is_none());
}
