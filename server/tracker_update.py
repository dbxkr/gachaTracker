#!/usr/bin/env python3
"""GachaTracker 캐릭터 DB 갱신기 (Python 3.6 이상, 추가 설치 없음)

한국어 이름과 이미지 주소 목록을 받아, 새로 생기거나 바뀐 것만 내려받고
nginx 가 그대로 내보낼 폴더를 만든다.

    python3 tracker_update.py --out 폴더            실제 갱신
    python3 tracker_update.py --out 폴더 --dry-run  바뀔 내용만 보기
    python3 tracker_update.py --out 폴더 --refresh  이미지도 전부 다시 받기

서명 키는 스크립트 옆 signing.key 에 처음 한 번 만들어진다. 웹 폴더에 두지 말 것.
지우면 새 키가 생기고, 이미 배포한 exe 는 새 자료를 거부한다.

결과: version.json (파일별 sha256 + 서명), 게임.json, img/게임/ID.png, img/게임/art/ID.png
게임: zzz(젠레스 존 제로), hsr(붕괴: 스타레일), endfield(명일방주: 엔드필드),
      arknights(명일방주)
한 게임의 목록이 이상하면 그 게임만 건너뛰고 기존 파일을 그대로 둔다.
끝난 상태 코드: 0 정상, 1 일부 이미지 실패(다음 실행 때 다시 시도), 2 목록을 못 쓴 게임이 있음
"""
import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

MAX_LIST, MAX_IMAGE = 5 * 1024 * 1024, 8 * 1024 * 1024
HOYO = "https://act-webstatic.hoyoverse.com/"  # 호요버스 CDN

ZZZ_LIST = "https://starward-static.scighost.com/game-assets/zzz/gacha/ZZZGachaInfo.nap_global.ko-kr.json"
ZZZ_ART = HOYO + "game_record/zzzv2/role_vertical_painting/role_vertical_painting_%s.png"

HSR_LIST = "https://sg-public-api.hoyolab.com/event/rpgcalc/%s/list?game=hkrpg&lang=ko-kr&tab_from=TabAll&page=%d&size=100"
HSR_ART = "https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/image/character_preview/%s.png"

EF_REPO = "https://raw.githubusercontent.com/baguspangestu/headhunt/main/"
EF_ELEMENT = {"physical": 1, "natural": 2, "cryst": 3, "pulse": 4, "fire": 5}
EF_WEAPON = {"sword": 1, "claymores": 2, "lance": 3, "pistol": 4, "wand": 5}


AK_LIST = "https://raw.githubusercontent.com/ArknightsAssets/ArknightsGamedata/master/kr/gamedata/excel/character_table.json"
AK_IMG = "https://raw.githubusercontent.com/yuanyan3060/ArknightsGameResource/main/"
AK_CLASS = {"PIONEER": 1, "WARRIOR": 2, "TANK": 3, "SNIPER": 4, "CASTER": 5, "MEDIC": 6, "SUPPORT": 7, "SPECIAL": 8}


# 화면 위쪽에 넣는 게임 로고. 앞의 주소부터 시도한다.
# 스크립트 옆 logos/게임.png 가 있으면 그 파일을 대신 쓴다.
COMMONS = "https://upload.wikimedia.org/wikipedia/commons/thumb/"
LOGOS = {
    "zzz": ["https://fastcdn.hoyoverse.com/static-resource-v2/2026/04/09/6984626f5bed2cca82260323b1bb9297_7989838672192431088.png"],
    "hsr": ["https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/icon/logo/kr.png"],
    "endfield": [COMMONS + "d/de/Arknights_Endfield_logo.svg/%dpx-Arknights_Endfield_logo.svg.png" % n for n in (960, 500)],
    "arknights": [COMMONS + "5/50/Arknights_English_Release_Logo.svg/%dpx-Arknights_English_Release_Logo.svg.png" % n for n in (960, 500)],
}


class Missing(Exception):
    """서버에 파일이 없음 (404)"""


def fetch(url, limit):
    host = urllib.parse.urlsplit(url).hostname
    req = urllib.request.Request(url, headers={"User-Agent": "GachaTracker-updater/0.4 (https://github.com/dbxkr/gachaTracker)"})
    for left in (2, 1, 0):
        try:
            with urllib.request.urlopen(req, timeout=20) as r:
                end = urllib.parse.urlsplit(r.geturl())
                if end.scheme != "https" or end.hostname != host:
                    raise ValueError("다른 주소로 넘어감")
                data = r.read(limit + 1)
            if len(data) > limit:
                raise ValueError("파일이 너무 큼")
            return data
        except urllib.error.HTTPError as e:
            if e.code == 404:
                raise Missing()
            if not left:
                raise
        except OSError:
            if not left:
                raise
        time.sleep(3)


def num(v):
    try:
        v = int(v)
    except (TypeError, ValueError):
        return 0
    return v if 0 <= v < 100000 else 0


def fetch_json(url):
    return json.loads(fetch(url, MAX_LIST).decode("utf-8"))


# 게임마다 목록을 받아 (항목, 덧붙일 자료) 로 돌려준다.
# 항목: {id: name, rank, kind(agent 캐릭터 / engine 장비 / 그 밖), el 속성, job 장비 종류, icon 주소, art 주소}

def zzz():
    doc = fetch_json(ZZZ_LIST)
    if doc.get("retcode") != 0 or doc["data"].get("lang") != "ko-kr":
        raise ValueError("한국어 목록이 아님")
    out = {}
    for x in doc["data"]["list"]:
        i = x["id"]
        if type(i) is not int:
            raise ValueError("이상한 id: %r" % (i,))
        kind = "agent" if 1000 <= i < 2000 else "engine" if 12000 <= i < 15000 else "bangboo" if 50000 <= i < 60000 else "other"
        out[str(i)] = {"name": x["name"], "rank": {4: "S", 3: "A", 2: "B"}.get(x.get("rarity"), "?"), "kind": kind,
                       "el": num(x.get("element_type")), "job": num(x.get("profession")),
                       "icon": x.get("icon") or "", "art": ZZZ_ART % i if kind == "agent" else ""}
    return out, {}


def hsr():
    out = {}
    for what, kind, icon in (("avatar", "agent", "icon_url"), ("equipment", "engine", "item_url")):
        for page in range(1, 11):
            doc = fetch_json(HSR_LIST % (what, page))
            if doc.get("retcode") != 0:
                raise ValueError("%s 목록 오류 %r" % (what, doc.get("retcode")))
            rows = doc["data"]["list"]
            for x in rows:
                i = str(x["item_id"])
                out[i] = {"name": x["item_name"], "rank": str(num(x.get("rarity"))), "kind": kind,
                          "el": num(x.get("damage_type")), "job": num(x.get("avatar_base_type")),
                          "icon": x.get(icon) or "", "art": HSR_ART % i if kind == "agent" else ""}
            if len(rows) < 100:
                break
    return out, {}


def endfield():
    get = lambda name: fetch_json(EF_REPO + "src/data/%s/ko.json" % name)
    pic = lambda h: EF_REPO + "public/assets/%s.png" % h if h else ""
    tail = lambda x, k: str(x.get(k) or "").rsplit("_", 1)[-1]
    small = get("tracker/catalogs")
    out = {}
    for x in get("operators"):
        i = x["id"]
        out[i] = {"name": x["name"], "rank": tail(x, "rarityId"), "kind": "agent", "el": EF_ELEMENT.get(tail(x, "elementId"), 0),
                  "job": 0, "icon": pic((small.get(i) or {}).get("icon") or x.get("avatar")), "art": pic(x.get("avatar"))}
    for x in get("weapons"):
        out[x["id"]] = {"name": x["name"], "rank": tail(x, "rarityId"), "kind": "engine", "el": 0,
                        "job": EF_WEAPON.get(tail(x, "HeadhuntTypeId"), 0), "icon": pic(x.get("icon")), "art": ""}
    # 배너마다 확률이 오른 항목. 지난 배너는 게임 서버가 더는 알려 주지 않는다.
    ups = {k: v["rateup"] for k, v in get("tracker/banners").items() if v.get("rateup")}
    for k, v in ups.items():
        if not re.match(r"[a-z0-9_]{1,40}$", k) or v not in out:
            raise ValueError("이상한 배너: %r" % (k,))
    return out, {"pools": ups}


def arknights():
    # 원본이 20MB 라 읽으면서 필요한 칸만 남긴다. 작은 서버에서도 메모리를 적게 쓴다.
    keep = {"name", "rarity", "profession", "isNotObtainable"}
    doc = json.loads(fetch(AK_LIST, 60 * 1024 * 1024).decode("utf-8"),
                     object_pairs_hook=lambda ps: {k: v for k, v in ps if k in keep or k.startswith("char_")})
    out = {}
    for i, x in doc.items():
        if x.get("isNotObtainable") or x.get("profession") not in AK_CLASS:
            continue
        rank = str(x.get("rarity")).rsplit("_", 1)[-1]
        out[i] = {"name": x["name"], "rank": rank, "kind": "agent", "el": AK_CLASS[x["profession"]], "job": 0,
                  "icon": AK_IMG + "avatar/%s.png" % i, "art": AK_IMG + "portrait/%s_1.png" % i if rank == "6" else ""}
    return out, {}


# id 형식, 최소 항목 수, 이미지를 받아도 되는 주소
GAMES = {
    "zzz": (zzz, r"[0-9]{1,9}$", 100, (HOYO,)),
    "hsr": (hsr, r"[0-9]{1,9}$", 150, (HOYO, HSR_ART.split("%")[0])),
    "endfield": (endfield, r"(chr|wpn)_[a-z0-9_]{1,36}$", 80, (EF_REPO + "public/assets/",)),
    "arknights": (arknights, r"char_[a-z0-9_]{1,35}$", 300, (AK_IMG,)),
}


def check(items, id_form, least, hosts):
    """받은 목록이 이상하면 ValueError. 이상한 자료로 기존 것을 덮어쓰지 않기 위해."""
    for i, x in items.items():
        name = x["name"]
        if not re.match(id_form, i):
            raise ValueError("이상한 id: %r" % (i,))
        if not isinstance(name, str) or not name.strip() or len(name) > 60 or re.search(r"[\x00-\x1f<>]", name):
            raise ValueError("이상한 이름: %r" % (name,))
        x["name"] = name.strip()
        for u in (x["icon"], x["art"]):
            if u and not (any(u.startswith(h) for h in hosts) and re.match(r"https://[A-Za-z0-9._/-]+$", u) and ".." not in u):
                raise ValueError("허용하지 않은 이미지 주소: %s" % u)
    if len(items) < least:
        raise ValueError("목록이 너무 짧음 (%d개)" % len(items))


def load(path, default):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except FileNotFoundError:
        return default


def write(path, data):
    """같은 폴더에 다 쓴 뒤 바꿔치기. 받아 가는 쪽이 반쪽짜리를 보지 않게 한다."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "wb") as f:
        f.write(data)
    os.chmod(tmp, 0o644)
    os.replace(tmp, path)


def dump(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")


def openssl(*args, data=None):
    p = subprocess.run(("openssl",) + args, input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if p.returncode:
        raise RuntimeError("openssl 실패: " + p.stderr.decode("utf-8", "replace").strip()[:200])
    return p.stdout


def public_key(key):
    """서명 키(ECDSA P-256)의 공개 값. 키가 없으면 만든다."""
    if not os.path.exists(key):
        pem = openssl("ecparam", "-name", "prime256v1", "-genkey", "-noout")
        with os.fdopen(os.open(key, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb") as f:
            f.write(pem)
        print("서명 키를 만들었어요: %s" % key)
    return base64.b64encode(openssl("ec", "-in", key, "-pubout", "-outform", "DER")[-65:]).decode()


def read_manifest(path):
    """(목록, 공개 키). 서명이 없던 예전 형식도 읽는다."""
    doc = load(path, {})
    if "manifest" in doc:
        return json.loads(doc["manifest"]), doc.get("key")
    return {"version": doc.get("version", 0), "files": doc.get("files", {})}, None


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--refresh", action="store_true")
    ap.add_argument("--key", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "signing.key"))
    ap.add_argument("--logos", default=os.path.join(os.path.dirname(os.path.abspath(__file__)), "logos"))
    a = ap.parse_args(argv)
    at = lambda rel: os.path.join(a.out, *rel.split("/"))

    manifest, old_key = read_manifest(at("version.json"))
    order = lambda i: (int(i), "") if i.isdigit() else (0, i)
    olds, news, broken, logo_was = {}, {}, False, {}
    for g, (source, id_form, least, hosts) in GAMES.items():
        doc = load(at(g + ".json"), {"items": {}})
        old = olds[g] = doc["items"]
        logo_was[g] = doc.get("logo_src")
        try:
            items, extra = source()
            check(items, id_form, least, hosts)
            if len(items) < len(old) * 0.9:
                raise ValueError("항목이 갑자기 줄어듦 (%d개 -> %d개)" % (len(old), len(items)))
        except Exception as e:
            broken = True
            print("건너뜀 %s: 목록을 쓸 수 없어요. 기존 파일은 그대로예요. (%s: %s)" % (g, type(e).__name__, e))
            continue
        news[g] = (items, extra)
        for i in sorted(items, key=order):
            n, o = items[i], old.get(i)
            if o is None:
                if old:
                    print("추가   %s %s %s (%s)" % (g, i, n["name"], n["rank"]))
            elif (o["name"], o["rank"]) != (n["name"], n["rank"]):
                print("변경   %s %s %s/%s -> %s/%s" % (g, i, o["name"], o["rank"], n["name"], n["rank"]))
        for i in old:
            if i not in items:
                print("목록에서 빠짐 (기존 자료 유지) %s %s %s" % (g, i, old[i]["name"]))
        print("%s 목록 %d개 확인" % (g, len(items)))
    if a.dry_run:
        print("--dry-run 이라 저장하지 않았어요.")
        return 2 if broken else 0
    if not news:
        return 2

    try:
        pub = public_key(a.key)
    except (OSError, RuntimeError) as e:
        print("중단: 서명 키를 쓸 수 없어요. 기존 파일은 그대로예요. (%s)" % e)
        return 2

    got = failed = 0

    def image(rel, url, before):
        """이미 있으면 그대로 쓰고, 없거나 주소가 바뀌었으면 받는다."""
        nonlocal got, failed
        have = os.path.exists(at(rel))
        if have and before == url and not a.refresh:
            return rel
        try:
            data = fetch(url, MAX_IMAGE)
            if not data.startswith(b"\x89PNG\r\n\x1a\n"):
                raise ValueError("PNG 가 아님")
            # 파일 이름이 내용의 해시인 곳은 내용까지 맞는지 본다
            want = re.search(r"/([0-9a-f]{64})\.png$", url)
            if want and hashlib.sha256(data).hexdigest() != want.group(1):
                raise ValueError("내용이 이름과 다름")
            write(at(rel), data)
            got += 1
            if got % 25 == 0:
                print("이미지 %d장 받음" % got, flush=True)
            time.sleep(0.15)
            return rel
        except Missing:
            return rel if have else None
        except Exception as e:
            failed += 1
            print("이미지 실패 %s (%s: %s)" % (rel, type(e).__name__, e))
            return rel if have else None

    def logo(g):
        """로고를 준비하고 어디서 왔는지 돌려준다. 못 받아도 다른 자료에는 영향이 없다."""
        rel, own = "img/%s/logo.png" % g, os.path.join(a.logos, g + ".png")
        if os.path.exists(own):
            with open(own, "rb") as f:
                data = f.read(MAX_IMAGE)
            if data.startswith(b"\x89PNG\r\n\x1a\n"):
                write(at(rel), data)
                return "logos/%s.png" % g
            print("로고 %s: PNG 가 아니라서 쓰지 않았어요." % own)
        if os.path.exists(at(rel)) and logo_was[g] in LOGOS.get(g, []) and not a.refresh:
            return logo_was[g]
        why = "주소 없음"
        for url in LOGOS.get(g, []):
            try:
                data = fetch(url, MAX_IMAGE)
                if data.startswith(b"\x89PNG\r\n\x1a\n"):
                    write(at(rel), data)
                    return url
                why = "PNG 가 아님"
            except Exception as e:
                why = "%s: %s" % (type(e).__name__, e)
        print("로고 실패 %s (%s). 다음 실행 때 다시 시도해요." % (g, why))
        return logo_was[g] if os.path.exists(at(rel)) else None

    # 이번에 목록을 못 쓴 게임의 파일은 지난번 것을 그대로 싣는다
    game_of = lambda rel: rel.split("/")[1] if rel.startswith("img/") else rel[:-5]
    files = {rel: h for rel, h in manifest["files"].items() if game_of(rel) not in news}
    bodies, count = {}, 0
    for g, (items, extra) in news.items():
        old = olds[g]
        result = {k: v for k, v in old.items() if k not in items}
        for i in sorted(items, key=order):
            n, o = items[i], old.get(i, {})
            rec = {k: n[k] for k in ("name", "rank", "kind", "el", "job")}
            for what, rel in (("icon", "img/%s/%s.png" % (g, i)), ("art", "img/%s/art/%s.png" % (g, i))):
                if n[what]:
                    miss = failed
                    rec[what] = image(rel, n[what], o.get(what + "_src"))
                    # 실패한 것은 주소를 남기지 않아 다음 실행 때 다시 받는다
                    rec[what + "_src"] = n[what] if failed == miss and rec[what] else None
            result[i] = {k: v for k, v in rec.items() if v is not None}
        count += len(result)
        src = logo(g)
        if src:
            extra = dict(extra, logo_src=src)
            with open(at("img/%s/logo.png" % g), "rb") as f:
                files["img/%s/logo.png" % g] = hashlib.sha256(f.read()).hexdigest()
        bodies[g] = dump(dict(extra, game=g, lang="ko-kr", items=result))
        files[g + ".json"] = hashlib.sha256(bodies[g]).hexdigest()
        for r in result.values():
            for rel in (r.get("icon"), r.get("art")):
                if rel and os.path.exists(at(rel)):
                    with open(at(rel), "rb") as f:
                        files[rel] = hashlib.sha256(f.read()).hexdigest()

    # 목록 파일은 맨 마지막에 바꾼다
    if files != manifest["files"] or old_key != pub:
        for g, body in bodies.items():
            write(at(g + ".json"), body)
        manifest = {"version": manifest["version"] + 1, "updated": int(time.time()), "files": files}
        text = dump(manifest)
        sig = openssl("dgst", "-sha256", "-sign", a.key, data=text)
        # 목록과 서명을 한 파일에 넣어 둘이 어긋나는 순간이 없게 한다
        write(at("version.json"), dump({"manifest": text.decode("utf-8"), "key": pub, "sig": base64.b64encode(sig).decode()}))
        print("버전 %d 로 갱신" % manifest["version"], end="")
    else:
        print("바뀐 것 없음, 버전 %d" % manifest["version"], end="")
    size = sum(os.path.getsize(at(p)) for p in files if os.path.exists(at(p)))
    print(": 항목 %d개, 이미지 %d장(새로 받음 %d, 실패 %d), 전체 %.1fMB"
          % (count, sum(p.endswith(".png") for p in files), got, failed, size / 1048576))
    return 2 if broken else 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
