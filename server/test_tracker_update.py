import ast, json, os, tempfile, unittest, contextlib, io
import tracker_update as t
PNG = b"\x89PNG\r\n\x1a\n"
class T(unittest.TestCase):
    def setUp(s):
        s.d = tempfile.TemporaryDirectory(); s.out = s.d.name + "/w"; s.calls = []; s.bad = set(); s.missing = set()
        s.items = [dict(id=1011 + i, name="이름%d" % i, rarity=4, element_type=202, profession=1, icon="https://%s/a/%d.png" % (t.IMAGE_HOST, i)) for i in range(60)] + \
                  [dict(id=14100 + i, name="엔진%d" % i, rarity=3, icon="https://%s/b/%d.png" % (t.IMAGE_HOST, i)) for i in range(60)]
        t.time.sleep = lambda *_: None; t.fetch = s.fetch
    def tearDown(s): s.d.cleanup()
    def fetch(s, url, limit):
        s.calls.append(url)
        if url == t.LIST_URL: return json.dumps(dict(retcode=0, data=dict(lang="ko-kr", list=s.items))).encode()
        if url in s.missing: raise t.Missing()
        if url in s.bad: raise OSError("x")
        return PNG + url.encode()
    def run_(s, *a):
        s.calls.clear(); b = io.StringIO()
        with contextlib.redirect_stdout(b): c = t.main(["--out", s.out, "--key", s.d.name + "/k", *a])
        return c, b.getvalue()
    def man(s): return json.loads(json.load(open(s.out + "/version.json"))["manifest"])
    def db(s): return json.load(open(s.out + "/zzz.json"))["items"]
    def test_flow(s):
        s.assertEqual(s.run_("--dry-run")[0], 0); s.assertFalse(os.path.exists(s.out))
        s.missing.add(t.ART_URL % 1012)
        s.assertEqual(s.run_()[0], 0); m = s.man()
        s.assertEqual((m["version"], len(m["files"])), (1, 1 + 120 + 59)); s.assertNotIn("art", s.db()["1012"])
        for rel, h in m["files"].items(): s.assertEqual(t.hashlib.sha256(open(s.out + "/" + rel, "rb").read()).hexdigest(), h)
        c, o = s.run_(); s.assertIn("바뀐 것 없음", o); s.assertEqual(s.calls, [t.LIST_URL, t.ART_URL % 1012])
        s.missing.clear(); s.items.append(dict(id=1661, name="로빈", rarity=4, icon="https://%s/r.png" % t.IMAGE_HOST))
        s.bad.add(t.ART_URL % 1661); c, o = s.run_(); s.assertEqual(c, 1); s.assertIn("추가   1661 로빈 (S급)", o)
        s.assertEqual(s.man()["version"], 2); s.bad.clear(); c, o = s.run_()
        s.assertEqual((c, s.calls[1:]), (0, [t.ART_URL % 1661])); s.assertEqual(s.db()["1661"]["art"], "img/zzz/art/1661.png")
    def test_reject(s):
        s.run_(); before = open(s.out + "/version.json").read(); good = s.items
        for bad in (good[:101], good[:5], [dict(good[0], icon="https://evil.com/x.png")] + good[1:], [dict(good[0], id="../x")] + good[1:], [dict(good[0], name="<b>")] + good[1:]):
            s.items = bad; s.assertEqual(s.run_()[0], 2)
        s.assertEqual(open(s.out + "/version.json").read(), before)
    def test_migrate_and_key(s):
        s.run_(); m = s.man(); s.assertEqual((s.db()["1011"]["el"], s.db()["1011"]["job"]), (202, 1)); s.assertEqual(os.stat(s.d.name + "/k").st_mode & 0o777, 0o600)
        json.dump(m, open(s.out + "/version.json", "w")); s.run_(); s.assertEqual(s.man()["version"], 2)  # 예전 형식 -> 서명 붙임
        s.assertEqual(s.calls, [t.LIST_URL]); s.assertIn("버전 2", s.run_()[1])
    def test_syntax(s): ast.parse(open(t.__file__).read(), feature_version=(3, 6))
unittest.main()
