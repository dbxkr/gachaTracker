use super::super::zzz::ZZZ;
use super::*;
use crate::stats::pool_stats;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

/// 호요버스 서버 흉내. 채널별 기록(최신순)을 쪽 단위로 돌려준다.
#[derive(Default)]
struct Fake {
    pools: BTreeMap<String, Vec<Value>>,
    good_key: String,
    calls: Cell<u32>,
    fail_pool: Option<String>,
    busy_once: Cell<bool>,
    urls: RefCell<Vec<String>>,
}
fn q<'a>(url: &'a str, k: &str) -> &'a str {
    url.split(['?', '&']).find_map(|x| x.strip_prefix(&format!("{k}="))).unwrap_or("")
}
impl Http for Fake {
    fn pause(&self, _: u64) {}
    fn get(&self, url: &str) -> Result<String, String> {
        self.calls.set(self.calls.get() + 1);
        self.urls.borrow_mut().push(url.into());
        assert!(url.starts_with("https://public-operation-nap-sg.hoyoverse.com/common/gacha_record/api/getGachaLog?"));
        if q(url, "authkey") == "TIMED" {
            return Ok(r#"{"retcode":-1,"message":"auth key time out","data":null}"#.into());
        }
        if q(url, "authkey") != self.good_key {
            return Ok(r#"{"retcode":-101,"message":"authkey timeout","data":null}"#.into());
        }
        if self.busy_once.replace(false) {
            return Ok(r#"{"retcode":-110,"message":"visit too frequently","data":null}"#.into());
        }
        let pool = q(url, "real_gacha_type");
        if self.fail_pool.as_deref() == Some(pool) && q(url, "end_id") != "0" {
            return Err("끊김".into());
        }
        let end: u64 = q(url, "end_id").parse().unwrap();
        let list: Vec<Value> = self.pools.get(pool).into_iter().flatten()
            .filter(|v| end == 0 || v["id"].as_str().unwrap().parse::<u64>().unwrap() < end)
            .take(q(url, "size").parse().unwrap()).cloned().collect();
        Ok(serde_json::json!({"retcode":0,"message":"OK","data":{"region":"prod_gf_jp","list":list}}).to_string())
    }
}
fn rec(n: u64, item: &str, rank: &str) -> Value {
    serde_json::json!({"uid":"1300000001","id":(1_700_000_000_000_000_000u64+n).to_string(),"item_id":item,"name":format!("이름{item}"),
        "item_type":"에이전트","rank_type":rank,"time":"2026-08-20 12:00:00","gacha_type":"2","count":"1"})
}
/// 오래된 순 목록을 서버처럼 최신순으로
fn newest(v: Vec<Value>) -> Vec<Value> {
    v.into_iter().rev().collect()
}

struct Env { dir: PathBuf, store: Store }
impl Drop for Env { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.dir); } }

fn cached(key: &str, ts: u64) -> Vec<u8> {
    let mut b = vec![0u8, 7, 200];
    b.extend(format!("1/0/https://public-operation-nap-sg.hoyoverse.com/common/gacha_record/api/getGachaLog?authkey_ver=1&sign_type=2&lang=en&authkey={key}&timestamp={ts}&game_biz=nap_global&page=1&size=5&real_gacha_type=2&end_id=0").bytes());
    b.extend([0, 0, 3]);
    b
}
fn env(name: &str, cache: &[u8]) -> Env {
    let dir = std::env::temp_dir().join(format!("gachatracker-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let c = dir.join("game/ZenlessZoneZero_Data/webCaches/2.40.0.0/Cache/Cache_Data");
    fs::create_dir_all(&c).unwrap();
    fs::write(c.join("data_2"), cache).unwrap();
    Env { store: Store { root: dir.join("store") }, dir }
}
fn run(e: &Env, f: &Fake, full: bool) -> Result<Done, Fail> {
    ZZZ.collect(&Ctx { http: f, web: &NoWeb, store: &e.store, folder: Some(e.dir.join("game")), home: e.dir.clone(), full, now: 5, progress: &|_| {}, log: &|_| {} })
}
fn s2(e: &Env) -> crate::stats::PoolStats {
    let a = e.store.load("zzz", "1300000001").unwrap().unwrap();
    pool_stats(&ZZZ.game.pools[0], &a, &|p| ZZZ.featured("2", p, &Ups::new()))
}

#[test]
fn log_path() {
    let t = "x\n[Subsystems] Discovering subsystems at path D:/Games/젠레스 존/ZenlessZoneZero Game/ZenlessZoneZero_Data/UnitySubsystems\nC:\\a\\ZenlessZoneZero_Data\\x";
    let v = data_dirs_in_log(t, &["ZenlessZoneZero_Data"]);
    assert_eq!(v, [PathBuf::from("C:/a/ZenlessZoneZero_Data"), PathBuf::from("D:/Games/젠레스 존/ZenlessZoneZero Game/ZenlessZoneZero_Data")]);
}

#[test]
fn rejects_foreign_hosts() {
    for u in [
        "https://evil.com/nap/?authkey=a", "https://evilhoyoverse.com/nap/x?authkey=a",
        "https://nap.hoyoverse.com.evil.com/nap/x?authkey=a", "https://public-operation-hkrpg-sg.hoyoverse.com/common/gacha_record/api/getGachaLog?authkey=a",
        "https://a@evil.com/nap/x?authkey=a", "https://gs.hoyoverse.com/nap/x?authkey=",
    ] {
        assert!(ZZZ.parse_link(0, u).is_none(), "{u}");
    }
    let l = ZZZ.parse_link(0, "https://gs.hoyoverse.com/nap/event/e20230424gacha/index.html?authkey=a+b/c%3D&lang=en&page=3#/log").unwrap();
    assert_eq!(l.query, "authkey=a%2Bb%2Fc%3D");
}

#[test]
fn full_flow() {
    // 오래된 주소(더 뒤에 있음)와 살아 있는 주소가 섞인 캐시
    let mut blob = cached("GOOD%2Bkey", 200);
    blob.extend(cached("OLD", 100));
    let e = env("flow", &blob);
    // 독점: 30번째 상시 S(네코마타), 80번째 픽업 S, 그 뒤 15회
    let mut v: Vec<Value> = (1..=95).map(|n| rec(n, "13001", if n % 10 == 5 { "3" } else { "2" })).collect();
    v[29] = rec(30, "1021", "4");
    v[79] = rec(80, "1371", "4");
    let mut f = Fake { good_key: "GOOD%2Bkey".into(), ..Default::default() };
    f.busy_once.set(true);
    f.pools.insert("2".into(), newest(v.clone()));
    f.pools.insert("3".into(), newest(vec![rec(1000, "14104", "4"), rec(1001, "14137", "4")]));
    let d = run(&e, &f, false).unwrap();
    assert_eq!(d, Done { uid: "1300000001".into(), added: 97, warning: None });
    let s = s2(&e);
    assert_eq!((s.total, s.top, s.pity, s.pity_at_least), (95, 2, 15, false));
    assert_eq!((s.tops[0].count, s.tops[0].featured, s.tops[0].guaranteed, s.tops[0].at_least), (50, Some(true), true, false));
    assert_eq!((s.tops[1].count, s.tops[1].featured, s.tops[1].at_least), (30, Some(false), true));
    assert_eq!((s.next_sure, s.avg, s.tries), (Some(false), Some(50.0), 0));

    // 이어 받기: 새 25회만 추가되고, 아는 기록을 만나면 멈춘다
    let mut v2 = v.clone();
    v2.extend((101..=125).map(|n| rec(n, "13001", "2")));
    f.pools.insert("2".into(), newest(v2));
    f.calls.set(0);
    assert_eq!(run(&e, &f, false).unwrap().added, 25);
    assert_eq!(f.calls.get(), 1 + 2 + 1 + 4); // 확인 1, 독점 2쪽, 엔진 1쪽, 빈 채널 4
    assert_eq!(s2(&e).pity, 40);
    assert_eq!(run(&e, &f, true).unwrap().added, 0);
    assert_eq!(s2(&e).total, 120);

    // 저장 파일에 임시 키가 없어야 한다
    for p in fs::read_dir(e.dir.join("store/records/zzz")).unwrap() {
        assert!(!String::from_utf8(fs::read(p.unwrap().path()).unwrap()).unwrap().contains("GOOD"));
    }

    // 오래 쉬어 서버에 이어지는 기록이 없으면 빈틈으로 표시
    f.pools.insert("2".into(), newest((300..=310).map(|n| rec(n, "13001", "2")).collect()));
    run(&e, &f, false).unwrap();
    let s = s2(&e);
    assert!(s.has_gap && s.pity_at_least && s.next_sure.is_none());
}

#[test]
fn half_fetched_pool_is_not_saved() {
    let e = env("half", &cached("K", 1));
    let mut f = Fake { good_key: "K".into(), fail_pool: Some("3".into()), ..Default::default() };
    f.pools.insert("2".into(), newest((1..=5).map(|n| rec(n, "13001", "2")).collect()));
    f.pools.insert("3".into(), newest((1..=45).map(|n| rec(500 + n, "13001", "2")).collect()));
    let d = run(&e, &f, false).unwrap();
    assert_eq!(d.added, 5);
    assert!(d.warning.unwrap().contains("W-엔진 채널"));
    let a = e.store.load("zzz", "1300000001").unwrap().unwrap();
    assert!(!a.pulls.contains_key("3") && a.updated == 0);
    f.fail_pool = None;
    assert_eq!(run(&e, &f, false).unwrap().added, 45);
}

#[test]
fn expired_and_missing_links() {
    let e = env("exp", &cached("OLD", 1));
    assert!(matches!(run(&e, &Fake { good_key: "X".into(), ..Default::default() }, false), Err(Fail::NeedOpen(m)) if m.contains("유효")));
    let e = env("exp1", &cached("TIMED", 1));
    assert!(matches!(run(&e, &Fake { good_key: "X".into(), ..Default::default() }, false), Err(Fail::NeedOpen(m)) if m.contains("유효")));
    let e = env("none", b"nothing");
    assert!(matches!(run(&e, &Fake::default(), false), Err(Fail::NeedOpen(m)) if m.contains("아직")));
    fs::remove_dir_all(e.dir.join("game/ZenlessZoneZero_Data")).unwrap();
    assert!(matches!(run(&e, &Fake::default(), false), Err(Fail::NoGame(_))));
}

#[test]
fn standard_list_changes_in_3_1() {
    let p = |id: &str, t: &str| Pull { id: "1".into(), item_id: id.into(), name: String::new(), kind: String::new(), tier: Tier::Top, time: t.into(), banner: String::new(), free: false };
    let std_ = |k: &str, p: &Pull| ZZZ.featured(k, p, &Ups::new()) == Some(false);
    assert!(!std_("2", &p("1071", "2024-10-01 12:00:00")));
    assert!(std_("2", &p("1071", "2026-08-01 12:00:00")));
    assert!(std_("2", &p("1021", "2024-10-01 12:00:00")));
}

#[test]
fn coin_flips_and_override() {
    let e = env("coin", &cached("K", 1));
    // 픽업(첫 건, 세지 않음) 픽업(승) 상시(패) 픽업(확정) 픽업(승)
    let ids = ["1371", "1371", "1021", "1371", "1371"];
    let mut f = Fake { good_key: "K".into(), ..Default::default() };
    f.pools.insert("2".into(), newest(ids.iter().enumerate().map(|(i, x)| rec(i as u64 + 1, x, "4")).collect()));
    run(&e, &f, false).unwrap();
    let s = s2(&e);
    assert_eq!((s.wins, s.tries, s.next_sure), (2, 3, Some(false)));
    let mut a = e.store.load("zzz", "1300000001").unwrap().unwrap();
    a.overrides.insert(s.tops[0].id.clone(), false);
    e.store.save(&a).unwrap();
    let s = s2(&e);
    assert_eq!((s.wins, s.tries, s.next_sure, s.tops[0].edited), (1, 3, Some(true), true));
}

#[test]
fn broken_file_is_kept() {
    let e = env("broken", b"");
    let d = e.dir.join("store/records/zzz");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("1300000001.json"), "{깨짐").unwrap();
    assert!(e.store.load("zzz", "1300000001").is_err());
    assert!(e.store.load("zzz", "../x").is_err());
}

#[test]
fn star_rail_uses_its_own_addresses() {
    use super::super::hsr::HSR;
    struct Rec(RefCell<Vec<String>>);
    impl Http for Rec {
        fn pause(&self, _: u64) {}
        fn get(&self, url: &str) -> Result<String, String> {
            self.0.borrow_mut().push(url.into());
            let list = if q(url, "end_id") == "0" && q(url, "gacha_type") == "21" {
                vec![serde_json::json!({"uid":"800000001","id":"1700000000000000001","item_id":"1014","name":"세이버","item_type":"캐릭터","rank_type":"5","time":"2025-07-12 10:00:00"})]
            } else { vec![] };
            Ok(serde_json::json!({"retcode":0,"data":{"region":"prod_official_asia","list":list}}).to_string())
        }
    }
    let e = env("hsr", b"");
    let c = e.dir.join("sr/StarRail_Data/webCaches/2.1/Cache/Cache_Data");
    fs::create_dir_all(&c).unwrap();
    fs::write(c.join("data_2"), b"\0https://public-operation-hkrpg-sg.hoyoverse.com/common/hkrpg_gacha_record/api/getGachaLog?authkey_ver=1&authkey=K&default_gacha_type=11&gacha_type=11&page=1&size=5&end_id=0\0").unwrap();
    let r = Rec(Default::default());
    let d = HSR.collect(&Ctx { http: &r, web: &NoWeb, store: &e.store, folder: Some(e.dir.join("sr")), home: e.dir.clone(), full: false, now: 5, progress: &|_| {}, log: &|_| {} }).unwrap();
    assert_eq!((d.uid.as_str(), d.added, d.warning), ("800000001", 1, None));
    let base = "https://public-operation-hkrpg-sg.hoyoverse.com/common/hkrpg_gacha_record/api/";
    for u in r.0.borrow().iter() {
        let want = if ["21", "22"].contains(&q(u, "gacha_type")) { "getLdGachaLog?" } else { "getGachaLog?" };
        assert!(u.strip_prefix(base).unwrap().starts_with(want), "{want}");
        assert_eq!(u.matches("&gacha_type=").count(), 1);
    }
}
