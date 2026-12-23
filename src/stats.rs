//! 저장된 기록으로 천장·픽업 통계를 계산한다. 화면은 이 결과를 그리기만 한다.
use crate::model::*;
use serde::Serialize;

#[derive(Serialize, Debug)]
pub struct Top {
    pub id: String,
    pub item: String,
    pub name: String,
    pub kind: String,
    pub time: String,
    /// 직전 최고 등급 다음부터 센 횟수
    pub count: u32,
    /// 앞쪽 기록이 없어 실제로는 count 이상일 수 있음
    pub at_least: bool,
    pub featured: Option<bool>,
    /// 픽업 확정 상태에서 나온 것
    pub guaranteed: bool,
    pub edited: bool,
}

#[derive(Serialize, Debug)]
pub struct PoolStats {
    pub key: String,
    pub name: String,
    pub hard: u32,
    pub total: usize,
    pub top: usize,
    pub mid: usize,
    pub pity: u32,
    pub pity_at_least: bool,
    pub mid_pity: u32,
    /// 다음 최고 등급이 픽업 확정인지. 알 수 없으면 None
    pub next_sure: Option<bool>,
    pub avg: Option<f64>,
    pub avg_n: usize,
    pub wins: u32,
    pub tries: u32,
    pub has_gap: bool,
    /// 최신순
    pub tops: Vec<Top>,
}

pub fn pool_stats(pool: &Pool, acc: &Account, is_standard: &dyn Fn(&Pull) -> bool) -> PoolStats {
    let empty = vec![];
    let pulls = acc.pulls.get(pool.key).unwrap_or(&empty);
    let (mut pity, mut mid_pity, mut mid) = (0u32, 0u32, 0usize);
    let mut open = true; // 이번 구간의 시작을 정확히 모르는가
    let mut sure: Option<bool> = None;
    let (mut wins, mut tries) = (0, 0);
    let mut has_gap = false;
    let mut tops: Vec<Top> = vec![];

    for p in pulls {
        if acc.gaps.contains(&p.id) {
            has_gap = true;
            open = true;
            sure = None;
        }
        pity += 1;
        mid_pity += 1;
        match p.tier {
            Tier::Low => {}
            Tier::Mid => {
                mid += 1;
                mid_pity = 0;
            }
            Tier::Top => {
                let edited = acc.overrides.get(&p.id).copied();
                let featured = (pool.rule != Rule::Plain).then(|| edited.unwrap_or_else(|| !is_standard(p)));
                let mut guaranteed = false;
                if pool.rule == Rule::Featured {
                    let up = featured == Some(true);
                    guaranteed = sure == Some(true) && up;
                    // 직전 상태를 아는 경우만 반반 승부로 센다. 모르는 첫 건을 세면 비율이 치우친다.
                    if sure == Some(false) {
                        tries += 1;
                        wins += up as u32;
                    }
                    sure = Some(!up);
                }
                tops.push(Top {
                    id: p.id.clone(),
                    item: p.item_id.clone(),
                    name: p.name.clone(),
                    kind: p.kind.clone(),
                    time: p.time.clone(),
                    count: pity,
                    at_least: open,
                    featured,
                    guaranteed,
                    edited: edited.is_some(),
                });
                pity = 0;
                open = false;
            }
        }
    }
    let exact: Vec<u32> = tops.iter().filter(|t| !t.at_least).map(|t| t.count).collect();
    let avg = (!exact.is_empty()).then(|| exact.iter().sum::<u32>() as f64 / exact.len() as f64);
    tops.reverse();
    PoolStats {
        key: pool.key.into(),
        name: pool.name.into(),
        hard: pool.hard,
        total: pulls.len(),
        top: tops.len(),
        mid,
        pity,
        pity_at_least: open && !pulls.is_empty(),
        mid_pity,
        next_sure: if pool.rule == Rule::Featured { sure } else { None },
        avg,
        avg_n: exact.len(),
        wins,
        tries,
        has_gap,
        tops,
    }
}
