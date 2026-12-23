import ast, json, os, tempfile, unittest, contextlib, io
import tracker_update as t
ZLIST, ZART, ICON = t.ZZZ_LIST, t.ZZZ_ART, t.HOYO
PNG = b"\x89PNG\r\n\x1a\n"
ALL = dict(t.GAMES)
class T(unittest.TestCase):
    def setUp(s):
        s.d = tempfile.TemporaryDirectory(); s.out = s.d.name + "/w"; s.calls = []; s.bad = set(); s.missing = set()
        s.items = [dict(id=1011 + i, name="이름%d" % i, rarity=4, element_type=202, profession=1, icon="%sa/%d.png" % (ICON, i)) for i in range(60)] + \
                  [dict(id=14100 + i, name="엔진%d" % i, rarity=3, icon="%sb/%d.png" % (ICON, i)) for i in range(60)]
        t.time.sleep = lambda *_: None; t.fetch = s.fetch; s.other = {}; s.all = dict(ALL); t.GAMES = {"zzz": ALL["zzz"]}; t.LOGOS = {}
    def tearDown(s): s.d.cleanup()
    def fetch(s, url, limit):
        s.calls.append(url)
        if url == ZLIST: return json.dumps(dict(retcode=0, data=dict(lang="ko-kr", list=s.items))).encode()
        if url in s.other: return s.other[url] if isinstance(s.other[url], bytes) else json.dumps(s.other[url]).encode()
        if url in s.missing: raise t.Missing()
        if url in s.bad: raise OSError("x")
        return PNG + url.encode()
    def run_(s, *a):
        s.calls.clear(); b = io.StringIO()
        with contextlib.redirect_stdout(b): c = t.main(["--out", s.out, "--key", s.d.name + "/k", "--logos", s.d.name + "/logos", *a])
        return c, b.getvalue()
    def man(s): return json.loads(json.load(open(s.out + "/version.json"))["manifest"])
    def db(s): return json.load(open(s.out + "/zzz.json"))["items"]
    def test_flow(s):
        s.assertEqual(s.run_("--dry-run")[0], 0); s.assertFalse(os.path.exists(s.out))
        s.missing.add(ZART % 1012)
        s.assertEqual(s.run_()[0], 0); m = s.man()
        s.assertEqual((m["version"], len(m["files"])), (1, 1 + 120 + 59)); s.assertNotIn("art", s.db()["1012"])
        for rel, h in m["files"].items(): s.assertEqual(t.hashlib.sha256(open(s.out + "/" + rel, "rb").read()).hexdigest(), h)
        c, o = s.run_(); s.assertIn("바뀐 것 없음", o); s.assertEqual(s.calls, [ZLIST, ZART % 1012])
        s.missing.clear(); s.items.append(dict(id=1661, name="로빈", rarity=4, icon=ICON + "r.png"))
        s.bad.add(ZART % 1661); c, o = s.run_(); s.assertEqual(c, 1); s.assertIn("추가   zzz 1661 로빈 (S)", o)
        s.assertEqual(s.man()["version"], 2); s.bad.clear(); c, o = s.run_()
        s.assertEqual((c, s.calls[1:]), (0, [ZART % 1661])); s.assertEqual(s.db()["1661"]["art"], "img/zzz/art/1661.png")
    def test_reject(s):
        s.run_(); before = open(s.out + "/version.json").read(); good = s.items
        for bad in (good[:101], good[:5], [dict(good[0], icon="https://evil.com/x.png")] + good[1:], [dict(good[0], id="../x")] + good[1:], [dict(good[0], name="<b>")] + good[1:]):
            s.items = bad; s.assertEqual(s.run_()[0], 2)
        s.assertEqual(open(s.out + "/version.json").read(), before)
    def test_migrate_and_key(s):
        s.run_(); m = s.man(); s.assertEqual((s.db()["1011"]["el"], s.db()["1011"]["job"]), (202, 1)); s.assertEqual(os.stat(s.d.name + "/k").st_mode & 0o777, 0o600)
        json.dump(m, open(s.out + "/version.json", "w")); s.run_(); s.assertEqual(s.man()["version"], 2)  # 예전 형식 -> 서명 붙임
        s.assertEqual(s.calls, [ZLIST]); s.assertIn("버전 2", s.run_()[1])
    def test_three_games(s):
        s.run_(); one = open(s.out + "/zzz.json").read(); t.GAMES = {k: v for k, v in s.all.items() if k != "arknights"}
        ch = [dict(item_id=str(1001 + i), item_name="캐릭%d" % i, icon_url=ICON + "h%d.png" % i, damage_type="32", rarity="5", avatar_base_type="4") for i in range(120)]
        lc = [dict(item_id=str(20000 + i), item_name="광추%d" % i, item_url=ICON + "l%d.png" % i, rarity="4", avatar_base_type="7") for i in range(40)]
        for w, l in (("avatar", ch), ("equipment", lc)):
            for p in (1, 2): s.other[t.HSR_LIST % (w, p)] = dict(retcode=0, data=dict(list=l[(p - 1) * 100:p * 100]))
        img = {k: PNG + k.encode() for k in ("sq", "rt", "wp")}; sha = {k: t.hashlib.sha256(v).hexdigest() for k, v in img.items()}
        for k in img: s.other[t.EF_REPO + "public/assets/%s.png" % sha[k]] = img[k]
        J = lambda n: t.EF_REPO + "src/data/%s/ko.json" % n
        s.other[J("operators")] = [dict(id="chr_%04d_a" % i, name="오퍼%d" % i, avatar=sha["rt"], rarityId="rarity_6", elementId="char_property_fire") for i in range(40)]
        s.other[J("weapons")] = [dict(id="wpn_sword_%04d" % i, name="무기%d" % i, icon=sha["wp"], rarityId="rarity_5", HeadhuntTypeId="weapon_type_claymores") for i in range(50)]
        s.other[J("tracker/catalogs")] = {"chr_0001_a": dict(icon=sha["sq"])}
        s.other[J("tracker/banners")] = {"special_1_0_1": dict(rateup="chr_0001_a"), "joint_1": dict(name="x")}
        c, o = s.run_(); s.assertEqual(c, 0, o); s.assertEqual(open(s.out + "/zzz.json").read(), one)
        db = lambda g: json.load(open(s.out + "/%s.json" % g))
        s.assertEqual(db("hsr")["items"]["1120"], dict(name="캐릭119", rank="5", kind="agent", el=32, job=4, icon="img/hsr/1120.png", icon_src=ICON + "h119.png", art="img/hsr/art/1120.png", art_src=t.HSR_ART % 1120))
        e = db("endfield"); s.assertEqual(e["pools"], {"special_1_0_1": "chr_0001_a"}); s.assertEqual((e["items"]["chr_0001_a"]["el"], e["items"]["wpn_sword_0003"]["job"]), (5, 2))
        s.assertEqual(open(s.out + "/img/endfield/chr_0001_a.png", "rb").read(), img["sq"])
        # 한 게임이 고장 나도 나머지는 갱신되고, 고장 난 게임의 파일은 목록에 남는다
        before = {k: v for k, v in s.man()["files"].items() if "hsr" in k}; s.other[t.HSR_LIST % ("avatar", 1)] = dict(retcode=-1)
        s.items.append(dict(id=1700, name="새", rarity=4, icon=ICON + "n.png")); c, o = s.run_()
        s.assertEqual(c, 2); m = s.man()["files"]; s.assertIn("img/zzz/1700.png", m); s.assertEqual({k: v for k, v in m.items() if "hsr" in k}, before)
        # 이름과 내용이 다른 그림은 버린다
        s.other[t.EF_REPO + "public/assets/%s.png" % sha["wp"]] = PNG + b"evil"; os.remove(s.out + "/img/endfield/wpn_sword_0001.png")
        s.assertIn("내용이 이름과 다름", s.run_()[1])
    def test_logo(s):
        t.LOGOS = {"zzz": ["https://x/1.png", "https://x/2.png"]}; s.missing.add("https://x/1.png"); p = s.out + "/img/zzz/logo.png"
        read = lambda: open(p, "rb").read()
        c, o = s.run_(); s.assertEqual((c, read()), (0, PNG + b"https://x/2.png")); s.assertIn("img/zzz/logo.png", s.man()["files"])
        s.run_(); s.assertFalse([u for u in s.calls if "//x/" in u])
        os.mkdir(s.d.name + "/logos"); open(s.d.name + "/logos/zzz.png", "wb").write(PNG + b"mine"); s.run_(); s.assertEqual(read(), PNG + b"mine")
        os.remove(s.d.name + "/logos/zzz.png"); s.missing.add("https://x/2.png"); c, o = s.run_()
        s.assertIn("로고 실패", o); s.assertEqual((c, read()), (0, PNG + b"mine")); s.assertIn("img/zzz/logo.png", s.man()["files"])
    def test_arknights(s):
        t.GAMES = {"arknights": s.all["arknights"]}
        doc = {"char_%d_x" % i: dict(name="오퍼%d" % i, rarity="TIER_%d" % (6 if i < 5 else 4), profession="CASTER", skills=[dict(name="버림", x={"char_9_y": 1})]) for i in range(310)}
        doc.update(token_1=dict(name="토큰", profession="TOKEN"), char_900_npc=dict(name="예비", rarity="TIER_5", profession="MEDIC", isNotObtainable=True), char_901_t=dict(name="덫", rarity="TIER_1", profession="TRAP"))
        s.other[t.AK_LIST] = doc; c, o = s.run_(); s.assertEqual(c, 0, o); db = json.load(open(s.out + "/arknights.json"))["items"]
        s.assertEqual((len(db), db["char_1_x"]["art"], db["char_1_x"]["el"], "art" in db["char_9_x"], db["char_9_x"]["rank"]), (310, "img/arknights/art/char_1_x.png", 5, False, "4"))
    def test_syntax(s): ast.parse(open(t.__file__).read(), feature_version=(3, 6))
unittest.main()
