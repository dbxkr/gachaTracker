//! 호요랩의 공식 변조 통계 도구에서 옛 최고 등급 기록을 받는다.
//! 게임 안 기록 화면은 최근 것만 주지만, 이 도구는 버전마다 최고 등급과 그때까지의 횟수를 준다.
//! 사용자가 로그인한 창 안에서 조회하므로 로그인 정보나 쿠키는 이 코드로 넘어오지 않는다.
use super::*;
use crate::stats::align;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

pub struct Lab {
    pub site: &'static Site,
    /// 통계 도구 주소. "/" 로 끝난다
    pub api: &'static str,
    pub roles: &'static str,
    /// 채널 번호와 통계 도구가 쓰는 이름
    pub types: &'static [(&'static str, &'static str)],
}

pub static ZZZ: Lab = Lab {
    site: &Site {
        start: "https://act.hoyolab.com/zzz/event/gacha-record/index.html",
        origin: "https://act.hoyolab.com",
        apis: &["https://sg-act-public-api.hoyolab.com", "https://sg-public-api.hoyolab.com"],
        dir: "login-hoyolab",
        logout: "호요랩 로그아웃",
    },
    api: "https://sg-act-public-api.hoyolab.com/event/nap_gacha_record/api/zzz/",
    roles: "https://sg-public-api.hoyolab.com/binding/api/getUserGameRolesByCookie?game_biz=nap_global",
    types: &[
        ("2", "GACHA_TYPE_CHARACTER_UP"),
        ("3", "GACHA_TYPE_WEAPON_UP"),
        ("102", "GACHA_TYPE_CHARACTER_RETURN"),
        ("103", "GACHA_TYPE_WEAPON_RETURN"),
        ("1", "GACHA_TYPE_PERMANENT"),
        ("5", "GACHA_TYPE_BANGBOO"),
    ],
};

/// 로그인을 기다리는 시간 (3초마다 확인)
const LOGIN_TRIES: usize = 300;
const CHANGED: &str = "호요랩이 주는 자료의 형식이 달라서 읽지 못했어요. 저장된 기록은 그대로예요. [문제 알리기용 로그]를 보내 주세요.";

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// 칸의 이름과 종류만 적는다. 값은 적지 않는다.
fn shape(v: &Value, depth: usize) -> String {
    match v {
        Value::Object(m) if depth > 0 => {
            let inner: Vec<String> = m.iter().take(30)
                .map(|(k, x)| {
                    // 이름 자리에 번호가 오면 UID 일 수도 있으니 가린다
                    let k = if k.bytes().any(|b| b.is_ascii_digit()) { "#" } else { k.as_str() };
                    format!("{k}:{}", shape(x, depth - 1))
                }).collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(a) => format!("[{}]", a.first().map_or(String::new(), |x| shape(x, depth))),
        Value::Object(_) => "{}".into(),
        Value::String(_) => "s".into(),
        Value::Number(_) => "n".into(),
        Value::Bool(_) => "b".into(),
        Value::Null => "-".into(),
    }
}

fn zone(region: &str) -> i64 {
    match region.rsplit('_').next() {
        Some("us") => -5,
        Some("eu") => 1,
        _ => 8,
    }
}

type Key = (String, u64, u64, u32);

/// 기간별로 나뉜 최고 등급 목록을 꺼낸다. 형식이 다르면 None
fn periods(data: &Value, zone: i64, out: &mut Vec<Vec<(Key, Past)>>) -> Option<()> {
    // 기록이 없으면 list 가 비거나 없다
    if data["list"].is_null() {
        return Some(());
    }
    for period in data["list"].as_array()? {
        let list = &period["cur_records"];
        if list.is_null() {
            continue;
        }
        let mut got = vec![];
        for r in list.as_array()? {
            let rank = text(&r["rarity"]).to_ascii_uppercase();
            let item_id = text(&r["item_id"]);
            // 아직 안 나온 것을 빈 줄로 넣어 주기도 한다
            if item_id.is_empty() || item_id == "0" || !(rank == "S" || rank.ends_with("_S")) {
                continue;
            }
            let at: u64 = text(&r["record_time"]).parse().ok()?;
            let at = if at > 100_000_000_000 { at / 1000 } else { at };
            let count: u32 = text(&r["count"]).parse().ok()?;
            if item_id.len() > 10 || !item_id.bytes().all(|b| b.is_ascii_digit()) || !(1_700_000_000..5_000_000_000).contains(&at) {
                return None;
            }
            if count == 0 {
                continue;
            }
            let order = text(&r["sort"]).parse().unwrap_or(0);
            let name = Some(text(&r["name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| item_id.clone()).chars().take(60).collect();
            got.push(((item_id.clone(), at, order, count), Past { item_id, name, time: clock(at, zone), count }));
        }
        out.push(got);
    }
    Some(())
}

/// 기간을 넘겨 겹쳐 온 것을 정리하고 오래된 순서로 늘어놓는다.
fn join(periods: Vec<Vec<(Key, Past)>>, expected: usize) -> Vec<Past> {
    let mut all: Vec<(Key, Past)>;
    if periods.iter().map(Vec::len).sum::<usize>() == expected {
        all = periods.into_iter().flatten().collect();
    } else {
        // 한 기간 안에서 똑같은 줄이 두 번이면 정말 두 번이고, 다른 기간에 또 있으면 같은 것이다
        let mut best: HashMap<Key, Vec<(Key, Past)>> = HashMap::new();
        for p in periods {
            let mut group: HashMap<Key, Vec<(Key, Past)>> = HashMap::new();
            for x in p {
                group.entry(x.0.clone()).or_default().push(x);
            }
            for (k, v) in group {
                let b = best.entry(k).or_default();
                if v.len() > b.len() {
                    *b = v;
                }
            }
        }
        all = best.into_values().flatten().collect();
    }
    all.sort_by_key(|x| (x.0 .1, x.0 .2));
    all.into_iter().map(|x| x.1).collect()
}

impl Lab {
    /// Ok(None) 은 로그인이 필요한 상태.
    fn get(&self, ctx: &Ctx, url: &str) -> Result<Option<Value>, String> {
        let mut last = String::new();
        for n in 0..3 {
            match ctx.web.get(url) {
                Ok(body) => {
                    let v: Value = serde_json::from_str(&body).map_err(|_| "호요랩이 알 수 없는 응답을 보냈어요.")?;
                    match v["retcode"].as_i64() {
                        Some(0) => return Ok(Some(v["data"].clone())),
                        Some(-100) => return Ok(None),
                        c => {
                            last = format!("호요랩이 조회를 거절했어요. ({} {})", c.unwrap_or(-1), text(&v["message"]).chars().take(60).collect::<String>());
                            // 너무 자주 물었을 때만 다시 묻는다
                            if c != Some(-110) {
                                return Err(last);
                            }
                        }
                    }
                }
                Err(e) if ctx.web.closed() => return Err(e),
                Err(e) => last = e,
            }
            ctx.http.pause(1500 * (n + 1));
        }
        Err(last)
    }

    /// 로그인될 때까지 `url` 을 물어보고 그 답을 돌려준다.
    fn login(&self, ctx: &Ctx, url: &str) -> Result<Value, String> {
        if let Some(d) = self.get(ctx, url)? {
            return Ok(d);
        }
        ctx.web.show();
        (ctx.progress)("호요랩 로그인을 기다리는 중".into());
        for _ in 0..LOGIN_TRIES {
            ctx.http.pause(3000);
            if ctx.web.closed() {
                return Err("로그인 창이 닫혀서 멈췄어요. 다시 누르면 창이 열려요.".into());
            }
            // 로그인 화면으로 넘어가 있는 동안에는 조회가 안 되는 게 정상이다
            let v = ctx.web.get(url).ok().and_then(|b| serde_json::from_str::<Value>(&b).ok());
            match v.as_ref().and_then(|v| v["retcode"].as_i64()) {
                Some(0) => {
                    ctx.web.hide();
                    return Ok(v.unwrap()["data"].clone());
                }
                Some(-100) | None => {}
                // 로그인은 됐는데 조회가 안 된다
                Some(_) => {
                    ctx.web.hide();
                    return self.get(ctx, url)?.ok_or("호요랩에 로그인되지 않았어요. 다시 눌러 주세요.".into());
                }
            }
        }
        Err("로그인을 기다리다 멈췄어요. 준비되면 다시 눌러 주세요.".into())
    }

    fn read(&self, ctx: &Ctx, game: &Game, uid: &str, region: &str) -> Result<(BTreeMap<String, Official>, Vec<&'static str>), String> {
        const OUT: &str = "도중에 로그인이 풀렸어요. 다시 눌러 주세요.";
        let url = |name: &str, more: &str| format!("{}{name}?uid={uid}&region={region}&lang=ko-kr{more}", self.api);
        let index = self.login(ctx, &url("index", ""));
        // 로그인한 계정에 이 UID 가 있는지. 확인이 안 되면 아래에서 기록끼리 비교하는 것으로 대신한다.
        match self.get(ctx, self.roles) {
            Ok(Some(d)) if d["list"].is_array() => {
                if !d["list"].as_array().unwrap().iter().any(|r| text(&r["game_uid"]) == uid) {
                    return Err(format!("이 호요랩 계정에는 UID {uid}가 없어요. 다른 계정이면 설정에서 [{}]을 하고 다시 눌러 주세요.", self.site.logout));
                }
            }
            r => (ctx.log)(&format!("호요랩 계정 확인 건너뜀: {}", r.map_or_else(|e| e, |d| d.map_or("로그인 필요".into(), |d| shape(&d, 3))))),
        }
        let index = index?;
        let ask = |name: &str, more: &str| {
            ctx.http.pause(450);
            let d = self.get(ctx, &url(name, more))?.ok_or(OUT)?;
            Ok::<_, String>(d)
        };
        let bad = |what: &str, v: &Value| {
            (ctx.log)(&format!("호요랩 {what} 형식이 다름: {}", shape(v, 4)));
            CHANGED.to_string()
        };
        (ctx.progress)("호요랩 통계를 받는 중".into());
        (ctx.log)(&format!("호요랩 index: {}", shape(&index, 4)));
        let stats = index["type_stats"].as_array().ok_or_else(|| bad("index", &index))?;
        let now = text(&index["cur_ver"]);
        let (mut out, mut short) = (BTreeMap::new(), vec![]);
        for (key, name) in self.types {
            let Some(row) = stats.iter().find(|r| [*key, *name].contains(&text(&r["gacha_type"]).as_str())) else { continue };
            let expected: usize = text(&row["s_count"]).parse().map_err(|_| bad("index", &index))?;
            if expected == 0 {
                continue;
            }
            let pool = game.pools.iter().find(|p| p.key == *key).ok_or(CHANGED)?;
            (ctx.progress)(format!("{} 옛 기록", pool.name));
            let mut found = vec![];
            let d = ask("cur_pool_stat", &format!("&gacha_type={key}"))?;
            (ctx.log)(&format!("호요랩 cur {key}: {}", shape(&d, 5)));
            periods(&d, zone(region), &mut found).ok_or_else(|| bad("cur", &d))?;
            let versions: BTreeSet<String> = row["has_data_vers"].as_array().into_iter().flatten().map(text)
                .filter(|v| *v != now && !v.is_empty() && v.len() <= 12 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')).collect();
            for group in versions.into_iter().collect::<Vec<_>>().chunks(8) {
                let d = ask("hist_pool_stat", &format!("&gacha_type={key}&vers={}", group.join("%2C")))?;
                (ctx.log)(&format!("호요랩 hist {key}: {}", shape(&d, 5)));
                periods(&d, zone(region), &mut found).ok_or_else(|| bad("hist", &d))?;
            }
            let tops = join(found, expected);
            (ctx.log)(&format!("호요랩 {key}: 전체 {expected}, 받음 {}", tops.len()));
            let whole = tops.len() == expected;
            if !whole {
                short.push(pool.name);
            }
            if tops.iter().any(|t| t.count > pool.hard) {
                return Err(bad("횟수", &d));
            }
            out.insert(key.to_string(), Official { whole, tops });
        }
        Ok((out, short))
    }

    pub fn fill(&self, ctx: &Ctx, game: &Game, uid: &str) -> Result<String, String> {
        let acc = ctx.store.load(game.id, uid)?.ok_or("먼저 [기록 가져오기]로 계정을 추가해 주세요.")?;
        if uid.is_empty() || !uid.bytes().all(|b| b.is_ascii_digit()) {
            return Err("이 계정은 호요랩에서 찾을 수 없어요.".into());
        }
        // 기록에 서버 이름이 없으면 UID 앞자리로 안다
        let region = match (acc.region.as_str(), uid.get(..2)) {
            (r, _) if r.starts_with("prod_gf_") && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') => r.to_string(),
            (_, Some("10")) => "prod_gf_us".into(),
            (_, Some("15")) => "prod_gf_eu".into(),
            (_, Some("17")) => "prod_gf_sg".into(),
            (_, Some("13")) => "prod_gf_jp".into(),
            _ => return Err("호요랩은 글로벌 서버 계정만 조회할 수 있어요.".into()),
        };
        (ctx.progress)("호요랩에 연결하는 중".into());
        ctx.web.open(self.site)?;
        let r = self.read(ctx, game, uid, &region);
        ctx.web.close();
        let (got, short) = r?;
        // 저장 직전에 다시 읽어, 그 사이 바뀐 것이 있어도 덮어쓰지 않는다
        let mut acc = ctx.store.load(game.id, uid)?.ok_or("저장된 계정을 찾지 못했어요.")?;
        // 두 곳에 다 있는 것끼리 횟수가 같은지 본다. 다르면 세는 방식이 다른 것이라 섞으면 안 된다.
        let (mut same, mut differ, mut olds, mut mine) = (0, 0, 0, 0);
        for (key, o) in &got {
            let Some(pool) = game.pools.iter().find(|p| p.key == key) else { continue };
            let plain = Account { official: BTreeMap::new(), ..acc.clone() };
            let pulls = plain.pulls.get(key).map_or(&[][..], |v| v);
            let (old, pairs) = align(pulls, &o.tops);
            olds += old.len();
            for t in crate::stats::pool_stats(pool, &plain, &|_| None).tops {
                mine += 1;
                match pairs.get(&t.id) {
                    Some(n) if (t.at_least && *n >= t.count) || *n == t.count => same += 1,
                    Some(_) => differ += 1,
                    None => {}
                }
            }
        }
        (ctx.log)(&format!("호요랩 비교: 같음 {same}, 다름 {differ}, 옛 기록 {olds}"));
        if differ > 0 && differ * 10 >= same + differ {
            return Err(format!("호요랩의 횟수가 앱의 기록과 {differ}개 달라서 채우지 않았어요. 저장된 기록은 그대로예요. [문제 알리기용 로그]를 보내 주세요."));
        }
        // 앱에 있는 것이 하나도 안 보이면 다른 계정의 자료일 수 있다
        if mine > 0 && same == 0 && !got.is_empty() {
            return Err("호요랩의 기록이 앱의 기록과 하나도 겹치지 않아서 채우지 않았어요. 로그인한 계정을 확인해 주세요.".into());
        }
        if got.is_empty() {
            return Err("호요랩에 나온 기록이 없어요.".into());
        }
        acc.official = got;
        ctx.store.save(&acc)?;
        let top = game.tiers[0];
        let mut msg = if olds > 0 { format!("옛 {top} {olds}개를 채웠어요.") } else { format!("더 채울 옛 {top}이 없어요.") };
        if same + differ == 0 {
            msg += " 겹치는 기록이 없어서 횟수가 맞는지는 비교하지 못했어요.";
        }
        if !short.is_empty() {
            msg += &format!(" {}은 호요랩이 일부만 줬어요.", short.join(", "));
        }
        Ok(msg)
    }
}

#[cfg(test)]
#[path = "hoyolab_test.rs"]
mod tests;
