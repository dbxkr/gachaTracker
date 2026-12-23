//! 화면에 보낼 자료 만들기.
use crate::catalog;
use crate::model::Rule;
use crate::providers::{self, Provider};
use crate::stats::pool_stats;
use crate::store::Store;
use serde_json::{json, Value};

fn game(store: &Store, p: &dyn Provider) -> Value {
    let g = p.game();
    let cfg = store.config();
    let uids = store.accounts(g.id);
    let uid = cfg.last_uid.get(g.id).filter(|u| uids.contains(u)).or(uids.first()).cloned();
    let mut error = None;
    let acc = uid.as_ref().and_then(|u| store.load(g.id, u).unwrap_or_else(|e| {
        error = Some(e);
        None
    }));
    let pools: Vec<Value> = acc.iter().flat_map(|a| g.pools.iter().map(move |pool| {
        let mut v = serde_json::to_value(pool_stats(pool, a, &|x| p.is_standard(x))).unwrap();
        v["featured_rule"] = json!(pool.rule != Rule::Plain);
        v["coin_rule"] = json!(pool.rule == Rule::Featured);
        // 전체 기록 (최신순): [아이템 id, 이름, 등급, 시각]
        v["log"] = a.pulls.get(pool.key).into_iter().flatten().rev()
            .map(|x| json!([x.item_id, x.name, x.tier, x.time])).collect();
        v
    })).collect();
    let used = acc.iter().flat_map(|a| a.pulls.values().flatten()).map(|p| p.item_id.as_str()).collect();
    json!({
        "items": catalog::items(&store.root.join("data"), g.id, &used),
        "id": g.id, "name": g.name, "short": g.short, "glyph": g.glyph, "verb": g.verb, "accent": g.accent, "tiers": g.tiers,
        "steps": g.steps, "folder_hint": g.folder_hint,
        "folder": cfg.folders.get(g.id),
        "uids": uids, "uid": uid, "error": error,
        "updated": acc.as_ref().map(|a| a.updated).filter(|t| *t > 0),
        "pools": pools,
    })
}

/// 전체 상태. `only` 를 주면 그 게임만.
pub fn state(store: &Store, only: Option<&str>) -> Value {
    let games: Vec<Value> = providers::all().iter()
        .filter(|p| only.is_none_or(|o| o == p.game().id))
        .map(|p| game(store, *p)).collect();
    json!({ "type": "state", "games": games })
}
