use super::*;
use crate::stats::{pool_stats, PoolStats};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

struct Fake {
    waits: Cell<usize>,
    uid: &'static str,
    shift: u32,
    asked: RefCell<Vec<String>>,
    logs: RefCell<Vec<String>>,
}
impl Http for Fake {
    fn get(&self, _: &str) -> Result<String, String> { unreachable!() }
    fn pause(&self, _: u64) {}
}
/// 한국 시각 글자를 서버가 주는 초로
fn at(day: u64, hour: u64) -> u64 {
    // 2026-01-01 00:00 (UTC+8)
    1_767_196_800 + day * 86400 + hour * 3600
}
impl Web for Fake {
    fn open(&self, s: &'static Site) -> Result<(), String> {
        assert_eq!((s.origin, s.dir), ("https://act.hoyolab.com", "login-hoyolab"));
        Ok(())
    }
    fn get(&self, url: &str) -> Result<String, String> {
        assert!(ZZZ.site.apis.iter().any(|a| url.starts_with(&format!("{a}/"))), "{url}");
        self.asked.borrow_mut().push(url.into());
        if self.waits.get() > 0 {
            self.waits.set(self.waits.get() - 1);
            return Ok(json!({"data": null, "message": "Login expired", "retcode": -100}).to_string());
        }
        let rec = |id: &str, t: u64, n: u32| json!({"item_id": id, "name": "도구이름", "rarity": "S", "count": n, "record_time": t.to_string(), "sort": "1"});
        if self.uid.is_empty() && url.starts_with(ZZZ.roles) {
            return Err("막힘".into());
        }
        let data = if url.starts_with(ZZZ.roles) {
            json!({"list": [{"game_uid": self.uid, "region": "prod_gf_jp"}]})
        } else if url.contains("/index?") {
            json!({"cur_ver": "3.4", "type_stats": [
                {"gacha_type": "GACHA_TYPE_CHARACTER_UP", "total_count": 300, "s_count": 5, "has_data_vers": ["3.4", "2.5", "2.6"]},
                {"gacha_type": "GACHA_TYPE_BANGBOO", "total_count": 0, "s_count": 0}]})
        } else if url.contains("/cur_pool_stat?") {
            json!({"list": [{"cur_records": [{"item_id": "0", "rarity": "S", "count": 9, "record_time": "0"}, rec("1581", at(12, 0), 7 + self.shift), rec("1571", at(10, 0), 60)]}]})
        } else {
            assert!(url.contains("vers=2.5%2C2.6") && url.contains("gacha_type=2"), "{url}");
            // 같은 기록이 두 기간에 겹쳐 온다
            json!({"list": [{"cur_records": [rec("1571", at(10, 0), 60), rec("1041", at(5, 0), 80)]}, {"cur_records": [rec("1041", at(5, 0), 80), rec("1571", at(3, 0), 20), rec("1021", at(1, 0), 75)]}, {"cur_records": null}]})
        };
        Ok(json!({"data": data, "message": "OK", "retcode": 0}).to_string())
    }
    fn show(&self) {}
    fn hide(&self) {}
    fn close(&self) {}
    fn closed(&self) -> bool { false }
}
fn fake() -> Fake {
    Fake { waits: Cell::new(0), uid: "1300000001", shift: 0, asked: Default::default(), logs: Default::default() }
}
fn pull(id: usize, item: &str, tier: Tier, t: u64) -> Pull {
    Pull { id: id.to_string(), item_id: item.into(), name: "게임이름".into(), kind: String::new(), tier, time: clock(t, 8), banner: String::new(), free: false }
}
/// 받은 기록은 1571 의 60회 중 마지막 41회부터 남아 있다
fn store(name: &str) -> (Store, PathBuf) {
    let dir = std::env::temp_dir().join(format!("gachatracker-lab-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let s = Store { root: dir.clone() };
    let mut a = Account::new("zzz", "1300000001");
    let mut v: Vec<Pull> = (1..=40).map(|i| pull(i, "13", Tier::Low, at(9, 0))).collect();
    v.push(pull(41, "1571", Tier::Top, at(10, 0)));
    v.extend((42..=47).map(|i| pull(i, "13", Tier::Low, at(11, 0))));
    v.push(pull(48, "1581", Tier::Top, at(12, 0)));
    v.push(pull(49, "13", Tier::Mid, at(13, 0)));
    a.pulls.insert("2".into(), v);
    s.save(&a).unwrap();
    (s, dir)
}
fn run(s: &Store, f: &Fake) -> Result<String, String> {
    find("zzz").unwrap().past(&Ctx { http: f, web: f, store: s, folder: None, home: PathBuf::new(), full: false, now: 5, progress: &|_| {}, log: &|t| f.logs.borrow_mut().push(t.into()) }, "1300000001")
}
fn stats(s: &Store) -> PoolStats {
    let a = s.load("zzz", "1300000001").unwrap().unwrap();
    let p = find("zzz").unwrap();
    pool_stats(&p.game().pools[0], &a, &|x| p.featured("2", x, &Ups::new()))
}

#[test]
fn fills_old_tops_and_exact_count() {
    let (s, d) = store("ok");
    let b = stats(&s);
    assert_eq!((b.total, b.top, b.tops[1].count, b.tops[1].at_least, b.tries), (49, 2, 41, true, 1));
    let f = fake();
    f.waits.set(3); // 로그인할 때까지
    assert_eq!(run(&s, &f).unwrap(), "옛 S급 3개를 채웠어요.");
    let a = stats(&s);
    let t: Vec<_> = a.tops.iter().map(|t| (t.item.as_str(), t.count, t.at_least, t.featured, t.guaranteed, t.old)).collect();
    assert_eq!(t, [
        ("1581", 7, false, Some(true), false, false),
        ("1571", 60, false, Some(true), true, false),
        ("1041", 80, false, Some(false), false, true),
        ("1571", 20, false, Some(true), true, true),
        ("1021", 75, false, Some(false), false, true),
    ]);
    // 75+20+80+60+7 다음에 한 번 더 뽑음
    assert_eq!((a.total, a.total_at_least, a.old, a.top, a.mid, a.pity, a.pity_at_least), (243, false, 3, 5, 1, 1, false));
    assert_eq!((a.wins, a.tries), (1, 3));
    // 다시 해도 늘지 않고, 받은 기록은 그대로다
    run(&s, &fake()).unwrap();
    assert_eq!((stats(&s).top, s.load("zzz", "1300000001").unwrap().unwrap().pulls["2"].len()), (5, 49));
    // 로그에는 값이 남지 않는다
    let log = f.logs.borrow().join("\n");
    assert!(log.contains("type_stats") && !log.contains("1300000001") && !log.contains("1571") && !log.contains("도구이름"), "{log}");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn refuses_when_counts_differ_or_uid_missing() {
    let (s, d) = store("bad");
    let f = Fake { shift: 1, ..fake() };
    assert!(run(&s, &f).unwrap_err().contains("달라서"));
    let f = Fake { uid: "1300000009", ..fake() };
    assert!(run(&s, &f).unwrap_err().contains("없어요"));
    assert_eq!((stats(&s).top, stats(&s).old), (2, 0));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn newer_tops_wait_for_sync() {
    let (s, d) = store("new");
    let mut a = s.load("zzz", "1300000001").unwrap().unwrap();
    a.pulls.get_mut("2").unwrap().truncate(47); // 1581 을 아직 안 받은 상태
    s.save(&a).unwrap();
    run(&s, &fake()).unwrap();
    let x = stats(&s);
    assert_eq!((x.tops[0].item.as_str(), x.top, x.pity), ("1571", 4, 6));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn works_without_role_list_but_not_with_strangers() {
    let (s, d) = store("norole");
    let f = Fake { uid: "", ..fake() };
    assert!(run(&s, &f).unwrap().starts_with("옛 S급 3개"));
    let mut a = Account::new("zzz", "1300000001");
    a.pulls.insert("2".into(), vec![pull(1, "1601", Tier::Top, at(12, 0))]);
    s.save(&a).unwrap();
    assert!(run(&s, &f).unwrap_err().contains("겹치지 않아서"));
    std::fs::remove_dir_all(d).unwrap();
}
