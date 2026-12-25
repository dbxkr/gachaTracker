//! 호요버스 게임 공통 수집기.
//! 게임 안 기록 화면이 남긴 웹 캐시에서 조회 주소를 찾아, 같은 주소로 기록을 받아 온다.
//! 임시 키(authkey)는 메모리에서만 쓰고 저장하거나 기록하지 않는다.
use super::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub struct Hoyo {
    pub game: &'static Game,
    pub data_dirs: &'static [&'static str],
    /// AppData/LocalLow 아래의 게임 로그
    pub logs: &'static [&'static str],
    /// 다른 게임 주소와 구분하는 글자
    pub url_mark: &'static str,
    pub api_global: &'static str,
    pub api_cn: &'static str,
    pub type_param: &'static str,
    /// 다른 주소로 물어야 하는 채널: getGachaLog 대신 쓸 이름
    pub alt_api: fn(&str) -> Option<&'static str>,
    pub top_rank: &'static str,
    pub mid_rank: &'static str,
    pub is_standard: fn(&Pull, &str) -> bool,
    /// 호요랩 통계 도구
    pub lab: Option<&'static hoyolab::Lab>,
}

const PAGE: usize = 20;
/// 서버가 이상하게 답해도 끝없이 돌지 않도록
const MAX_PAGES: usize = 2000;

/// 조회 주소에서 뽑아낸 것. 화면이나 파일로 내보내지 않는다.
struct Link {
    base: &'static str,
    query: String,
    key: String,
    stamp: u64,
    pos: usize,
}

/// 로그 글에서 "C:/.../XXX_Data" 를 뒤에서부터 찾는다.
fn data_dirs_in_log(text: &str, names: &[&str]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for line in text.lines().rev() {
        for n in names {
            let Some(at) = line.find(n) else { continue };
            let head = &line[..at];
            let Some(colon) = head.rfind(":/").or_else(|| head.rfind(":\\")) else { continue };
            let Some(drive) = head[..colon].chars().last().filter(|c| c.is_ascii_alphabetic()) else { continue };
            let p = PathBuf::from(format!("{drive}{}{n}", &head[colon..]).replace('\\', "/"));
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// 캐시 바이트에서 조회 주소로 보이는 것을 모두 꺼낸다. 주소는 출력 가능한 ASCII 로 이어져 있다.
fn urls_in(blob: &[u8]) -> Vec<(usize, &str)> {
    const HEAD: &[u8] = b"https://";
    let mut out = vec![];
    let mut i = 0;
    while i + HEAD.len() <= blob.len() {
        if &blob[i..i + HEAD.len()] != HEAD {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < blob.len() && (0x21..=0x7e).contains(&blob[end]) && end - i < 8192 {
            // 다음 주소가 바로 붙어 있으면 거기서 끊는다
            if end > i && blob[end..].starts_with(HEAD) {
                break;
            }
            end += 1;
        }
        if let Ok(s) = std::str::from_utf8(&blob[i..end]) {
            if s.contains("authkey=") {
                out.push((i, s));
            }
        }
        i = end.max(i + 1);
    }
    out
}

fn encode(s: &str) -> String {
    // 이미 %로 인코딩된 값은 그대로 두고, 안 된 글자만 바꾼다
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'%' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

impl Hoyo {
    fn parse_link(&self, pos: usize, url: &str) -> Option<Link> {
        let rest = url.strip_prefix("https://")?;
        let host_end = rest.find(['/', '?'])?;
        let (host, tail) = rest.split_at(host_end);
        // 정해 둔 호요버스 주소가 아니면 무시한다
        let base = if host == "hoyoverse.com" || host.ends_with(".hoyoverse.com") {
            self.api_global
        } else if host == "mihoyo.com" || host.ends_with(".mihoyo.com") {
            self.api_cn
        } else {
            return None;
        };
        let (path, query) = tail.split_once('?')?;
        let query = query.split('#').next()?;
        if !host.contains(self.url_mark) && !path.contains(&format!("/{}/", self.url_mark)) {
            return None;
        }
        let drop = [self.type_param, "page", "size", "end_id", "begin_id", "lang"];
        let (mut kept, mut key, mut stamp) = (vec![], String::new(), 0);
        for kv in query.split('&') {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            if k.is_empty() || drop.contains(&k) || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                continue;
            }
            if k == "authkey" {
                key = encode(v);
            }
            if k == "timestamp" {
                stamp = v.parse().unwrap_or(0);
            }
            kept.push(format!("{k}={}", encode(v)));
        }
        if key.is_empty() {
            return None;
        }
        Some(Link { base, query: kept.join("&"), key, stamp, pos })
    }

    /// 최신 것부터, 같은 키는 한 번만.
    fn links(&self, blob: &[u8]) -> Vec<Link> {
        let mut v: Vec<Link> = urls_in(blob).into_iter().filter_map(|(p, u)| self.parse_link(p, u)).collect();
        v.sort_by(|a, b| (b.stamp, b.pos).cmp(&(a.stamp, a.pos)));
        let mut seen = std::collections::HashSet::new();
        v.retain(|l| seen.insert(l.key.clone()));
        v
    }

    fn data_dir(&self, ctx: &Ctx) -> Result<PathBuf, Fail> {
        if let Some(f) = &ctx.folder {
            // 어느 깊이의 폴더를 골라도 받아 준다
            let mut tries = vec![f.clone()];
            tries.extend(f.parent().map(Path::to_path_buf));
            for sub in fs::read_dir(f).into_iter().flatten().flatten() {
                tries.push(sub.path());
            }
            for t in tries {
                if t.file_name().and_then(|n| n.to_str()).is_some_and(|n| self.data_dirs.contains(&n)) {
                    return Ok(t);
                }
                if let Some(d) = self.data_dirs.iter().map(|n| t.join(n)).find(|d| d.is_dir()) {
                    return Ok(d);
                }
            }
            return Err(Fail::NoGame("고른 폴더에 게임이 없어요. 게임이 설치된 폴더를 다시 골라 주세요.".into()));
        }
        for log in self.logs {
            let Ok(b) = fs::read(ctx.home.join("AppData/LocalLow").join(log)) else { continue };
            let text = String::from_utf8_lossy(&b);
            if let Some(d) = data_dirs_in_log(&text, self.data_dirs).into_iter().find(|d| d.is_dir()) {
                return Ok(d);
            }
        }
        Err(Fail::NoGame("설치된 게임을 자동으로 찾지 못했어요. 게임 폴더를 직접 골라 주세요.".into()))
    }

    /// 최근에 바뀐 캐시부터.
    fn caches(&self, data: &Path) -> Vec<PathBuf> {
        let web = data.join("webCaches");
        let mut dirs = vec![web.clone()];
        dirs.extend(fs::read_dir(&web).into_iter().flatten().flatten().map(|e| e.path()));
        let mut v: Vec<(SystemTime, PathBuf)> = dirs
            .into_iter()
            .map(|d| d.join("Cache/Cache_Data/data_2"))
            .filter_map(|p| Some((fs::metadata(&p).ok()?.modified().ok()?, p)))
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0));
        v.into_iter().map(|x| x.1).collect()
    }

    /// 한 쪽 조회. Ok(Err) 는 서버가 거절한 것(코드, 메시지).
    fn page(&self, ctx: &Ctx, l: &Link, pool: &str, page: usize, end: &str) -> Result<Result<Value, (i64, String)>, Fail> {
        let base = match (self.alt_api)(pool) {
            Some(name) => l.base.replace("getGachaLog", name),
            None => l.base.into(),
        };
        let url = format!("{base}?{}&lang=ko-kr&{}={pool}&page={page}&size={PAGE}&end_id={end}", l.query, self.type_param);
        let mut wait = 2000;
        for attempt in 0..5 {
            let last = attempt == 4;
            match ctx.http.get(&url) {
                Err(e) if last => return Err(Fail::Other(format!("호요버스 서버에 연결하지 못했어요: {e}"))),
                Err(_) => {}
                Ok(body) => {
                    let v: Value = serde_json::from_str(&body)
                        .map_err(|_| Fail::Other("호요버스 서버가 알 수 없는 응답을 보냈어요.".into()))?;
                    match v["retcode"].as_i64() {
                        Some(0) => return Ok(Ok(v["data"].clone())),
                        // 너무 자주 요청함: 쉬었다가 다시
                        Some(-110) if !last => {}
                        code => {
                            return Ok(Err((code.unwrap_or(-1), v["message"].as_str().unwrap_or("").chars().take(80).collect())))
                        }
                    }
                }
            }
            (ctx.progress)("서버 응답을 기다리는 중".into());
            ctx.http.pause(wait);
            wait *= 2;
        }
        unreachable!()
    }

    fn pull(&self, v: &Value) -> Option<(String, Pull)> {
        let s = |k: &str| match &v[k] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        let id = s("id");
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let rank = s("rank_type");
        let tier = if rank == self.top_rank {
            Tier::Top
        } else if rank == self.mid_rank {
            Tier::Mid
        } else {
            Tier::Low
        };
        Some((s("uid"), Pull { id, item_id: s("item_id"), name: s("name"), kind: s("item_type"), tier, time: s("time"), banner: String::new(), free: false }))
    }

    /// 살아 있는 주소를 고른다. 캐시에는 지난번 주소도 섞여 있다.
    fn alive(&self, ctx: &Ctx, data: &Path) -> Result<Link, Fail> {
        let mut found = false;
        let mut other = None;
        for cache in self.caches(data).iter().take(3) {
            let blob = fs::read(cache).map_err(|_| {
                Fail::Other("게임 캐시를 읽지 못했어요. 게임을 끄고 다시 눌러 주세요.".into())
            })?;
            for l in self.links(&blob).into_iter().take(5) {
                found = true;
                match self.page(ctx, &l, self.game.pools[0].key, 1, "0")? {
                    Ok(_) => return Ok(l),
                    Err((-100 | -101, _)) => {}
                    // 같은 만료를 -1 로 답할 때도 있다
                    Err((_, m)) if m.to_ascii_lowercase().replace(' ', "").contains("authkeytimeout") => {}
                    Err((c, m)) => other = Some((c, m)),
                }
                ctx.http.pause(300);
            }
        }
        Err(match other {
            Some((c, m)) => Fail::Other(format!("호요버스 서버가 조회를 거절했어요. ({c} {m})")),
            None if found => Fail::NeedOpen("조회 주소의 유효 시간이 지났어요. 게임에서 기록 화면을 다시 연 뒤 눌러 주세요.".into()),
            None => Fail::NeedOpen("아직 조회 주소가 없어요. 게임에서 기록 화면을 한 번 연 뒤 다시 눌러 주세요.".into()),
        })
    }
}

impl Provider for Hoyo {
    fn game(&self) -> &'static Game {
        self.game
    }

    fn featured(&self, pool: &str, p: &Pull, _: &Ups) -> Option<bool> {
        Some(!(self.is_standard)(p, pool))
    }

    fn site(&self) -> Option<&'static Site> {
        self.lab.map(|l| l.site)
    }

    fn past_label(&self) -> Option<&'static str> {
        self.lab.map(|_| "호요랩에서 옛 기록 채우기")
    }

    fn past(&self, ctx: &Ctx, uid: &str) -> Result<String, String> {
        self.lab.ok_or("이 게임은 옛 기록 채우기를 지원하지 않아요.")?.fill(ctx, self.game, uid)
    }

    fn collect(&self, ctx: &Ctx) -> Result<Done, Fail> {
        (ctx.progress)("게임 폴더를 찾는 중".into());
        let data = self.data_dir(ctx)?;
        (ctx.progress)("조회 주소를 확인하는 중".into());
        let link = self.alive(ctx, &data)?;

        let mut acc: Option<Account> = None;
        let mut added = 0;
        let mut problem = None;
        'pools: for pool in self.game.pools {
            let mut fresh: Vec<Pull> = vec![];
            let mut joined = false;
            let mut end = "0".to_string();
            for page in 1.. {
                (ctx.progress)(format!("{} {}쪽", pool.name, page));
                ctx.http.pause(350);
                let data = match self.page(ctx, &link, pool.key, page, &end) {
                    Ok(Ok(d)) => d,
                    // 이 채널은 저장하지 않는다. 반만 저장하면 다음번에 이어졌다고 착각해 빈틈이 생긴다.
                    Ok(Err((c, m))) => {
                        problem = Some(format!("{}에서 멈췄어요. 서버가 조회를 거절했어요. ({c} {m})", pool.name));
                        break 'pools;
                    }
                    Err(Fail::Other(m)) => {
                        problem = Some(format!("{}에서 멈췄어요. {m}", pool.name));
                        break 'pools;
                    }
                    Err(e) => return Err(e),
                };
                let raw = data["list"].as_array().cloned().unwrap_or_default();
                if raw.is_empty() {
                    break;
                }
                for r in &raw {
                    let Some((uid, p)) = self.pull(r) else {
                        problem = Some(format!("{} 기록의 형식이 바뀌어 읽지 못했어요. 앱 업데이트가 필요해요.", pool.name));
                        break 'pools;
                    };
                    let a = match &mut acc {
                        Some(a) => a,
                        None => {
                            let mut a = ctx.store.load(self.game.id, &uid)?.unwrap_or_else(|| Account::new(self.game.id, &uid));
                            if let Some(r) = data["region"].as_str() {
                                a.region = r.into();
                            }
                            acc.insert(a)
                        }
                    };
                    if a.uid != uid {
                        return Err(Fail::Other("한 번에 여러 계정의 기록이 섞여 와서 저장하지 않았어요. 다시 시도해 주세요.".into()));
                    }
                    joined |= a.pulls.get(pool.key).is_some_and(|l| l.iter().any(|k| k.id == p.id));
                    fresh.push(p);
                }
                let next = fresh.last().unwrap().id.clone();
                if (joined && !ctx.full) || next == end {
                    break;
                }
                if page >= MAX_PAGES {
                    problem = Some(format!("{} 기록이 너무 길어 멈췄어요.", pool.name));
                    break 'pools;
                }
                end = next;
            }
            if let (Some(a), false) = (&mut acc, fresh.is_empty()) {
                added += a.merge(pool.key, fresh, joined);
                ctx.store.save(a)?;
            }
        }
        let Some(mut a) = acc else {
            return Err(Fail::Other(problem.unwrap_or_else(|| "서버에 남아 있는 기록이 없어요.".into())));
        };
        if problem.is_none() {
            a.updated = ctx.now;
        }
        ctx.store.save(&a)?;
        Ok(Done { uid: a.uid, added, warning: problem })
    }
}

#[cfg(test)]
#[path = "hoyo_test.rs"]
mod tests;
