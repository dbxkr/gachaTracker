//! 붕괴: 스타레일
use super::hoyo::Hoyo;
use crate::model::*;

static GAME: Game = Game {
    id: "hsr",
    name: "붕괴: 스타레일",
    short: "스타레일",
    glyph: "★",
    verb: "워프",
    accent: "#e3c27a",
    tiers: ["5성", "4성", "3성"],
    folder_hint: "StarRail_Data 폴더가 들어 있는 게임 폴더",
    steps: &[
        "PC에서 붕괴: 스타레일을 실행합니다.",
        "워프 화면에서 워프 기록을 열고, 목록이 뜰 때까지 기다립니다.",
        "이 앱에서 [기록 가져오기]를 누릅니다.",
    ],
    pools: &[
        Pool::new("11", "캐릭터 이벤트 워프", 90, Rule::Featured),
        Pool::new("12", "광추 이벤트 워프", 80, Rule::Featured),
        Pool::new("1", "뭇별의 워프", 90, Rule::Plain),
        Pool::new("2", "초행길 워프", 50, Rule::Plain),
        Pool::new("21", "캐릭터 콜라보 워프", 90, Rule::Featured),
        Pool::new("22", "광추 콜라보 워프", 80, Rule::Featured),
    ],
};

/// 처음부터 상시였던 5성
const STANDARD: &[&str] = &[
    "1003", "1004", "1101", "1104", "1107", "1209", "1211", // 히메코 웰트 브로냐 게파드 클라라 연경 백로
    "23000", "23002", "23003", "23004", "23005", "23012", "23013", // 상시 광추
];

/// 픽뚫 목록이 늘어난 시점. 그 전에는 픽업이었으므로 시각으로 가른다. (가장 이른 서버의 현지 시각 기준)
const ADDED: &[(&str, &str)] = &[
    ("1102", "2025-04-08 18:00:00"), // 3.2 제레
    ("1205", "2025-04-08 18:00:00"), // 3.2 블레이드
    ("1208", "2025-04-08 18:00:00"), // 3.2 부현
    ("1006", "2026-04-21 18:00:00"), // 4.2 은랑
    ("1221", "2026-04-21 18:00:00"), // 4.2 운리
    ("1302", "2026-04-21 18:00:00"), // 4.2 아젠티
];
/// 블레이드 복각 기간. 이때 캐릭터 이벤트 워프에서 나온 블레이드는 픽업이다.
const BLADE_RERUN: (&str, &str) = ("2025-07-23 12:00:00", "2025-08-12 15:00:00");

fn is_standard(p: &Pull, pool: &str) -> bool {
    let (id, t) = (p.item_id.as_str(), p.time.as_str());
    if id == "1205" && pool == "11" && t >= BLADE_RERUN.0 && t < BLADE_RERUN.1 {
        return false;
    }
    STANDARD.contains(&id) || ADDED.iter().any(|(x, since)| *x == id && t >= *since)
}

pub static HSR: Hoyo = Hoyo {
    game: &GAME,
    data_dirs: &["StarRail_Data"],
    logs: &[
        "Cognosphere/Star Rail/Player.log",
        "Cognosphere/Star Rail/Player-prev.log",
        "miHoYo/崩坏：星穹铁道/Player.log",
        "miHoYo/崩坏：星穹铁道/Player-prev.log",
    ],
    url_mark: "hkrpg",
    api_global: "https://public-operation-hkrpg-sg.hoyoverse.com/common/hkrpg_gacha_record/api/getGachaLog",
    api_cn: "https://public-operation-hkrpg.mihoyo.com/common/hkrpg_gacha_record/api/getGachaLog",
    type_param: "gacha_type",
    alt_api: |pool| matches!(pool, "21" | "22").then_some("getLdGachaLog"),
    top_rank: "5",
    mid_rank: "4",
    is_standard,
    lab: None,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{Provider, Ups};
    #[test]
    fn off_banner_list_follows_versions() {
        let up = |id: &str, t: &str, pool: &str| {
            let p = Pull { id: "1".into(), item_id: id.into(), name: String::new(), kind: String::new(), tier: Tier::Top, time: t.into(), banner: String::new(), free: false };
            HSR.featured(pool, &p, &Ups::new()).unwrap()
        };
        assert!(!up("1003", "2023-05-01 00:00:00", "11") && !up("23005", "2026-01-01 00:00:00", "12") && up("1005", "2026-05-01 00:00:00", "11"));
        assert!(up("1102", "2023-05-01 00:00:00", "11") && !up("1102", "2025-05-01 00:00:00", "11"));
        assert!(up("1205", "2025-08-01 00:00:00", "11") && !up("1205", "2025-08-01 00:00:00", "21") && !up("1205", "2025-09-01 00:00:00", "11"));
        assert!(up("1006", "2026-04-01 00:00:00", "11") && !up("1006", "2026-05-01 00:00:00", "11"));
    }
}
