#!/usr/bin/env python3
"""GachaTracker 캐릭터 DB 갱신기 (Python 3.6 이상, 추가 설치 없음)

한국어 이름과 이미지 주소 목록을 받아, 새로 생기거나 바뀐 것만 내려받고
nginx 가 그대로 내보낼 폴더를 만든다.

    python3 tracker_update.py --out 폴더            실제 갱신
    python3 tracker_update.py --out 폴더 --dry-run  바뀔 내용만 보기
    python3 tracker_update.py --out 폴더 --refresh  이미지도 전부 다시 받기

서명 키는 스크립트 옆 signing.key 에 처음 한 번 만들어진다. 웹 폴더에 두지 말 것.
지우면 새 키가 생기고, 이미 배포한 exe 는 새 자료를 거부한다.

결과: version.json (파일별 sha256 + 서명), zzz.json, img/zzz/ID.png, img/zzz/art/ID.png
끝난 상태 코드: 0 정상, 1 일부 이미지 실패(다음 실행 때 다시 시도), 2 목록 이상으로 중단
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

LIST_URL = "https://starward-static.scighost.com/game-assets/zzz/gacha/ZZZGachaInfo.nap_global.ko-kr.json"
ART_URL = "https://act-webstatic.hoyoverse.com/game_record/zzzv2/role_vertical_painting/role_vertical_painting_%d.png"
IMAGE_HOST = "act-webstatic.hoyoverse.com"  # 이미지는 호요버스 CDN 에서만 받는다
MAX_LIST, MAX_IMAGE = 5 * 1024 * 1024, 8 * 1024 * 1024
RANK = {4: "S", 3: "A", 2: "B"}


class Missing(Exception):
    """서버에 파일이 없음 (404)"""


def fetch(url, limit):
    host = urllib.parse.urlsplit(url).hostname
    req = urllib.request.Request(url, headers={"User-Agent": "GachaTracker-updater/0.1"})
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


def kind_of(i):
    if 1000 <= i < 2000:
        return "agent"
    if 12000 <= i < 15000:
        return "engine"
    if 50000 <= i < 60000:
        return "bangboo"
    return "other"


def num(v):
    return v if type(v) is int and 0 <= v < 100000 else 0


def parse(raw):
    """받은 목록을 검사하고 우리 형식으로 바꾼다. 이상하면 ValueError."""
    doc = json.loads(raw.decode("utf-8"))
    if doc.get("retcode") != 0 or doc["data"].get("lang") != "ko-kr":
        raise ValueError("한국어 목록이 아님")
    out = {}
    for x in doc["data"]["list"]:
        i, name, icon = x["id"], x["name"], x.get("icon") or ""
        if type(i) is not int or not 0 < i < 10 ** 9:
            raise ValueError("이상한 id: %r" % (i,))
        if not isinstance(name, str) or not name.strip() or len(name) > 60 or re.search(r"[\x00-\x1f<>]", name):
            raise ValueError("이상한 이름: %r" % (name,))
        u = urllib.parse.urlsplit(icon)
        if icon and (u.scheme != "https" or u.netloc != IMAGE_HOST):
            raise ValueError("허용하지 않은 이미지 주소: %s" % icon)
        out[i] = {"name": name.strip(), "rank": RANK.get(x.get("rarity"), "?"), "kind": kind_of(i), "icon": icon,
                  "el": num(x.get("element_type")), "job": num(x.get("profession"))}
    if len(out) < 100:
        raise ValueError("목록이 너무 짧음 (%d개)" % len(out))
    return out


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
    a = ap.parse_args(argv)
    at = lambda rel: os.path.join(a.out, *rel.split("/"))

    old = load(at("zzz.json"), {"items": {}})["items"]
    manifest, old_key = read_manifest(at("version.json"))
    try:
        items = parse(fetch(LIST_URL, MAX_LIST))
        if len(items) < len(old) * 0.9:
            raise ValueError("항목이 갑자기 줄어듦 (%d개 -> %d개)" % (len(old), len(items)))
    except Exception as e:
        print("중단: 목록을 쓸 수 없어요. 기존 파일은 그대로예요. (%s: %s)" % (type(e).__name__, e))
        return 2

    for i in sorted(items):
        n, o = items[i], old.get(str(i))
        if o is None:
            if old:
                print("추가   %d %s (%s급)" % (i, n["name"], n["rank"]))
        elif (o["name"], o["rank"]) != (n["name"], n["rank"]):
            print("변경   %d %s/%s -> %s/%s" % (i, o["name"], o["rank"], n["name"], n["rank"]))
    for i in old:
        if int(i) not in items:
            print("목록에서 빠짐 (기존 자료 유지) %s %s" % (i, old[i]["name"]))
    if a.dry_run:
        print("목록 %d개 확인. --dry-run 이라 저장하지 않았어요." % len(items))
        return 0

    try:
        pub = public_key(a.key)
    except (OSError, RuntimeError) as e:
        print("중단: 서명 키를 쓸 수 없어요. 기존 파일은 그대로예요. (%s)" % e)
        return 2

    files, result = {}, {k: v for k, v in old.items() if int(k) not in items}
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

    for i, n in sorted(items.items()):
        o = old.get(str(i), {})
        rec = {k: n[k] for k in ("name", "rank", "kind", "el", "job")}
        if n["icon"]:
            miss = failed
            rec["icon"] = image("img/zzz/%d.png" % i, n["icon"], o.get("icon_src"))
            # 실패한 것은 주소를 남기지 않아 다음 실행 때 다시 받는다
            rec["icon_src"] = n["icon"] if failed == miss and rec["icon"] else None
        if n["kind"] == "agent":
            url, miss = ART_URL % i, failed
            rec["art"] = image("img/zzz/art/%d.png" % i, url, o.get("art_src"))
            rec["art_src"] = url if failed == miss and rec["art"] else None
        result[str(i)] = {k: v for k, v in rec.items() if v is not None}

    body = dump({"game": "zzz", "lang": "ko-kr", "items": result})
    files["zzz.json"] = hashlib.sha256(body).hexdigest()
    for r in result.values():
        for rel in (r.get("icon"), r.get("art")):
            if rel and os.path.exists(at(rel)):
                with open(at(rel), "rb") as f:
                    files[rel] = hashlib.sha256(f.read()).hexdigest()

    # 목록 파일은 맨 마지막에 바꾼다
    if files != manifest["files"] or old_key != pub:
        write(at("zzz.json"), body)
        manifest = {"version": manifest["version"] + 1, "updated": int(time.time()), "files": files}
        text = dump(manifest)
        sig = openssl("dgst", "-sha256", "-sign", a.key, data=text)
        # 목록과 서명을 한 파일에 넣어 둘이 어긋나는 순간이 없게 한다
        write(at("version.json"), dump({"manifest": text.decode("utf-8"), "key": pub, "sig": base64.b64encode(sig).decode()}))
        print("버전 %d 로 갱신" % manifest["version"], end="")
    else:
        print("바뀐 것 없음, 버전 %d" % manifest["version"], end="")
    size = sum(os.path.getsize(at(p)) for p in files)
    print(": 항목 %d개, 이미지 %d장(새로 받음 %d, 실패 %d), 전체 %.1fMB"
          % (len(result), len(files) - 1, got, failed, size / 1048576))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
