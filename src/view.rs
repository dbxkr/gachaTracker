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
    let used = acc.iter().flat_map(|a| a.pulls.values().flatten().map(|p| p.item_id.as_str())
        .chain(a.official.values().flat_map(|o| &o.tops).map(|p| p.item_id.as_str()))).collect();
    let items = catalog::items(&data, g.id, &used);
    let items = &items;
    let pools: Vec<Value> = acc.iter().flat_map(|a| g.pools.iter().map(move |pool| {
        let mut v = serde_json::to_value(pool_stats(pool, a, &|x| p.featured(pool.key, x, ups))).unwrap();
        v["featured_rule"] = json!(pool.rule != Rule::Plain);
        v["coin_rule"] = json!(pool.rule == Rule::Featured);
        // 통계 도구가 준 이름은 다른 언어일 수 있어 자료의 이름으로 바꾼다
        for t in v["tops"].as_array_mut().into_iter().flatten().filter(|t| t["old"] == true) {
            if let Some(n) = t["item"].as_str().and_then(|i| items[i]["name"].as_str()) {
                t["name"] = json!(n);
            }
        }
        // 전체 기록 (최신순): [아이템 id, 이름, 등급, 시각]
        v["log"] = a.pulls.get(pool.key).into_iter().flatten().rev()
            .map(|x| json!([x.item_id, x.name, x.tier, x.time]))
            .chain(v["tops"].as_array().into_iter().flatten().filter(|t| t["old"] == true).map(|t| json!([t["item"], t["name"], "top", t["time"]])))
            .collect();
        v
    })).collect();
    json!({
        "logo": catalog::logo(&data, g.id),
        "items": items,
        "id": g.id, "name": g.name, "short": g.short, "glyph": g.glyph, "verb": g.verb, "accent": g.accent, "tiers": g.tiers,
        "steps": g.steps, "folder_hint": g.folder_hint, "logout": p.site().filter(|s| store.root.join(s.dir).is_dir()).map(|s| s.logout), "past": p.past_label(), "import": p.import_label(),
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
