//! 젠레스 존 제로
use super::hoyo::Hoyo;
use crate::model::*;

static GAME: Game = Game {
    id: "zzz",
    name: "젠레스 존 제로",
    short: "젠레스",
    glyph: "Z",
    verb: "변조",
    accent: "#d9ea3f",
    tiers: ["S", "A", "B"],
    folder_hint: "ZenlessZoneZero_Data 폴더가 들어 있는 게임 폴더",
    steps: &[
        "PC에서 젠레스 존 제로를 실행합니다.",
        "변조 화면의 [변조 기록]을 열고, 목록이 뜰 때까지 기다립니다.",
        "이 앱에서 [기록 가져오기]를 누릅니다.",
    ],
    pools: &[
        Pool { key: "2", name: "독점 채널", hard: 90, rule: Rule::Featured },
        Pool { key: "3", name: "W-엔진 채널", hard: 80, rule: Rule::Featured },
        Pool { key: "102", name: "독점 재개봉", hard: 90, rule: Rule::Special },
        Pool { key: "103", name: "W-엔진의 메아리", hard: 80, rule: Rule::Special },
        Pool { key: "1", name: "일반 채널", hard: 90, rule: Rule::Plain },
        Pool { key: "5", name: "Bangboo 채널", hard: 80, rule: Rule::Plain },
    ],
};

/// 처음부터 상시였던 S급
const STANDARD: &[&str] = &[
    "1021", "1041", "1101", "1141", "1181", "1211", // 네코마타 11호 콜레다 리카온 그레이스 리나
    "14102", "14104", "14110", "14114", "14118", "14121", // 각 전용 W-엔진
];

/// 3.1 버전 커스텀 변조부터 픽뚫 목록에 들어온 S급. 그 전에는 픽업이었으므로 시각으로 가른다.
const STANDARD_SINCE_3_1: &[&str] = &["1071", "1221", "1241", "14107", "14122", "14124"]; // 카이사르 야나기 주연 + 전용
const V3_1: &str = "2026-07-28 18:00:00"; // 가장 이른 서버(미주)의 현지 시각 기준

fn is_standard(p: &Pull) -> bool {
    let id = p.item_id.as_str();
    STANDARD.contains(&id) || (STANDARD_SINCE_3_1.contains(&id) && p.time.as_str() >= V3_1)
}

pub static ZZZ: Hoyo = Hoyo {
    game: &GAME,
    data_dirs: &["ZenlessZoneZero_Data"],
    logs: &[
        "miHoYo/ZenlessZoneZero/Player.log",
        "miHoYo/ZenlessZoneZero/Player-prev.log",
        "miHoYo/绝区零/Player.log",
        "miHoYo/绝区零/Player-prev.log",
    ],
    url_mark: "nap",
    api_global: "https://public-operation-nap-sg.hoyoverse.com/common/gacha_record/api/getGachaLog",
    api_cn: "https://public-operation-nap.mihoyo.com/common/gacha_record/api/getGachaLog",
    type_param: "real_gacha_type",
    top_rank: "4",
    mid_rank: "3",
    is_standard,
};
