//! 명일방주: 엔드필드
//! 게임이 남긴 웹 캐시에서 기록 화면의 임시 토큰을 찾아, 공식 서버에서 기록을 받아 온다.
//! 토큰은 메모리에서만 쓰고 저장하거나 기록하지 않는다.
use super::*;
use crate::catalog::safe_id;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;

static GAME: Game = Game {
    id: "endfield",
    name: "명일방주: 엔드필드",
    short: "엔드필드",
    glyph: "E",
    verb: "헤드헌팅",
    accent: "#f7e600",
    tiers: ["6성", "5성", "4성"],
    folder_hint: "",
    steps: &[
        "PC에서 엔드필드를 실행합니다.",
        "헤드헌팅 화면에서 헤드헌팅 기록을 열고, 목록이 뜰 때까지 기다립니다.",
        "이 앱에서 [기록 가져오기]를 누릅니다.",
    ],
    pools: &[
        Pool::new("special", "특별 허가 헤드헌팅", 80, Rule::Special).spark(120),
        Pool::new("weapon", "무기고 신청", 40, Rule::Special).spark(80).per_banner(),
        Pool::new("rerun", "재구축 헤드헌팅", 80, Rule::Special).spark(120),
        Pool::new("rerun_weapon", "재구축 신청", 40, Rule::Special).spark(80).per_banner(),
        Pool::new("standard", "기초 헤드헌팅", 80, Rule::Plain),
        Pool::new("beginner", "여정의 시작", 40, Rule::Plain),
        Pool::new("joint", "특수 헤드헌팅", 80, Rule::Plain).per_banner(),
    ],
};

const HOST: &str = "https://ef-webview.gryphline.com";
/// 서버가 이상하게 답해도 끝없이 돌지 않도록. 한 쪽에 5개쯤 온다.
const MAX_PAGES: usize = 5000;

/// 기록 묶음: (이름, 주소와 종류, 들어갈 채널). 무기는 한 목록에 섞여 와서 배너 이름으로 나눈다.
const SOURCES: &[(&str, &str, &[&str])] = &[
    ("특별 허가 헤드헌팅", "char?pool_type=E_CharacterGachaPoolType_Special", &["special"]),
    ("무기고 신청", "weapon?", &["weapon", "rerun_weapon"]),
    ("재구축 헤드헌팅", "char?pool_type=E_CharacterGachaPoolType_Rerun", &["rerun"]),
    ("기초 헤드헌팅", "char?pool_type=E_CharacterGachaPoolType_Standard", &["standard"]),
    ("여정의 시작", "char?pool_type=E_CharacterGachaPoolType_Beginner", &["beginner"]),
    ("특수 헤드헌팅", "char?pool_type=E_CharacterGachaPoolType_Joint", &["joint"]),
];

/// 배너마다 확률이 오른 항목. 지난 배너는 서버가 더는 알려 주지 않아 적어 둔다. (1.7 버전까지)
const UPS: &[(&str, &str)] = &[
    ("special_1_0_1", "chr_0016_laevat"),
    ("special_1_0_2", "chr_0017_yvonne"),
    ("special_1_0_3", "chr_0013_aglina"),
    ("special_1_1_1", "chr_0027_tangtang"),
    ("special_1_1_2", "chr_0028_wulfa"),
    ("special_1_2_1", "chr_0030_zhuangfy"),
    ("special_1_3_1", "chr_0031_mifu"),
    ("special_1_3_2", "chr_0033_camille"),
    ("special_1_4_1", "chr_0032_lizhiyan"),
    ("special_1_4_2", "chr_0035_liino"),
    ("special_1_5_1", "chr_0034_typhoea"),
    ("special_1_6_1", "chr_0036_jsspsi"),
    ("special_1_6_2", "chr_0037_minghe"),
    ("special_1_7_1", "chr_0040_sweetpie"),
    ("rerun_chr_aglina", "chr_0013_aglina"),
    ("rerun_chr_tangtang", "chr_0027_tangtang"),
    ("rerun_chr_wulfa", "chr_0028_wulfa"),
    ("rerun_chr_yvonne", "chr_0017_yvonne"),
    ("rerun_wpn_aglina", "wpn_funnel_0011"),
    ("rerun_wpn_tangtang", "wpn_pistol_0011"),
    ("rerun_wpn_wulfa", "wpn_sword_0022"),
    ("rerun_wpn_yvonne", "wpn_pistol_0010"),
    ("weponbox_1_0_1", "wpn_sword_0006"),
    ("weponbox_1_0_2", "wpn_pistol_0010"),
    ("weponbox_1_0_3", "wpn_funnel_0011"),
    ("weponbox_1_1_1", "wpn_pistol_0011"),
    ("weponbox_1_1_2", "wpn_sword_0022"),
    ("weponbox_1_2_1", "wpn_funnel_0015"),
    ("weponbox_1_2_2", "wpn_sword_0006"),
    ("weponbox_1_2_3", "wpn_funnel_0011"),
    ("weponbox_1_3_1", "wpn_claym_0017"),
    ("weponbox_1_3_2", "wpn_lance_0015"),
    ("weponbox_1_4_1", "wpn_funnel_0016"),
    ("weponbox_1_4_2", "wpn_lance_0014"),
    ("weponbox_1_5_1", "wpn_funnel_0019"),
    ("weaponbox_1_6_1", "wpn_claym_0018"),
    ("weaponbox_1_6_2", "wpn_sword_0025"),
    ("weaponbox_1_7_1", "wpn_lance_0017"),
    ("weaponbox_constant_1", "wpn_claym_0013"),
    ("weaponbox_constant_2", "wpn_funnel_0013"),
    ("weaponbox_constant_3", "wpn_sword_0016"),
    ("weaponbox_constant_4", "wpn_lance_0012"),
    ("weaponbox_constant_5", "wpn_claym_0007"),
];

pub struct Endfield;

/// 조회에 필요한 것. 화면이나 파일로 내보내지 않는다.
#[derive(Clone, PartialEq)]
struct Link {
    token: String,
    /// 주소에 서버가 없으면 None
    server: Option<String>,
}

/// 주소에 그대로 넣어도 되는 배너 이름인가
fn plain(s: &str) -> bool {
    s.len() <= 60 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn series(banner: &str) -> &str {
    banner.split('#').next().unwrap_or(banner)
}

/// 공식 주소에서 토큰과 서버를 꺼낸다. `rest` 는 HOST 바로 뒤부터.
fn parse_link(rest: &str) -> Option<Link> {
    // 이름이 더 이어지는 가짜 주소(….com.evil)를 거른다
    if !rest.starts_with(['/', '?']) {
        return None;
    }
    let url = rest.split(|c: char| c.is_whitespace() || c.is_control() || !c.is_ascii() || "\"'<>\\".contains(c)).next()?;
    if url.starts_with("/page/giftcode") {
        return None;
    }
    let one = |name: &str| {
        url.split(['?', '&', '#']).find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k == name && !v.is_empty()).then(|| v.to_string())
        })
    };
    let token = one("u8_token").or_else(|| one("token"))?;
    // 퍼센트 인코딩된 채로 다시 쓰므로, 주소에 그대로 넣어도 되는 글자만 받는다
    let token = token.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D");
    if token.len() > 2048 || !token.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~%".contains(&b)) {
        return None;
    }
    let server = one("server").or_else(|| one("server_id")).filter(|s| s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit()));
    Some(Link { token, server })
}

/// 웹 캐시(크로미엄 블록 파일)에서 주소가 만들어진 시각. 알 수 없으면 0.
/// 256바이트 칸으로 나뉜 항목의 24번째에 시각, 32번째에 이름 길이, 96번째부터 이름(주소)이 있다.
fn stamp(blob: &[u8], pos: usize) -> u64 {
    const HEAD: usize = 8192;
    let Some(slot) = pos.checked_sub(HEAD).map(|p| p / 256) else { return 0 };
    for back in 0..4.min(slot + 1) {
        let at = HEAD + (slot - back) * 256;
        let Some(b) = blob.get(at..at + 96) else { continue };
        let len = u32::from_le_bytes(b[32..36].try_into().unwrap()) as usize;
        let made = u64::from_le_bytes(b[24..32].try_into().unwrap());
        // 1601년부터 센 마이크로초로 2020~2100년쯤인 것만 시각으로 본다
        if (at + 96..at + 96 + len.min(1000)).contains(&pos) && (13_200_000_000_000_000..15_800_000_000_000_000).contains(&made) {
            return made;
        }
    }
    0
}

/// 토큰이 든 공식 주소를 최신순으로. 같은 것은 한 번만.
fn links(blob: &[u8]) -> Vec<Link> {
    let head = HOST.as_bytes();
    let mut found = vec![];
    let mut i = 0;
    while let Some(n) = blob[i..].windows(head.len()).position(|w| w == head) {
        let pos = i + n;
        i = pos + head.len();
        let rest = &blob[i..blob.len().min(i + 4096)];
        if let Some(l) = parse_link(&String::from_utf8_lossy(rest)) {
            found.push((stamp(blob, pos), pos, l));
        }
    }
    found.sort_by_key(|x| std::cmp::Reverse((x.0, x.1)));
    let mut out: Vec<Link> = vec![];
    for (_, _, l) in found {
        if !out.contains(&l) {
            out.push(l);
        }
    }
    out
}

/// 유닉스 밀리초를 게임 서버 시각으로. 아시아 서버는 UTC+8, 미주·유럽 서버는 UTC-5.
fn local_time(ms: u64, server: &str) -> String {
    let s = (ms / 1000) as i64 + if server == "3" { -5 } else { 8 } * 3600;
    let (days, t) = (s.div_euclid(86400), s.rem_euclid(86400));
    let z = days + 719468;
    let (era, doe) = (z.div_euclid(146097), z.rem_euclid(146097));
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{:02} {:02}:{:02}:{:02}", doy - (153 * mp + 2) / 5 + 1, t / 3600, t / 60 % 60, t % 60)
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

enum Row {
    /// (배너 이름, 기록)
    Pull(String, Pull),
    /// 배너가 준 선물 같은, 뽑기가 아닌 기록
    Skip,
}

fn row(v: &Value, server: &str) -> Option<Row> {
    let kind = text(&v["kind"]);
    if !kind.is_empty() && kind != "draw" {
        return Some(Row::Skip);
    }
    let (ts, seq) = (text(&v["gachaTs"]), text(&v["seqId"]));
    let digits = |s: &str, n: usize| !s.is_empty() && s.len() <= n && s.bytes().all(|b| b.is_ascii_digit());
    let banner = text(&v["poolId"]);
    let weapon = !text(&v["weaponId"]).is_empty();
    let item = text(&v[if weapon { "weaponId" } else { "charId" }]);
    if !digits(&ts, 14) || !digits(&seq, 12) || !safe_id(&item) || banner.is_empty() || banner.len() > 60 || banner.contains('#') {
        return None;
    }
    let tier = match text(&v["rarity"]).as_str() {
        "6" => Tier::Top,
        "5" => Tier::Mid,
        "4" | "3" => Tier::Low,
        _ => return None,
    };
    // 재구축 신청은 40회 천장이 회차마다 새로 시작한다
    let round = text(&v["poolVersion"]);
    let banner = if banner.starts_with("rerun_wpn") && digits(&round, 6) { format!("{banner}#{round}") } else { banner };
    Some(Row::Pull(
        text(&v["poolName"]).chars().take(60).collect(),
        Pull {
            // 뽑은 시각 + 순번: 시간순으로 커지고, 다른 계정의 기록과 겹치지 않는다
            id: format!("{ts}{:0>12}", seq),
            item_id: item,
            name: text(&v[if weapon { "weaponName" } else { "charName" }]),
            kind: if weapon { "무기" } else { "오퍼레이터" }.into(),
            tier,
            time: local_time(ts.parse().ok()?, server),
            banner,
            free: v["isFree"] == true,
        },
    ))
}

/// 채널 하나의 새 기록과, 저장된 기록에 이어졌는지
struct Fresh {
    pools: Vec<(&'static str, Vec<Pull>)>,
    joined: bool,
}

impl Endfield {
    /// Ok(Err) 는 서버가 거절한 것(코드, 메시지).
    fn get(&self, ctx: &Ctx, path: &str) -> Result<Result<Value, (i64, String)>, String> {
        let url = format!("{HOST}{path}");
        let mut wait = 1500;
        for attempt in 0..4 {
            match ctx.http.get(&url) {
                Err(e) if attempt == 3 => return Err(format!("엔드필드 서버에 연결하지 못했어요: {e}")),
                Err(_) => {}
                Ok(body) => {
                    let v: Value = serde_json::from_str(&body).map_err(|_| "엔드필드 서버가 알 수 없는 응답을 보냈어요.")?;
                    return Ok(match v["code"].as_i64() {
                        Some(0) => Ok(v["data"].clone()),
                        c => Err((c.unwrap_or(-1), text(&v["msg"]).chars().take(80).collect())),
                    });
                }
            }
            (ctx.progress)("서버 응답을 기다리는 중".into());
            ctx.http.pause(wait);
            wait *= 2;
        }
        unreachable!()
    }

    fn page(&self, ctx: &Ctx, l: &Link, server: &str, source: &str, seq: &str) -> Result<Result<Value, (i64, String)>, String> {
        let next = if seq.is_empty() { String::new() } else { format!("&seq_id={seq}") };
        self.get(ctx, &format!("/api/record/{source}&lang=ko-kr&server_id={server}&token={}{next}", l.token))
    }

    /// 살아 있는 토큰과 서버를 고른다.
    fn alive(&self, ctx: &Ctx) -> Result<(Link, String), Fail> {
        let open = |m: String| Fail::NeedOpen(m);
        // 요즘 버전은 주소를 웹 캐시에만 남긴다. 로그에는 출시 초기의 지난 주소만 있을 수 있어 나중에 본다.
        let cache = ctx.home.join("AppData/Local/PlatformProcess/Cache");
        let log = ctx.home.join("AppData/LocalLow/Gryphline/Endfield/sdklogs/HGWebview.log");
        let mut locked = false;
        let mut look = |p: PathBuf| match fs::read(p) {
            Ok(b) => links(&b),
            Err(e) => {
                locked |= e.kind() != std::io::ErrorKind::NotFound;
                vec![]
            }
        };
        let mut found: Vec<Link> = ["data_1", "data_2", "data_3"].iter().flat_map(|f| look(cache.join(f)).into_iter().take(6)).collect();
        let in_cache = found.len();
        found.extend(look(log).into_iter().take(3));
        if found.is_empty() {
            return Err(if locked {
                Fail::Other("게임이 남긴 조회 주소를 읽지 못했어요. 게임을 끄고 다시 눌러 주세요.".into())
            } else {
                open("아직 조회 주소가 없어요. 게임에서 헤드헌팅 기록 화면을 한 번 연 뒤 다시 눌러 주세요.".into())
            });
        }
        let counts = format!("(확인한 주소: 캐시 {in_cache}개, 로그 {}개{})", found.len() - in_cache, if locked { ", 못 읽은 파일 있음" } else { "" });
        let mut other = None;
        for l in found {
            // 주소에 서버가 없을 때만 아시아, 미주·유럽 순으로 물어본다
            let servers = l.server.clone().map_or(vec!["2".to_string(), "3".into()], |s| vec![s]);
            for server in servers {
                match self.page(ctx, &l, &server, SOURCES[0].1, "")? {
                    Ok(_) => return Ok((l, server)),
                    Err((40100, _)) => {}
                    Err(e) => other = Some(e),
                }
                ctx.http.pause(300);
            }
        }
        Err(match other {
            Some((c, m)) => Fail::Other(format!("엔드필드 서버가 조회를 거절했어요. ({c} {m})")),
            None => open(format!("조회 주소의 유효 시간이 지났어요. 게임에서 헤드헌팅 기록 화면을 다시 연 뒤 눌러 주세요. {counts}")),
        })
    }

    /// 한 묶음을 최신순으로 끝까지, 또는 아는 기록을 만날 때까지 받는다.
    fn read(&self, ctx: &Ctx, l: &Link, server: &str, n: usize, known: &BTreeSet<&str>, names: &mut BTreeMap<String, String>) -> Result<Fresh, String> {
        let (label, source, pools) = SOURCES[n];
        let mut fresh = Fresh { pools: pools.iter().map(|p| (*p, vec![])).collect(), joined: false };
        let mut seq = String::new();
        let mut got = 0;
        for _ in 0..MAX_PAGES {
            ctx.http.pause(200);
            let data = match self.page(ctx, l, server, source, &seq) {
                Ok(Ok(d)) => d,
                Ok(Err((c, m))) => return Err(format!("{label}에서 멈췄어요. 서버가 조회를 거절했어요. ({c} {m})")),
                Err(m) => return Err(format!("{label}에서 멈췄어요. {m}")),
            };
            let list = data["list"].as_array().cloned().unwrap_or_default();
            for r in &list {
                let Some(r) = row(r, server) else {
                    return Err(format!("{label} 기록의 형식이 바뀌어 읽지 못했어요. 앱 업데이트가 필요해요."));
                };
                let Row::Pull(name, p) = r else { continue };
                fresh.joined |= known.contains(p.id.as_str());
                names.insert(series(&p.banner).into(), name);
                let at = (pools.len() > 1 && p.banner.starts_with("rerun")) as usize;
                fresh.pools[at].1.push(p);
                got += 1;
            }
            (ctx.progress)(format!("{label} {got}개"));
            let next = list.last().map(|r| text(&r["seqId"])).unwrap_or_default();
            if data["hasMore"] != true || next.is_empty() || (fresh.joined && !ctx.full) {
                return Ok(fresh);
            }
            if next == seq || !next.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("{label}의 다음 쪽을 받지 못했어요."));
            }
            seq = next;
        }
        Err(format!("{label} 기록이 너무 길어 멈췄어요."))
    }

    /// 열려 있는 배너의 픽업을 공식 서버에 물어본다. 토큰은 보내지 않는다.
    fn ask_up(&self, ctx: &Ctx, banner: &str, server: &str) -> Option<String> {
        let d = self.get(ctx, &format!("/api/content?lang=ko-kr&pool_id={banner}&server_id={server}")).ok()?.ok()?;
        let p = &d["pool"];
        let name = p["up6_name"].as_str().filter(|n| !n.is_empty())?;
        let id = p["all"].as_array()?.iter().find(|x| x["name"] == name)?["id"].as_str()?;
        safe_id(id).then(|| id.to_string())
    }
}

/// 서버는 계정 번호를 알려 주지 않는다. 그래서 "서버-순번"으로 저장하고, 겹치는 기록으로 같은 계정을 알아본다.
fn uid_for(server: &str, taken: &[String]) -> String {
    let head = match server {
        "2" => "asia".to_string(),
        "3" => "global".into(),
        s => format!("s{s}"),
    };
    (1..).map(|n| format!("{head}-{n}")).find(|u| !taken.contains(u)).unwrap()
}

impl Provider for Endfield {
    fn game(&self) -> &'static Game {
        &GAME
    }

    fn featured(&self, _: &str, p: &Pull, ups: &Ups) -> Option<bool> {
        let b = series(&p.banner);
        let up = ups.get(b).map(String::as_str).or_else(|| UPS.iter().find(|x| x.0 == b).map(|x| x.1))?;
        Some(up == p.item_id)
    }

    fn account_label(&self, uid: &str) -> String {
        let (s, n) = uid.split_once('-').unwrap_or((uid, ""));
        let s = match s {
            "asia" => "아시아 서버",
            "global" => "미주·유럽 서버",
            s => return format!("서버 {} 계정 {n}", s.trim_start_matches('s')),
        };
        format!("{s} 계정 {n}")
    }

    fn collect(&self, ctx: &Ctx) -> Result<Done, Fail> {
        (ctx.progress)("조회 주소를 확인하는 중".into());
        let (link, server) = self.alive(ctx)?;
        let all = ctx.store.accounts(GAME.id);
        let mut saved = vec![];
        for u in &all {
            saved.extend(ctx.store.load(GAME.id, u)?.filter(|a| a.region == server));
        }
        let known: BTreeSet<&str> = saved.iter().flat_map(|a| a.pulls.values().flatten()).map(|p| p.id.as_str()).collect();

        // 어느 계정인지는 다 받아 봐야 알 수 있어, 저장은 마지막에 한다
        let (mut parts, mut names, mut problem) = (vec![], BTreeMap::new(), None);
        for n in 0..SOURCES.len() {
            match self.read(ctx, &link, &server, n, &known, &mut names) {
                Ok(f) => parts.push(f),
                Err(m) => {
                    problem = Some(m);
                    break;
                }
            }
        }
        let ids: BTreeSet<&str> = parts.iter().flat_map(|f| &f.pools).flat_map(|p| &p.1).map(|p| p.id.as_str()).collect();
        if ids.is_empty() {
            return Err(Fail::Other(problem.unwrap_or_else(|| "서버에 남아 있는 기록이 없어요.".into())));
        }
        let same: Vec<usize> = (0..saved.len())
            .filter(|i| saved[*i].pulls.values().flatten().any(|p| ids.contains(p.id.as_str())))
            .collect();
        let mut acc = match same[..] {
            [i] => saved[i].clone(),
            [] if saved.is_empty() || problem.is_none() => {
                let mut a = Account::new(GAME.id, &uid_for(&server, &all));
                a.region = server.clone();
                a
            }
            [] => return Err(Fail::Other(format!("{} 어느 계정의 기록인지 알 수 없어 저장하지 않았어요. 다시 시도해 주세요.", problem.unwrap()))),
            _ => return Err(Fail::Other("받은 기록이 저장된 계정 여러 개와 겹쳐서 저장하지 않았어요.".into())),
        };
        let mut added = 0;
        for f in parts {
            for (pool, pulls) in f.pools {
                if !pulls.is_empty() {
                    added += acc.merge(pool, pulls, f.joined);
                }
            }
        }
        for (id, name) in names {
            acc.banners.entry(id).or_default().name = name;
        }
        if problem.is_none() {
            acc.updated = ctx.now;
        }
        ctx.store.save(&acc)?;

        // 새 배너의 픽업 확인은 덤이라, 실패해도 기록은 이미 저장돼 있다
        let ask: Vec<String> = acc.banners.iter()
            .filter(|(id, b)| b.up.is_empty() && !UPS.iter().any(|x| x.0 == *id) && plain(id) && ["special", "rerun", "weponbox", "weaponbox"].iter().any(|h| id.starts_with(h)))
            .map(|x| x.0.clone()).take(12).collect();
        let mut learned = false;
        for id in ask {
            ctx.http.pause(200);
            if let Some(up) = self.ask_up(ctx, &id, &server) {
                acc.banners.get_mut(&id).unwrap().up = up;
                learned = true;
            }
        }
        if learned {
            ctx.store.save(&acc)?;
        }
        Ok(Done { uid: acc.uid, added, warning: problem })
    }
}

#[cfg(test)]
#[path = "endfield_test.rs"]
mod tests;
