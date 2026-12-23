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
    let data = store.root.join("data");
    // 자료 서버의 배너 정보 위에, 게임 서버에서 직접 확인한 것을 덮는다
    let mut ups = catalog::ups(&data, g.id);
    if let Some(a) = &acc {
        ups.extend(a.banners.iter().filter(|x| !x.1.up.is_empty()).map(|(k, b)| (k.clone(), b.up.clone())));
    }
    let ups = &ups;
    let pools: Vec<Value> = acc.iter().flat_map(|a| g.pools.iter().map(move |pool| {
        let mut v = serde_json::to_value(pool_stats(pool, a, &|x| p.featured(pool.key, x, ups))).unwrap();
        v["featured_rule"] = json!(pool.rule != Rule::Plain);
        v["coin_rule"] = json!(pool.rule == Rule::Featured);
        // 전체 기록 (최신순): [아이템 id, 이름, 등급, 시각]
        v["log"] = a.pulls.get(pool.key).into_iter().flatten().rev()
            .map(|x| json!([x.item_id, x.name, x.tier, x.time])).collect();
        v
    })).collect();
    let used = acc.iter().flat_map(|a| a.pulls.values().flatten()).map(|p| p.item_id.as_str()).collect();
    json!({
        "logo": catalog::logo(&data, g.id),
        "items": catalog::items(&data, g.id, &used),
        "id": g.id, "name": g.name, "short": g.short, "glyph": g.glyph, "verb": g.verb, "accent": g.accent, "tiers": g.tiers,
        "steps": g.steps, "folder_hint": g.folder_hint, "logout": p.logout(), "import": p.import_label(),
        "folder": cfg.folders.get(g.id),
        "uids": uids, "labels": uids.iter().map(|u| p.account_label(u)).collect::<Vec<_>>(), "uid": uid, "error": error,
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
