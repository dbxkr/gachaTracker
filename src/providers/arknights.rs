//! 명일방주 (한국 서버)
//! 요스타 계정 센터에 로그인한 창 안에서 기록을 받아 온다. 로그인 정보나 쿠키는 이 코드로 넘어오지 않는다.
use super::*;
use crate::catalog::safe_id;
use serde_json::Value;

static GAME: Game = Game {
    id: "arknights",
    name: "명일방주",
    short: "명일방주",
    glyph: "A",
    verb: "헤드헌팅",
    accent: "#ffd21f",
    tiers: ["6성", "5성", "3·4성"],
    folder_hint: "",
    steps: &[
        "[기록 가져오기]를 누르면 요스타 계정 센터 창이 열립니다. 게임은 켜지 않아도 돼요.",
        "그 창에서 명일방주에 연동한 요스타 계정으로 로그인합니다.",
        "로그인하면 기록을 받고 창이 저절로 닫힙니다.",
    ],
    pools: &[
        Pool::new("standard", "표준 헤드헌팅", 99, Rule::Plain),
        Pool::new("limited", "한정 헤드헌팅", 99, Rule::Plain).spark(300).per_banner(),
        Pool::new("kernel", "커널 헤드헌팅", 99, Rule::Plain),
        Pool::new("collab", "콜라보 헤드헌팅", 99, Rule::Plain).spark(120).per_banner(),
        Pool::new("etc", "그 밖의 헤드헌팅", 99, Rule::Plain).per_banner(),
    ],
};

static SITE: Site = Site {
    start: "https://account.yostar.kr",
    origin: "https://account.yostar.kr",
    apis: &[],
    dir: "login",
    logout: "요스타 로그아웃",
};

/// 한 번에 받는 개수
const PAGE: usize = 100;
const MAX_PAGES: usize = 500;
/// 로그인을 기다리는 시간 (2초마다 확인)
const LOGIN_TRIES: usize = 450;

pub struct Arknights;

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// 배너 이름으로 채널을 가른다. 표준과 커널만 6성 확률이 다음 배너로 이어진다.
fn pool_of(banner: &str, kind: &str) -> &'static str {
    let b = banner.to_ascii_uppercase();
    let starts = |v: &[&str]| v.iter().any(|h| b.starts_with(h));
    // CLASSIC_ATTAIN, ATTAIN(셀레브레이션), BOOT(신규), RETURN(복귀)은 따로 센다
    if starts(&["CLASSIC_ATTAIN", "ATTAIN", "BOOT", "RETURN"]) {
        "etc"
    } else if starts(&["CLASSIC", "FESCLASSIC"]) {
        "kernel"
    } else if starts(&["LIMITED"]) {
        "limited"
    } else if starts(&["LINKAGE"]) {
        "collab"
    } else if starts(&["NORM", "SINGLE", "DOUBLE", "SPECIAL"]) {
        "standard"
    } else if kind.contains("한정") {
        "limited"
    } else if kind.contains("커널") || kind.contains("중견") {
        "kernel"
    } else if kind.contains("콜라보") {
        "collab"
    } else {
        "etc"
    }
}

/// 초 또는 밀리초를 초로
fn seconds(v: &Value) -> Option<u64> {
    let n = v.as_u64()?;
    let s = if n > 100_000_000_000 { n / 1000 } else { n };
    (1_500_000_000..5_000_000_000).contains(&s).then_some(s)
}

fn tier(r: &Value) -> Option<Tier> {
    // "6성" 처럼 오거나, 예전 백업처럼 0 부터 센 rarity 만 있을 수 있다
    let star = text(&r["star"]).chars().find(char::is_ascii_digit).and_then(|c| c.to_digit(10));
    match star.or_else(|| text(&r["rarity"]).parse::<u32>().ok().map(|n| n + 1))? {
        6 => Some(Tier::Top),
        5 => Some(Tier::Mid),
        1..=4 => Some(Tier::Low),
        _ => None,
    }
}

/// 받은 목록(최신순)을 채널별 기록으로. 형식이 다르면 None.
/// 서버가 기록 번호를 주지 않아서 "시각 + 그 시각의 몇 번째"로 번호를 만든다. 10연차는 시각이 모두 같다.
fn convert(rows: &[Value]) -> Option<(BTreeMap<&'static str, Vec<Pull>>, BTreeMap<String, String>)> {
    let mut left: BTreeMap<u64, usize> = BTreeMap::new();
    for r in rows {
        *left.entry(seconds(&r["at"])?).or_default() += 1;
    }
    let (mut pools, mut names) = (BTreeMap::<_, Vec<Pull>>::new(), BTreeMap::new());
    for r in rows {
        let at = seconds(&r["at"])?;
        let n = left.get_mut(&at)?;
        let nth = *n;
        *n -= 1;
        let item = text(&r["charId"]);
        if !safe_id(&item) {
            return None;
        }
        let banner: String = text(&r["poolId"]).chars().take(60).collect();
        let name: String = text(&r["poolName"]).chars().take(60).collect();
        if !banner.is_empty() && !name.is_empty() {
            names.insert(banner.clone(), name);
        }
        let shown = text(&r["atStr"]);
        let good = shown.len() == 19 && shown.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b' ',
            13 | 16 => b == b':',
            _ => b.is_ascii_digit(),
        });
        pools.entry(pool_of(&banner, &text(&r["typeName"]))).or_default().push(Pull {
            id: format!("{at}{nth:04}"),
            name: Some(text(&r["charName"])).filter(|n| !n.is_empty()).unwrap_or_else(|| item.clone()),
            item_id: item,
            kind: "오퍼레이터".into(),
            tier: tier(r)?,
            time: if good { shown } else { clock(at, 9) },
            banner,
            free: false,
        });
    }
    Some((pools, names))
}

/// 채널마다 합치고 추가된 개수를 돌려준다.
fn merge(acc: &mut Account, pools: BTreeMap<&'static str, Vec<Pull>>, names: BTreeMap<String, String>) -> usize {
    let mut added = 0;
    for (pool, fresh) in pools {
        let old = acc.pulls.get(pool);
        let joined = old.is_none_or(|l| l.iter().any(|k| fresh.iter().any(|p| p.id == k.id)));
        // 더 옛날 기록을 뒤늦게 넣을 때: 사이가 이어지지 않으면 원래 첫 기록 앞을 빈틈으로 본다
        let first = old.and_then(|l| l.first()).map(|p| (p.seq(), p.id.clone()));
        if let (false, Some((seq, id))) = (joined, first) {
            if fresh.iter().any(|p| p.seq() < seq) {
                acc.gaps.insert(id);
            }
        }
        added += acc.merge(pool, fresh, joined);
    }
    for (id, name) in names {
        acc.banners.entry(id).or_default().name = name;
    }
    added
}

impl Arknights {
    /// Ok(None) 은 로그인이 필요한 상태.
    fn get(&self, ctx: &Ctx, path: &str) -> Result<Option<Value>, String> {
        let mut last = String::new();
        for _ in 0..3 {
            match ctx.web.get(path) {
                Ok(body) => {
                    let v: Value = serde_json::from_str(&body).map_err(|_| "요스타 서버가 알 수 없는 응답을 보냈어요.")?;
                    return match v["code"].as_i64() {
                        Some(0) => Ok(Some(v["data"].clone())),
                        Some(401 | 403 | 100401 | 100403) => Ok(None),
                        c => Err(format!("요스타 서버가 조회를 거절했어요. ({} {})", c.unwrap_or(-1), text(&v["message"]).chars().take(60).collect::<String>())),
                    };
                }
                Err(e) if ctx.web.closed() => return Err(e),
                Err(e) => last = e,
            }
            ctx.http.pause(1500);
        }
        Err(last)
    }

    /// 로그인될 때까지 기다렸다가 명일방주 UID 를 돌려준다.
    fn login(&self, ctx: &Ctx) -> Result<String, Fail> {
        const LIST: &str = "/api/user/game-list";
        let mut data = self.get(ctx, LIST)?;
        if data.is_none() {
            ctx.web.show();
            (ctx.progress)("요스타 로그인을 기다리는 중".into());
            for _ in 0..LOGIN_TRIES {
                ctx.http.pause(2000);
                if ctx.web.closed() {
                    return Err(Fail::Other("로그인 창이 닫혀서 멈췄어요. 다시 누르면 창이 열려요.".into()));
                }
                // 소셜 로그인 화면으로 넘어가 있는 동안에는 조회가 안 되는 게 정상이다
                if let Ok(Some(d)) = ctx.web.get(LIST).and_then(|b| serde_json::from_str::<Value>(&b).map_err(|e| e.to_string()))
                    .map(|v| (v["code"] == 0).then(|| v["data"].clone()))
                {
                    data = Some(d);
                    break;
                }
            }
            ctx.web.hide();
        }
        let Some(data) = data else {
            return Err(Fail::Other("로그인을 기다리다 멈췄어요. 준비되면 다시 눌러 주세요.".into()));
        };
        let uid = data.as_array().into_iter().flatten().find(|g| g["key"] == "ark").map(|g| text(&g["playerInfo"]["uid"])).unwrap_or_default();
        if uid.is_empty() || uid.len() > 20 || !uid.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Fail::Other("이 요스타 계정에서 명일방주 정보를 찾지 못했어요. 게임에 연동한 계정이 맞는지 확인하고, 아니면 설정에서 요스타 로그아웃을 해 주세요.".into()));
        }
        Ok(uid)
    }

    fn rows(&self, ctx: &Ctx) -> Result<Vec<Value>, String> {
        const OUT: &str = "도중에 로그인이 풀렸어요. 다시 눌러 주세요.";
        let types = self.get(ctx, "/api/game/gacha-types?key=ark")?.ok_or(OUT)?;
        let types: Vec<String> = types["types"].as_array().into_iter().flatten().map(text).filter(|t| !t.is_empty()).collect();
        let mut all: Vec<Value> = vec![];
        for t in &types {
            let name: String = t.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
            // 받는 동안 새로 뽑으면 쪽이 밀린다. 전체 개수가 바뀌면 그 종류를 처음부터 다시 받는다.
            let mut got: Vec<Value> = vec![];
            let mut total = None;
            let mut again = 0;
            let mut index = 1;
            loop {
                (ctx.progress)(format!("{} {}개", t.chars().take(20).collect::<String>(), got.len()));
                ctx.http.pause(200);
                let d = self.get(ctx, &format!("/api/game/gachas?key=ark&index={index}&size={PAGE}&type={name}"))?.ok_or(OUT)?;
                let rows = d["rows"].as_array().ok_or("기록의 형식이 바뀌어 읽지 못했어요. 앱 업데이트가 필요해요.")?;
                let count = d["count"].as_u64();
                if total.is_some_and(|c| c != count) {
                    again += 1;
                    if again > 3 {
                        return Err("받는 동안 기록이 계속 바뀌었어요. 잠시 뒤에 다시 눌러 주세요.".into());
                    }
                    (got, total, index) = (vec![], None, 1);
                    continue;
                }
                total = Some(count);
                got.extend(rows.iter().cloned());
                if rows.is_empty() || count.is_some_and(|c| got.len() as u64 >= c) {
                    break;
                }
                index += 1;
                if index > MAX_PAGES {
                    return Err("기록이 너무 길어 멈췄어요.".into());
                }
            }
            if total.flatten().is_some_and(|c| got.len() as u64 != c) {
                return Err("기록을 끝까지 받지 못해 저장하지 않았어요. 다시 눌러 주세요.".into());
            }
            // 종류를 바꿔 물어도 같은 목록을 주는 경우가 있어, 이미 받은 배너는 건너뛴다
            let seen: std::collections::BTreeSet<String> = all.iter().map(|r| text(&r["poolId"]) + "|" + &text(&r["at"])).collect();
            got.retain(|r| !seen.contains(&(text(&r["poolId"]) + "|" + &text(&r["at"]))));
            all.extend(got);
        }
        // 최신순. 같은 시각끼리는 받은 순서를 지킨다.
        all.sort_by_key(|r| std::cmp::Reverse(seconds(&r["at"])));
        Ok(all)
    }
}

impl Provider for Arknights {
    fn game(&self) -> &'static Game {
        &GAME
    }

    fn featured(&self, _: &str, _: &Pull, _: &Ups) -> Option<bool> {
        None
    }

    fn site(&self) -> Option<&'static Site> {
        Some(&SITE)
    }

    fn collect(&self, ctx: &Ctx) -> Result<Done, Fail> {
        (ctx.progress)("요스타 계정 센터에 연결하는 중".into());
        ctx.web.open(&SITE)?;
        let r = self.login(ctx).and_then(|uid| Ok((uid, self.rows(ctx)?)));
        ctx.web.close();
        let (uid, rows) = r?;
        if rows.is_empty() {
            return Err(Fail::Other("요스타에 남아 있는 최근 90일 기록이 없어요.".into()));
        }
        let (pools, names) = convert(&rows).ok_or_else(|| "기록의 형식이 바뀌어 읽지 못했어요. 앱 업데이트가 필요해요.".to_string())?;
        let mut acc = ctx.store.load(GAME.id, &uid)?.unwrap_or_else(|| Account::new(GAME.id, &uid));
        let added = merge(&mut acc, pools, names);
        acc.updated = ctx.now;
        ctx.store.save(&acc)?;
        Ok(Done { uid, added, warning: None })
    }

    fn import_label(&self) -> Option<&'static str> {
        Some("가챠 분석 페이지 백업 불러오기")
    }

    /// 웹 가챠 분석 페이지에서 받은 백업. 요스타가 준 기록이 그대로 들어 있다.
    fn import(&self, store: &Store, uid: &str, raw: &[u8]) -> Result<usize, String> {
        let bad = "가챠 분석 페이지의 백업 파일이 아니에요.";
        let v: Value = serde_json::from_slice(raw).map_err(|_| bad)?;
        let mut rows = v.as_array().or(v["rows"].as_array()).filter(|r| !r.is_empty()).ok_or(bad)?.clone();
        rows.sort_by_key(|r| std::cmp::Reverse(seconds(&r["at"])));
        let (pools, names) = convert(&rows).ok_or("백업 파일에 읽을 수 없는 기록이 있어서 불러오지 않았어요.")?;
        let mut acc = store.load(GAME.id, uid)?.ok_or("먼저 [기록 가져오기]로 계정을 추가해 주세요.")?;
        // 다른 계정의 백업을 섞지 않도록, 같은 기간의 기록이 서로 맞는지 본다
        let ids: std::collections::BTreeSet<&str> = pools.values().flatten().map(|p| p.id.as_str()).collect();
        let (lo, hi) = (rows.last().and_then(|r| seconds(&r["at"])).unwrap_or(0), rows.first().and_then(|r| seconds(&r["at"])).unwrap_or(0));
        let inside: Vec<&Pull> = acc.pulls.values().flatten().filter(|p| p.id.get(..10).and_then(|s| s.parse().ok()).is_some_and(|t: u64| t >= lo && t <= hi)).collect();
        if !inside.is_empty() && !inside.iter().any(|p| ids.contains(p.id.as_str())) {
            return Err("지금 보고 있는 계정과 다른 계정의 백업 같아서 불러오지 않았어요.".into());
        }
        let added = merge(&mut acc, pools, names);
        store.save(&acc)?;
        Ok(added)
    }
}

#[cfg(test)]
#[path = "arknights_test.rs"]
mod tests;
