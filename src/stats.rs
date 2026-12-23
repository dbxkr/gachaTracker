//! 저장된 기록으로 천장·픽업 통계를 계산한다. 화면은 이 결과를 그리기만 한다.
use crate::model::*;
use serde::Serialize;
use std::collections::BTreeMap;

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
    /// 천장에 들어가지 않는 무료 뽑기에서 나온 것 (count 는 0)
    pub free: bool,
    pub banner: String,
}

/// 배너마다 한 번 있는 픽업 확정까지의 진행
#[derive(Serialize, Debug, PartialEq)]
pub struct Spark {
    pub banner: String,
    pub count: u32,
    pub at: u32,
    /// 이 배너에서 픽업을 이미 얻어 확정이 끝남
    pub done: bool,
    pub at_least: bool,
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
    /// 마지막으로 뽑은 배너. 배너마다 천장이 다르면 pity 는 이 배너의 것이다
    pub banner: String,
    pub spark: Option<Spark>,
    /// 최신순
    pub tops: Vec<Top>,
}

#[derive(Clone, Copy)]
struct Count {
    pity: u32,
    mid: u32,
    /// 이번 구간의 시작을 정확히 모르는가
    open: bool,
}

#[derive(Clone, Copy, Default)]
struct Up {
    n: u32,
    done: bool,
    open: bool,
}

/// `featured`: 최고 등급이 픽업이었는지. 판정할 자료가 없으면 None
pub fn pool_stats(pool: &Pool, acc: &Account, featured: &dyn Fn(&Pull) -> Option<bool>) -> PoolStats {
    let empty = vec![];
    let pulls = acc.pulls.get(pool.key).unwrap_or(&empty);
    let name = |b: &str| acc.banners.get(b.split('#').next().unwrap_or(b)).map_or(String::new(), |x| x.name.clone());
    // 천장을 함께 쓰는 채널은 빈 글자 하나로 묶인다
    let mut counts: BTreeMap<&str, Count> = BTreeMap::new();
    // 확정까지의 횟수는 회차가 달라도 이어진다
    let mut ups: BTreeMap<&str, Up> = BTreeMap::new();
    // 기록의 맨 앞과 빈틈 바로 뒤에서는 그 전에 몇 번 뽑았는지 모른다
    let mut unknown = true;
    let mut last = ("", "");
    let mut mid = 0usize;
    let mut sure: Option<bool> = None;
    let (mut wins, mut tries) = (0, 0);
    let mut has_gap = false;
    let mut tops: Vec<Top> = vec![];

    for p in pulls {
        if acc.gaps.contains(&p.id) {
            has_gap = true;
            unknown = true;
            sure = None;
            counts.values_mut().for_each(|c| c.open = true);
            ups.values_mut().for_each(|u| u.open = true);
        }
        let group = if pool.per_banner { p.banner.as_str() } else { "" };
        let series = p.banner.split('#').next().unwrap_or("");
        let c = counts.entry(group).or_insert(Count { pity: 0, mid: 0, open: unknown });
        let u = ups.entry(series).or_insert(Up { open: unknown, ..Up::default() });
        unknown = false;
        if !p.free {
            c.pity += 1;
            c.mid += 1;
            u.n += 1;
            last = (group, series);
        }
        match p.tier {
            Tier::Low => {}
            Tier::Mid => {
                mid += 1;
                if !p.free {
                    c.mid = 0;
                }
            }
            Tier::Top => {
                let edited = acc.overrides.get(&p.id).copied();
                let up = if pool.rule == Rule::Plain { None } else { edited.or_else(|| featured(p)) };
                let mut guaranteed = false;
                if pool.rule == Rule::Featured {
                    let up = up == Some(true);
                    guaranteed = sure == Some(true) && up;
                    // 직전 상태를 아는 경우만 반반 승부로 센다. 모르는 첫 건을 세면 비율이 치우친다.
                    if sure == Some(false) {
                        tries += 1;
                        wins += up as u32;
                    }
                    sure = Some(!up);
                } else if let (true, false, Some(up)) = (pool.spark > 0, p.free, up) {
                    // 열 번씩만 뽑는 배너는 확정이 마지막 열 번 묶음 안에서 나온다
                    let from = if pool.per_banner { pool.spark - 9 } else { pool.spark };
                    guaranteed = up && !u.done && !u.open && (from..=pool.spark).contains(&u.n);
                    if !guaranteed {
                        tries += 1;
                        wins += up as u32;
                    }
                    u.done |= up;
                }
                tops.push(Top {
                    id: p.id.clone(),
                    item: p.item_id.clone(),
                    name: p.name.clone(),
                    kind: p.kind.clone(),
                    time: p.time.clone(),
                    count: if p.free { 0 } else { c.pity },
                    at_least: c.open && !p.free,
                    featured: up,
                    guaranteed,
                    edited: edited.is_some(),
                    free: p.free,
                    banner: name(&p.banner),
                });
                if !p.free {
                    c.pity = 0;
                    c.open = false;
                }
            }
        }
    }
    let exact: Vec<u32> = tops.iter().filter(|t| !t.at_least && !t.free).map(|t| t.count).collect();
    let avg = (!exact.is_empty()).then(|| exact.iter().sum::<u32>() as f64 / exact.len() as f64);
    tops.reverse();
    let now = counts.get(last.0).copied().unwrap_or(Count { pity: 0, mid: 0, open: true });
    PoolStats {
        key: pool.key.into(),
        name: pool.name.into(),
        hard: pool.hard,
        total: pulls.len(),
        top: tops.len(),
        mid,
        pity: now.pity,
        pity_at_least: now.open && !pulls.is_empty(),
        mid_pity: now.mid,
        next_sure: if pool.rule == Rule::Featured { sure } else { None },
        avg,
        avg_n: exact.len(),
        wins,
        tries,
        has_gap,
        banner: if pool.per_banner || pool.spark > 0 { name(last.1) } else { String::new() },
        spark: ups.get(last.1).filter(|_| pool.spark > 0 && !last.1.is_empty()).map(|u| Spark {
            banner: name(last.1),
            count: u.n,
            at: pool.spark,
            done: u.done,
            at_least: u.open,
        }),
        tops,
    }
}
