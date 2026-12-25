use super::*;
use crate::stats::{pool_stats, PoolStats, Spark};
use serde_json::json;
use std::cell::{Cell, RefCell};

/// 엔드필드 서버 흉내. 묶음별 기록(최신순)을 5개씩 돌려준다.
#[derive(Default)]
struct Fake {
    lists: BTreeMap<&'static str, Vec<Value>>,
    token: &'static str,
    fail: Cell<Option<&'static str>>,
    urls: RefCell<Vec<String>>,
}
fn q<'a>(url: &'a str, k: &str) -> &'a str {
    url.split(['?', '&']).find_map(|x| x.strip_prefix(&format!("{k}="))).unwrap_or("")
}
impl Http for Fake {
    fn pause(&self, _: u64) {}
    fn get(&self, url: &str) -> Result<String, String> {
        self.urls.borrow_mut().push(url.into());
        let path = url.strip_prefix("https://ef-webview.gryphline.com/api/").expect("공식 서버만");
        assert_eq!(url.matches('?').count(), 1);
        if path.starts_with("content?") {
            assert!(!url.contains("token"));
            return Ok(if q(url, "pool_id") == "special_2_0_1" {
                json!({"code":0,"data":{"pool":{"up6_name":"신캐","all":[{"id":"chr_0004_a","name":"딴캐"},{"id":"chr_0099_new","name":"신캐"}]}}})
            } else {
                json!({"code":40402,"msg":"Pool not found","data":{}})
            }.to_string());
        }
        if q(url, "token") != self.token || q(url, "server_id") != "2" {
            return Ok(r#"{"code":40100,"msg":"Token is invalid","data":{}}"#.into());
        }
        let what = if path.starts_with("record/weapon?") { "weapon" } else { q(url, "pool_type").rsplit('_').next().unwrap() };
        let seq = q(url, "seq_id");
        if self.fail.get() == Some(what) && !seq.is_empty() {
            return Err("끊김".into());
        }
        let left: Vec<&Value> = self.lists.get(what).into_iter().flatten()
            .filter(|v| seq.is_empty() || v["seqId"].as_str().unwrap().parse::<u64>().unwrap() < seq.parse().unwrap()).collect();
        Ok(json!({"code":0,"msg":"","data":{"list":left.iter().take(5).collect::<Vec<_>>(),"hasMore":left.len()>5}}).to_string())
    }
}
const T0: u64 = 1_780_000_000_000;
fn rec(n: u64, banner: &str, item: &str, rarity: u32, free: bool) -> Value {
    let k = if item.starts_with("wpn") { "weapon" } else { "char" };
    json!({"kind":"draw","poolId":banner,"poolName":format!("이름 {banner}"),format!("{k}Id"):item,format!("{k}Name"):item,
        "rarity":rarity,"isFree":free,"isNew":false,"gachaTs":(T0+n*1000).to_string(),"seqId":n.to_string()})
}
fn low(r: std::ops::RangeInclusive<u64>, banner: &str) -> Vec<Value> {
    r.map(|n| rec(n, banner, if banner.contains('w') { "wpn_sword_0001" } else { "chr_0019_karin" }, 4, false)).collect()
}
fn newest(mut v: Vec<Value>) -> Vec<Value> {
    v.reverse();
    v
}
struct Env { dir: PathBuf, store: Store }
impl Drop for Env { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.dir); } }
fn env(name: &str, log: &str) -> Env {
    let dir = std::env::temp_dir().join(format!("gt-ef-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let d = dir.join("AppData/LocalLow/Gryphline/Endfield/sdklogs");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("HGWebview.log"), log).unwrap();
    Env { store: Store { root: dir.join("store") }, dir }
}
const LOG: &str = "[I] open https://ef-webview.gryphline.com/page/gacha_char?pool_id=x&u8_token=GOOD%2Btok%3D&server=2&lang=ko-kr\n[I] close\n[I] open https://ef-webview.gryphline.com/page/giftcode?u8_token=GIFT&server=2\n";
fn run(e: &Env, f: &Fake, full: bool) -> Result<Done, Fail> {
    Endfield.collect(&Ctx { http: f, web: &NoWeb, store: &e.store, folder: None, home: e.dir.clone(), full, now: 5, progress: &|_| {}, log: &|_| {} })
}
fn stats(e: &Env, uid: &str, key: &str) -> PoolStats {
    let a = e.store.load("endfield", uid).unwrap().unwrap();
    let ups: Ups = a.banners.iter().filter(|b| !b.1.up.is_empty()).map(|(k, b)| (k.clone(), b.up.clone())).collect();
    let pool = GAME.pools.iter().find(|p| p.key == key).unwrap();
    pool_stats(pool, &a, &|p| Endfield.featured(key, p, &ups))
}

#[test]
fn finds_newest_official_link_only() {
    let t = "https://ef-webview.gryphline.com/page/gacha?u8_token=OLD&server=3\n\
        a \"https://ef-webview.gryphline.com/page/gacha?server=2&u8_token=a+b/c=\" b\n\
        https://ef-webview.gryphline.com.evil.com/page?u8_token=E1&server=2\n\
        https://evil.com/?x=https://ef-webview.gryphline.comx?u8_token=E2\n\
        https://ef-webview.gryphline.com/page/gacha?u8_token=E3{}&server=2\n\
        https://ef-webview.gryphline.com/page/giftcode?u8_token=G&server=2";
    let v: Vec<(String, Option<String>)> = links(t.as_bytes()).into_iter().map(|l| (l.token, l.server)).collect();
    assert_eq!(v, [("a%2Bb%2Fc%3D".to_string(), Some("2".to_string())), ("OLD".into(), Some("3".into()))]);
}

#[test]
fn server_clock() {
    assert_eq!(local_time(1_769_040_000_000, "2"), "2026-01-22 08:00:00");
    assert_eq!(local_time(1_769_040_000_000, "3"), "2026-01-21 19:00:00");
    assert_eq!(local_time(1_709_164_800_000, "2"), "2024-02-29 08:00:00");
}

#[test]
fn chartered_rules_and_resume() {
    let e = env("char", LOG);
    let mut f = Fake { token: "GOOD%2Btok%3D", ..Default::default() };
    // 이본 배너: 30회째 픽뚫, 그 뒤 40회. 긴급 모집 6성은 천장을 건드리지 않는다.
    let mut v = low(1..=70, "special_1_0_2");
    v[29] = rec(30, "special_1_0_2", "chr_0009_azrila", 6, false);
    v.push(rec(71, "special_1_0_2", "chr_0015_lifeng", 6, true));
    // 다음 배너로 80회 천장은 이어지고 120회 확정은 새로 센다
    v.extend(low(72..=81, "special_1_1_1"));
    v[80] = rec(81, "special_1_1_1", "chr_0027_tangtang", 6, false);
    v.push(json!({"kind":"gift_intel_book","poolId":"special_1_1_1","gachaTs":"1","seqId":"82"}));
    v.extend(low(83..=90, "special_1_1_1"));
    f.lists.insert("Special", newest(v.clone()));
    assert_eq!(run(&e, &f, false).unwrap(), Done { uid: "asia-1".into(), added: 89, warning: None });
    let s = stats(&e, "asia-1", "special");
    let t: Vec<_> = s.tops.iter().map(|t| (t.count, t.featured, t.free, t.at_least)).collect();
    assert_eq!(t, [(50, Some(true), false, false), (0, Some(false), true, false), (30, Some(false), false, true)]);
    assert_eq!((s.pity, s.wins, s.tries, s.avg), (8, 1, 2, Some(50.0)));
    assert_eq!(s.spark, Some(Spark { banner: "이름 special_1_1_1".into(), count: 18, at: 120, done: true, at_least: false }));

    // 이어 받기: 아는 기록을 만나면 멈추고, 처음 보는 배너의 픽업은 공식 서버에 물어본다
    v.extend(low(91..=93, "special_2_0_1"));
    v.push(rec(94, "special_2_0_1", "chr_0099_new", 6, false));
    f.lists.insert("Special", newest(v));
    f.urls.borrow_mut().clear();
    assert_eq!(run(&e, &f, false).unwrap(), Done { uid: "asia-1".into(), added: 4, warning: None });
    assert_eq!(f.urls.borrow().len(), 1 + 1 + 5 + 1); // 확인 1, 특별 1쪽, 나머지 묶음 5, 배너 1
    let s = stats(&e, "asia-1", "special");
    assert_eq!((s.tops[0].featured, s.tops[0].count, s.has_gap), (Some(true), 12, false));
    assert_eq!(run(&e, &f, true).unwrap().added, 0);
    let raw = fs::read_to_string(e.dir.join("store/records/endfield/asia-1.json")).unwrap();
    assert!(!raw.contains("GOOD") && !raw.contains("tok%3D"));
}

#[test]
fn spark_guarantee_is_not_a_coin_flip() {
    let e = env("spark", LOG);
    let mut f = Fake { token: "GOOD%2Btok%3D", ..Default::default() };
    let mut v = low(1..=1, "special_1_0_1");
    v.extend(low(2..=121, "special_1_1_1"));
    v[60] = rec(61, "special_1_1_1", "chr_0009_azrila", 6, false);
    v[120] = rec(121, "special_1_1_1", "chr_0027_tangtang", 6, false);
    f.lists.insert("Special", newest(v));
    run(&e, &f, false).unwrap();
    let s = stats(&e, "asia-1", "special");
    assert_eq!((s.wins, s.tries, s.tops[0].guaranteed, s.tops[0].count), (0, 1, true, 60));
}

#[test]
fn weapon_pity_is_per_banner() {
    let e = env("wpn", LOG);
    let mut f = Fake { token: "GOOD%2Btok%3D", ..Default::default() };
    let mut v = low(1..=20, "weponbox_1_1_1");
    v.extend(low(21..=30, "weponbox_1_1_2"));
    v.extend(low(31..=40, "weponbox_1_1_1"));
    v[39] = rec(40, "weponbox_1_1_1", "wpn_pistol_0011", 6, false);
    // 재구축 신청: 회차가 바뀌면 40회 천장은 새로, 80회 확정은 이어서
    for (n, round) in (41..=50).map(|n| (n, "1")).chain((51..=60).map(|n| (n, "2"))) {
        let mut r = rec(n, "rerun_wpn_yvonne", "wpn_sword_0001", 5, false);
        r["poolVersion"] = json!(round);
        v.push(r);
    }
    f.lists.insert("weapon", newest(v));
    assert_eq!(run(&e, &f, false).unwrap().added, 60);
    let s = stats(&e, "asia-1", "weapon");
    assert_eq!((s.total, s.tops[0].count, s.tops[0].featured, s.pity), (40, 30, Some(true), 0));
    assert_eq!(s.banner, "이름 weponbox_1_1_1");
    let s = stats(&e, "asia-1", "rerun_weapon");
    assert_eq!((s.total, s.pity, s.mid, s.spark.unwrap().count), (20, 10, 20, 20));
}

#[test]
fn accounts_are_told_apart() {
    let e = env("acc", LOG);
    let mut f = Fake { token: "GOOD%2Btok%3D", ..Default::default() };
    f.lists.insert("Special", newest(low(1..=12, "special_1_0_1")));
    assert_eq!(run(&e, &f, false).unwrap().uid, "asia-1");
    // 겹치는 기록이 없으면 다른 계정. 도중에 끊겨 확실하지 않으면 저장하지 않는다.
    f.lists.insert("Special", newest((1..=12).map(|n| rec(5000 + n, "special_1_0_1", "chr_0019_karin", 4, false)).collect()));
    f.lists.insert("Standard", newest((1..=12).map(|n| rec(6000 + n, "standard", "chr_0019_karin", 4, false)).collect()));
    f.fail.set(Some("Standard"));
    assert!(matches!(run(&e, &f, false), Err(Fail::Other(m)) if m.contains("저장하지 않았어요")));
    f.fail.set(None);
    assert_eq!(run(&e, &f, false).unwrap(), Done { uid: "asia-2".into(), added: 24, warning: None });
    // 아는 계정이면 끊기기 전까지의 묶음은 저장한다
    f.lists.get_mut("Special").unwrap().insert(0, rec(7000, "special_1_0_1", "chr_0019_karin", 4, false));
    f.fail.set(Some("Standard"));
    let mut more: Vec<Value> = (1..=12).map(|n| rec(8000 + n, "standard", "chr_0019_karin", 4, false)).collect();
    more.reverse();
    let old = f.lists.remove("Standard").unwrap();
    more.extend(old);
    f.lists.insert("Standard", more);
    let d = run(&e, &f, false).unwrap();
    assert_eq!((d.uid.as_str(), d.added), ("asia-2", 1));
    assert!(d.warning.unwrap().contains("기초 헤드헌팅"));
    f.fail.set(None);
    assert_eq!(run(&e, &f, false).unwrap().added, 12);
    assert_eq!(Endfield.account_label("asia-2"), "아시아 서버 계정 2");
}

#[test]
fn asks_to_open_the_game_page() {
    let f = Fake { token: "NEW", ..Default::default() };
    assert!(matches!(run(&env("old", LOG), &f, false), Err(Fail::NeedOpen(m)) if m.contains("유효")));
    assert!(matches!(run(&env("no", "none"), &f, false), Err(Fail::NeedOpen(m)) if m.contains("아직")));
    let e = env("miss", "");
    fs::remove_dir_all(e.dir.join("AppData")).unwrap();
    assert!(matches!(run(&e, &f, false), Err(Fail::NeedOpen(m)) if m.contains("아직")));
}

#[test]
fn changed_format_is_reported() {
    let e = env("fmt", LOG);
    let mut f = Fake { token: "GOOD%2Btok%3D", ..Default::default() };
    f.lists.insert("Special", vec![json!({"poolId":"special_1_0_1","charId":"../x","rarity":6,"gachaTs":"1","seqId":"1"})]);
    assert!(matches!(run(&e, &f, false), Err(Fail::Other(m)) if m.contains("업데이트")));
}

/// 크로미엄 블록 파일 흉내: 칸 번호, 만든 시각, 주소
fn cache(rows: &[(usize, u64, &str)]) -> Vec<u8> {
    let mut b = vec![0u8; 8192 + 256 * 40];
    for (slot, made, url) in rows {
        let at = 8192 + slot * 256;
        let key = format!("1/0/_dk_https://gryphline.com https://gryphline.com {url}");
        b[at + 24..at + 32].copy_from_slice(&made.to_le_bytes());
        b[at + 32..at + 36].copy_from_slice(&(key.len() as u32).to_le_bytes());
        b[at + 96..at + 96 + key.len()].copy_from_slice(key.as_bytes());
    }
    b
}

#[test]
fn newest_cache_entry_beats_old_log() {
    const T: u64 = 13_440_000_000_000_000;
    let long = "p".repeat(300);
    let blob = cache(&[
        (20, T, "https://ef-webview.gryphline.com/api/record/char?lang=ko-kr&token=OLDER&server_id=2"),
        // 빈칸을 다시 쓰면 최신 항목이 앞쪽에 올 수 있다. 토큰이 다음 칸에 걸친 긴 주소.
        (3, T + 9, &format!("https://ef-webview.gryphline.com/page/gacha_char?x={long}&token=WRONG&u8_token=GOOD%2Btok%3D&server=2")),
    ]);
    let v: Vec<String> = links(&blob).into_iter().map(|l| l.token).collect();
    assert_eq!(v, ["GOOD%2Btok%3D", "OLDER"]);

    let e = env("cache", &LOG.replace("GOOD%2Btok%3D", "JANUARY"));
    let mut f = Fake { token: "GOOD%2Btok%3D", ..Default::default() };
    f.lists.insert("Special", newest(low(1..=3, "special_1_0_1")));
    assert!(matches!(run(&e, &f, false), Err(Fail::NeedOpen(m)) if m.contains("캐시 0개, 로그 1개")));
    let d = e.dir.join("AppData/Local/PlatformProcess/Cache");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("data_1"), blob).unwrap();
    assert_eq!(run(&e, &f, false).unwrap().added, 3);
}
