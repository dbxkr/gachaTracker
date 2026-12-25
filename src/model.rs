//! 모든 게임이 공통으로 쓰는 데이터 모양.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// 등급. 게임마다 부르는 이름이 달라서(S/A/B, 6성/5성...) 안에서는 셋으로만 나눈다.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Top,
    Mid,
    Low,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pull {
    /// 숫자 문자열. 클수록 나중에 뽑은 것.
    pub id: String,
    pub item_id: String,
    pub name: String,
    #[serde(default)]
    pub kind: String,
    pub tier: Tier,
    /// 게임 서버 시각 "YYYY-MM-DD HH:MM:SS"
    pub time: String,
    /// 어느 배너에서 뽑았는지. 천장을 배너마다 따로 세는 게임에서만 쓴다. "배너" 또는 "배너#회차"
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub banner: String,
    /// 천장에 들어가지 않는 무료 뽑기
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free: bool,
}

/// 게임사의 통계 도구가 알려준 최고 등급 하나. 조회 기간이 지난 것도 들어 있다.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Past {
    pub item_id: String,
    pub name: String,
    /// 게임 서버 시각 "YYYY-MM-DD HH:MM:SS"
    pub time: String,
    /// 직전 최고 등급 다음부터 센 횟수
    pub count: u32,
}

/// 채널 하나의 통계 도구 자료. 오래된 것부터
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Official {
    /// 계정의 첫 최고 등급부터 빠짐없이 받았는가
    #[serde(default)]
    pub whole: bool,
    pub tops: Vec<Past>,
}

/// 배너 하나의 이름과 확률이 오른 항목(모르면 빈 글자)
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Banner {
    pub name: String,
    #[serde(default)]
    pub up: String,
}

impl Pull {
    pub fn seq(&self) -> u128 {
        self.id.parse().unwrap_or(0)
    }
}

/// 계정 하나의 저장 파일.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Account {
    pub format: u32,
    pub game: String,
    pub uid: String,
    #[serde(default)]
    pub region: String,
    /// 마지막으로 가져온 시각 (유닉스 초)
    #[serde(default)]
    pub updated: u64,
    /// 채널별 기록, 오래된 것부터
    pub pulls: BTreeMap<String, Vec<Pull>>,
    /// 바로 앞 기록이 비어 있을 수 있는 지점의 기록 id
    #[serde(default)]
    pub gaps: BTreeSet<String>,
    /// 픽업/픽뚫 판정을 사용자가 직접 고친 것
    #[serde(default)]
    pub overrides: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub banners: BTreeMap<String, Banner>,
    /// 채널별 통계 도구 자료. 받은 기록과 섞지 않고 따로 둔다.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub official: BTreeMap<String, Official>,
}

impl Account {
    pub fn new(game: &str, uid: &str) -> Self {
        Account { format: 1, game: game.into(), uid: uid.into(), ..Default::default() }
    }

    /// 새로 받은 기록을 합치고 추가된 개수를 돌려준다.
    /// `joined`: 받은 기록이 기존 기록과 이어졌는지. 안 이어졌으면 그 자리를 빈틈으로 표시한다.
    pub fn merge(&mut self, pool: &str, fresh: Vec<Pull>, joined: bool) -> usize {
        let list = self.pulls.entry(pool.into()).or_default();
        let known: BTreeSet<String> = list.iter().map(|p| p.id.clone()).collect();
        let last = list.last().map(|p| p.seq());
        let mut seen = BTreeSet::new();
        let mut add: Vec<Pull> =
            fresh.into_iter().filter(|p| !known.contains(&p.id) && seen.insert(p.id.clone())).collect();
        add.sort_by_key(|p| p.seq());
        if let (Some(last), false) = (last, joined) {
            if let Some(first) = add.iter().find(|p| p.seq() > last) {
                self.gaps.insert(first.id.clone());
            }
        }
        let n = add.len();
        list.extend(add);
        list.sort_by_key(|p| p.seq());
        n
    }
}

/// 채널(배너) 하나의 규칙.
#[derive(Clone, Copy, Debug)]
pub struct Pool {
    pub key: &'static str,
    pub name: &'static str,
    /// 최고 등급 확정 횟수
    pub hard: u32,
    pub rule: Rule,
    /// 배너마다 이 횟수 안에 픽업이 한 번 확정. 없으면 0
    pub spark: u32,
    /// 천장을 배너마다 따로 센다
    pub per_banner: bool,
}

impl Pool {
    pub const fn new(key: &'static str, name: &'static str, hard: u32, rule: Rule) -> Self {
        Pool { key, name, hard, rule, spark: 0, per_banner: false }
    }
    pub const fn spark(mut self, n: u32) -> Self {
        self.spark = n;
        self
    }
    pub const fn per_banner(mut self) -> Self {
        self.per_banner = true;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    /// 픽업 구분 없음
    Plain,
    /// 픽업/픽뚫이 있고, 픽뚫 다음은 픽업 확정
    Featured,
    /// 픽업/픽뚫은 있지만 별도 확정 규칙이 있어 다음 확정 여부는 계산하지 않음
    Special,
}

/// 화면에 필요한 게임 정보.
#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub id: &'static str,
    pub name: &'static str,
    /// 왼쪽 탭에 쓰는 짧은 이름과 글자
    pub short: &'static str,
    pub glyph: &'static str,
    /// 뽑기를 부르는 말 ("변조")
    pub verb: &'static str,
    pub accent: &'static str,
    /// 최고/중간/나머지 등급 이름 ("S급", "5성")
    pub tiers: [&'static str; 3],
    /// 설치 폴더를 고를 때의 안내. 폴더가 필요 없는 게임은 빈 글자
    pub folder_hint: &'static str,
    pub steps: &'static [&'static str],
    pub pools: &'static [Pool],
}
