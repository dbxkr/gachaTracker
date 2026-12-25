//! Windows 창과 화면 사이의 연결.
use crate::catalog::{self, Files};
use crate::providers::{self, Ctx, Fail, Http, Site, Web};
use crate::store::Store;
use crate::update::{self, Version};
use crate::view;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::IconExtWindows;
use tao::window::WindowBuilder;
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebView, WebViewBuilder};

const HTML: &str = include_str!("../ui/index.html");
const LOADER: &[u8] = include_bytes!("../assets/WebView2Loader.dll");

struct Net(ureq::Agent);

impl Net {
    fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        Net(ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into())
    }
}

impl Http for Net {
    fn get(&self, url: &str) -> Result<String, String> {
        // ureq 의 오류 글에는 주소(임시 키)가 섞일 수 있어 그대로 내보내지 않는다
        let hide = |e: ureq::Error| match e {
            ureq::Error::StatusCode(c) => format!("HTTP {c}"),
            ureq::Error::Timeout(_) => "응답이 너무 늦어요".into(),
            ureq::Error::HostNotFound => "주소를 찾을 수 없어요. 인터넷 연결을 확인해 주세요".into(),
            ureq::Error::Io(e) => format!("통신 오류 {:?}", e.kind()),
            ureq::Error::NativeTls(_) | ureq::Error::Tls(_) => "보안 연결에 실패했어요".into(),
            _ => "통신 오류".to_string(),
        };
        self.0.get(url).call().map_err(hide)?.body_mut().read_to_string().map_err(hide)
    }
    fn pause(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

/// 캐릭터 자료용. 이 서버는 http 라서 따로 두고, 내용은 서명과 해시로 확인한다.
struct Static(ureq::Agent);

impl Static {
    fn new() -> Self {
        Static(ureq::Agent::config_builder()
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(4)))
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into())
    }
}

impl Files for Static {
    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String> {
        let msg = |e: ureq::Error| match e {
            ureq::Error::StatusCode(c) => format!("자료 서버가 HTTP {c}로 답했어요."),
            _ => "자료 서버에 연결하지 못했어요.".to_string(),
        };
        self.0.get(url).call().map_err(msg)?.body_mut().with_config().limit(limit).read_to_vec().map_err(msg)
    }
}

fn game_ids() -> Vec<&'static str> {
    providers::all().iter().map(|p| p.game().id).collect()
}

/// 그림을 받을 게임: 기록이 있는 게임만. 안 하는 게임의 그림까지 받지 않는다.
fn used_games(store: &Store) -> Vec<&'static str> {
    game_ids().into_iter().filter(|g| !store.accounts(g).is_empty()).collect()
}

/// 문제를 알려 줄 때 쓰는 기록. 조회 주소, 임시 키, UID 는 적지 않는다.
fn log(root: &std::path::Path, text: &str) {
    use std::io::Write;
    let path = root.join("log.txt");
    let big = std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).write(true).append(!big).truncate(big).open(path) {
        let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) + 9 * 3600;
        let _ = writeln!(f, "[{:02}:{:02}:{:02} KST] {}", t / 3600 % 24, t / 60 % 60, t % 60, text.replace('\n', " / "));
    }
}

/// 로그인 창과 주고받는 상태. 창은 화면 스레드에, 기록을 받는 쪽은 다른 스레드에 있다.
#[derive(Default)]
struct Login {
    site: Mutex<Option<&'static Site>>,
    loaded: AtomicBool,
    closed: AtomicBool,
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, mpsc::Sender<(u16, String)>>>,
}

/// `url` 이 정확히 그 사이트의 주소인가
fn same_site(url: &str, origin: &str) -> bool {
    !origin.is_empty() && url.strip_prefix(origin).is_some_and(|r| r.is_empty() || r.starts_with(['/', '?', '#']))
}

impl Login {
    fn origin(&self) -> &'static str {
        self.site.lock().unwrap().map_or("", |s| s.origin)
    }
    /// 창 안의 페이지가 보낸 답. 다른 사이트(소셜 로그인 화면 등)에서 온 것은 내용을 믿지 않는다.
    fn answer(&self, from: &str, body: &str) {
        let Ok(v) = serde_json::from_str::<Value>(body) else { return };
        let Some(tx) = v["id"].as_u64().and_then(|id| self.waiting.lock().unwrap().remove(&id)) else { return };
        let ok = same_site(from, self.origin());
        let _ = tx.send(if ok { (v["status"].as_u64().unwrap_or(0) as u16, v["body"].as_str().unwrap_or("").into()) } else { (0, String::new()) });
    }
    fn end(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.waiting.lock().unwrap().clear();
    }
}

struct Bridge<'a>(&'a App);

impl Web for Bridge<'_> {
    fn open(&self, site: &'static Site) -> Result<(), String> {
        let l = &self.0.login;
        *l.site.lock().unwrap() = Some(site);
        l.loaded.store(false, Ordering::SeqCst);
        l.closed.store(false, Ordering::SeqCst);
        self.0.send(json!({"type": "web_open"}));
        for _ in 0..300 {
            if l.closed.load(Ordering::SeqCst) {
                return Err("로그인 창을 열지 못했어요. 앱을 껐다 켠 뒤 다시 눌러 주세요.".into());
            }
            if l.loaded.load(Ordering::SeqCst) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        self.close();
        Err("로그인 사이트에 연결하지 못했어요. 인터넷 연결을 확인해 주세요.".into())
    }
    fn get(&self, path: &str) -> Result<String, String> {
        let l = &self.0.login;
        if self.closed() {
            return Err("로그인 창이 닫혀서 멈췄어요. 다시 누르면 창이 열려요.".into());
        }
        let id = l.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        l.waiting.lock().unwrap().insert(id, tx);
        self.0.send(json!({"type": "web_get", "id": id, "path": path}));
        let r = rx.recv_timeout(Duration::from_secs(20));
        l.waiting.lock().unwrap().remove(&id);
        match r {
            Ok((s, body)) if s > 0 && body.starts_with('{') => Ok(body),
            Ok((s, _)) if s > 0 => Err(format!("로그인 사이트가 HTTP {s}로 답했어요.")),
            _ if self.closed() => Err("로그인 창이 닫혀서 멈췄어요. 다시 누르면 창이 열려요.".into()),
            _ => Err("로그인 사이트가 응답하지 않아요. 잠시 뒤에 다시 눌러 주세요.".into()),
        }
    }
    fn show(&self) {
        self.0.send(json!({"type": "web_show", "on": true}));
    }
    fn hide(&self) {
        self.0.send(json!({"type": "web_show", "on": false}));
    }
    fn close(&self) {
        self.0.send(json!({"type": "web_close"}));
    }
    fn closed(&self) -> bool {
        self.0.login.closed.load(Ordering::SeqCst)
    }
}

/// 로그인 창 안에서 주소를 조회하고 답을 앱에 넘기는 스크립트. 정해 둔 주소가 아니면 조회하지 않는다.
fn fetch_script(site: &Site, id: u64, path: &str) -> String {
    let how = if path.starts_with('/') {
        "headers:{lang:'kr'},credentials:'same-origin',mode:'same-origin'"
    } else if site.apis.iter().any(|a| same_site(path, a)) {
        "credentials:'include',mode:'cors'"
    } else {
        return format!("window.ipc.postMessage(JSON.stringify({{id:{id},status:0,body:''}}))");
    };
    format!(
        "(async()=>{{let r={{id:{id},status:0,body:''}};try{{if(location.origin==={o}){{const x=await fetch({p},{{{how},cache:'no-store',signal:AbortSignal.timeout(15000)}});r.body=await x.text();r.status=x.status}}}}catch(e){{}}window.ipc.postMessage(JSON.stringify(r))}})()",
        o = json!(site.origin), p = json!(path)
    )
}

struct App {
    store: Store,
    login: Login,
    newer: Mutex<Option<Version>>,
    busy: AtomicBool,
    catalog_busy: AtomicBool,
    out: EventLoopProxy<Value>,
}

impl App {
    fn send(&self, v: Value) {
        let _ = self.out.send_event(v);
    }
    fn log(&self, text: &str) {
        log(&self.store.root, text);
    }
    fn note(&self, kind: &str, text: impl Into<String>) {
        let text = text.into();
        self.log(&format!("알림({kind}): {text}"));
        self.send(json!({"type": "note", "kind": kind, "text": text}));
    }
    fn refresh(&self, game: Option<&str>) {
        self.send(view::state(&self.store, game));
    }

    fn check_update(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || match Net::new().get(update::API) {
            Ok(body) => {
                if let Some(v) = update::newer(update::CURRENT, &body) {
                    me.log(&format!("새 버전 {v}"));
                    *me.newer.lock().unwrap() = Some(v);
                    me.send(json!({"type": "update", "version": v.to_string()}));
                }
            }
            Err(e) => me.log(&format!("버전 확인 실패: {e}")),
        });
    }

    /// 캐릭터 이름·그림 갱신. 시작할 때는 조용히, 직접 눌렀을 때는 결과를 알린다.
    fn update_catalog(self: &Arc<Self>, asked: bool) {
        if self.catalog_busy.swap(true, Ordering::SeqCst) {
            if asked {
                self.note("good", "캐릭터 그림을 이미 받고 있어요. 조금만 기다려 주세요.");
            }
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let data = me.store.root.join("data");
            let mut games = used_games(&me.store);
            let first = games.iter().any(|g| !data.join(format!("{g}.json")).is_file());
            let r = loop {
                if games.is_empty() {
                    break Ok(catalog::Report::default());
                }
                let r = catalog::update(&Static::new(), &data, &games, &|| me.refresh(None));
                // 받는 사이에 새 게임의 기록이 생겼으면 이어서 받는다
                let now = used_games(&me.store);
                if r.is_err() || now == games {
                    break r;
                }
                games = now;
            };
            me.catalog_busy.store(false, Ordering::SeqCst);
            me.log(&format!("그림 자료: {r:?}"));
            match r {
                Ok(rep) => {
                    if rep.got > 0 {
                        me.refresh(None);
                    }
                    if rep.failed > 0 {
                        me.note("bad", "캐릭터 그림을 일부 받지 못했어요. 다음 실행 때 이어서 받아요.");
                    } else if asked {
                        me.note("good", if rep.got > 0 { format!("캐릭터 자료 {}개를 새로 받았어요.", rep.got) } else { "캐릭터 그림이 최신이에요.".into() });
                    }
                }
                // 이미 받아 둔 자료가 있으면 그걸로 쓰면 되니 굳이 알리지 않는다
                Err(e) if asked || first => me.note("bad", format!("캐릭터 그림을 받지 못했어요. {e} 기록 기능은 그대로 쓸 수 있어요.")),
                Err(_) => {}
            }
        });
    }

    fn sync(self: &Arc<Self>, game: &str, full: bool) {
        let Some(p) = providers::find(game) else { return };
        let cfg = self.store.config();
        let r = p.collect(&Ctx {
            http: &Net::new(),
            web: &Bridge(self),
            store: &self.store,
            folder: cfg.folders.get(game).map(PathBuf::from),
            home: std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default(),
            full,
            now: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            progress: &|t| self.send(json!({"type": "progress", "text": t})),
            log: &|t| self.log(t),
        });
        match r {
            Ok(d) => {
                let mut cfg = self.store.config();
                cfg.last_uid.insert(game.into(), d.uid);
                let _ = self.store.save_config(&cfg);
                self.refresh(Some(game));
                let msg = if d.added > 0 { format!("새 기록 {}개를 추가했어요.", d.added) } else { "새로 추가할 기록이 없어요.".into() };
                match d.warning {
                    Some(w) => self.note("bad", format!("{msg} 다만 {w}")),
                    None => self.note("good", msg),
                }
                if !self.store.root.join("data").join(format!("{game}.json")).is_file() {
                    self.update_catalog(false);
                }
            }
            Err(e) => {
                self.refresh(Some(game));
                match e {
                    Fail::NoGame(m) => {
                        self.log(&format!("알림(bad): {m}"));
                        self.send(json!({"type": "note", "kind": "bad", "text": m, "pick": true}))
                    }
                    Fail::NeedOpen(m) | Fail::Other(m) => self.note("bad", m),
                }
            }
        }
    }

    /// 조회 기간이 지난 옛 기록 채우기
    fn past(self: &Arc<Self>, game: &str, uid: &str) {
        let Some(p) = providers::find(game) else { return };
        let r = p.past(&Ctx {
            http: &Net::new(),
            web: &Bridge(self),
            store: &self.store,
            folder: None,
            home: PathBuf::new(),
            full: false,
            now: 0,
            progress: &|t| self.send(json!({"type": "progress", "text": t})),
            log: &|t| self.log(t),
        }, uid);
        self.refresh(Some(game));
        match r {
            Ok(m) => self.note("good", m),
            Err(m) => self.note("bad", m),
        }
        self.update_catalog(false);
    }

    fn handle(self: &Arc<Self>, m: Value) {
        let s = |k: &str| m[k].as_str().unwrap_or("").to_string();
        let game = s("game");
        let cmd = s("cmd");
        if cmd == "ready" {
            self.log("화면 준비됨");
            self.send(json!({"type": "about", "version": update::CURRENT, "zoom": self.store.config().zoom}));
            self.refresh(None);
            self.check_update();
            return self.update_catalog(false);
        }
        if cmd == "open_update" {
            if let Some(v) = *self.newer.lock().unwrap() {
                let _ = std::process::Command::new("explorer.exe").arg(v.page()).spawn();
            }
            return;
        }
        if cmd == "zoom" {
            let mut c = self.store.config();
            c.zoom = m["value"].as_u64().filter(|z| (100..=200).contains(z)).unwrap_or(0) as u32;
            let _ = self.store.save_config(&c);
            self.send(json!({"type": "zoom"}));
            return;
        }
        if cmd == "open_log" {
            let _ = std::process::Command::new("notepad.exe").arg(self.store.root.join("log.txt")).spawn();
            return;
        }
        if cmd == "catalog" {
            return self.update_catalog(true);
        }
        if providers::find(&game).is_none() {
            return;
        }
        if self.busy.load(Ordering::SeqCst) {
            if cmd == "sync" || cmd == "past" {
                self.send(json!({"type": "idle"}));
            }
            return self.note("bad", "진행 중인 작업이 끝난 뒤에 다시 해 주세요.");
        }
        match cmd.as_str() {
            "sync" => {
                self.busy.store(true, Ordering::SeqCst);
                let me = self.clone();
                let full = m["full"] == true;
                std::thread::spawn(move || {
                    me.sync(&game, full);
                    me.busy.store(false, Ordering::SeqCst);
                    me.send(json!({"type": "idle"}));
                });
            }
            "past" => {
                self.busy.store(true, Ordering::SeqCst);
                let me = self.clone();
                let uid = s("uid");
                std::thread::spawn(move || {
                    me.past(&game, &uid);
                    me.busy.store(false, Ordering::SeqCst);
                    me.send(json!({"type": "idle"}));
                });
            }
            "account" => {
                let mut c = self.store.config();
                c.last_uid.insert(game.clone(), s("uid"));
                self.save_cfg(&c, &game);
            }
            "folder" => {
                // 대화상자는 다른 스레드에서. 화면 콜백 안에서 띄우면 WebView2 가 멈출 수 있다.
                self.busy.store(true, Ordering::SeqCst);
                let me = self.clone();
                std::thread::spawn(move || {
                    let hint = providers::find(&game).unwrap().game().folder_hint;
                    let picked = rfd::FileDialog::new().set_title(hint).pick_folder();
                    me.busy.store(false, Ordering::SeqCst);
                    if let Some(d) = picked {
                        let mut c = me.store.config();
                        c.folders.insert(game.clone(), d.to_string_lossy().into_owned());
                        me.save_cfg(&c, &game);
                        me.note("good", "게임 폴더를 저장했어요. 이제 기록을 가져와 보세요.");
                    }
                });
            }
            "auto_folder" => {
                let mut c = self.store.config();
                c.folders.remove(&game);
                self.save_cfg(&c, &game);
            }
            "logout" => {
                let Some(site) = providers::find(&game).and_then(|p| p.site()) else { return };
                // 로그인 창이 쓰던 폴더를 통째로 지운다. 창을 닫은 직후에는 브라우저가 잡고 있을 수 있어 몇 번 시도한다.
                self.busy.store(true, Ordering::SeqCst);
                self.send(json!({"type": "web_close"}));
                let me = self.clone();
                std::thread::spawn(move || {
                    let dir = me.store.root.join(site.dir);
                    let gone = (0..12).any(|_| {
                        let _ = std::fs::remove_dir_all(&dir);
                        if dir.exists() {
                            std::thread::sleep(Duration::from_millis(500));
                        }
                        !dir.exists()
                    });
                    me.busy.store(false, Ordering::SeqCst);
                    me.refresh(Some(&game));
                    if gone {
                        me.note("good", "로그아웃했어요. 저장된 기록은 그대로 있어요.");
                    } else {
                        me.note("bad", "로그인 정보를 지우지 못했어요. 앱을 껐다 켠 뒤 다시 눌러 주세요.");
                    }
                });
            }
            "import" => {
                self.busy.store(true, Ordering::SeqCst);
                let me = self.clone();
                let uid = s("uid");
                std::thread::spawn(move || {
                    let p = providers::find(&game).unwrap();
                    let picked = rfd::FileDialog::new().set_title("백업 파일 고르기").add_filter("JSON", &["json"]).pick_file();
                    let r = picked.map(|f| {
                        let small = std::fs::metadata(&f).is_ok_and(|m| m.len() < 64 * 1024 * 1024);
                        let raw = if small { std::fs::read(&f).ok() } else { None };
                        p.import(&me.store, &uid, &raw.ok_or("파일을 읽지 못했어요.")?)
                    });
                    me.busy.store(false, Ordering::SeqCst);
                    me.refresh(Some(&game));
                    match r {
                        Some(Ok(0)) => me.note("good", "백업에 새로 추가할 기록이 없어요."),
                        Some(Ok(n)) => me.note("good", format!("백업에서 기록 {n}개를 추가했어요.")),
                        Some(Err(e)) => me.note("bad", e),
                        None => {}
                    }
                });
            }
            "mark" => {
                let r = self.store.load(&game, &s("uid")).and_then(|a| {
                    let Some(mut a) = a else { return Ok(()) };
                    match m["value"].as_bool() {
                        Some(v) => a.overrides.insert(s("id"), v),
                        None => a.overrides.remove(&s("id")),
                    };
                    self.store.save(&a)
                });
                if let Err(e) = r {
                    self.note("bad", e);
                }
                self.refresh(Some(&game));
            }
            "open_records" => {
                let d = self.store.root.join("records").join(&game);
                let _ = std::fs::create_dir_all(&d);
                let _ = std::process::Command::new("explorer.exe").arg(d).spawn();
            }
            _ => {}
        }
    }

    fn save_cfg(&self, c: &crate::store::Config, game: &str) {
        if let Err(e) = self.store.save_config(c) {
            self.note("bad", e);
        }
        self.refresh(Some(game));
    }
}

/// 자동 배율: 기준 크기(1440x820)보다 창이 크면 그만큼 키운다.
fn zoom_for(setting: u32, width: f64, height: f64) -> f64 {
    if setting > 0 {
        return setting as f64 / 100.0;
    }
    ((width / 1440.0).min(height / 820.0).clamp(1.0, 2.0) * 20.0).round() / 20.0
}

fn fatal(text: &str) -> ! {
    if let Some(d) = std::env::var_os("LOCALAPPDATA") {
        log(&PathBuf::from(d).join("GachaTracker"), &format!("실행 중단: {text}"));
    }
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("GachaTracker").set_description(text).show();
    std::process::exit(1)
}

pub fn run() {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let root = local.join("GachaTracker");
    // 0.2.0 까지는 이름이 GachaNote 였다. 처음 한 번만 기록을 복사해 오고, 옛 폴더는 그대로 둔다.
    if let Err(e) = crate::store::adopt(&local.join("GachaNote"), &root) {
        fatal(&format!("예전 버전의 기록을 옮기지 못했어요. 예전 기록은 그대로 있어요.\n{e}"));
    }
    let bin = root.join("runtime");
    let dll = bin.join("WebView2Loader.dll");
    if let Err(e) = std::fs::create_dir_all(&bin) {
        fatal(&format!("자료 폴더를 만들지 못했어요.\n{}\n{e}", root.display()));
    }
    log(&root, &format!("시작 {}", update::CURRENT));
    let hook_root = root.clone();
    std::panic::set_hook(Box::new(move |i| log(&hook_root, &format!("오류로 종료: {i}"))));
    // 내용이 다르면 항상 우리 것으로 되돌린다. 이미 떠 있는 앱이 쓰는 중이면 내용이 같아 건너뛴다.
    if std::fs::read(&dll).ok().as_deref() != Some(LOADER) {
        if let Err(e) = std::fs::write(&dll, LOADER) {
            fatal(&format!("실행에 필요한 파일을 만들지 못했어요.\n{e}"));
        }
    }
    if !webview2_com_sys::loader::init(&dll) {
        fatal("화면 구성 요소(WebView2Loader)를 불러오지 못했어요.\n백신이 막았는지 확인해 주세요.");
    }

    log(&root, &format!("WebView2 {}", wry::webview_version().unwrap_or_else(|e| format!("없음 ({e})"))));

    let event_loop = EventLoopBuilder::<Value>::with_user_event().build();
    let app = Arc::new(App { store: Store { root: root.clone() }, login: Login::default(), newer: Mutex::new(None), busy: AtomicBool::new(false), catalog_busy: AtomicBool::new(false), out: event_loop.create_proxy() });
    let window = WindowBuilder::new()
        .with_title("GachaTracker")
        .with_inner_size(LogicalSize::new(1120.0, 800.0))
        .with_min_inner_size(LogicalSize::new(780.0, 560.0))
        .with_background_color((20, 21, 23, 255))
        .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
        .build(&event_loop)
        .unwrap_or_else(|e| fatal(&format!("창을 만들지 못했어요.\n{e}")));

    let mut ctx = WebContext::new(Some(root.join("webview")));
    let data = root.join("data");
    let handler = app.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut ctx)
        // 화면과 그림을 앱 안에서만 쓰는 주소(http://gn.localhost)로 내보낸다
        .with_custom_protocol("gn".into(), move |_, req| {
            let path = req.uri().path();
            let (code, kind, body): (u16, &str, Cow<'static, [u8]>) = if path == "/" {
                (200, "text/html; charset=utf-8", HTML.as_bytes().into())
            } else {
                match catalog::image_path(&data, path, &game_ids()).and_then(|p| std::fs::read(p).ok()) {
                    Some(b) => (200, "image/png", b.into()),
                    None => (404, "text/plain", Cow::Borrowed(b"")),
                }
            };
            wry::http::Response::builder().status(code).header("Content-Type", kind).body(body).unwrap()
        })
        .with_url("gn://localhost/")
        .with_background_color((20, 21, 23, 255))
        .with_devtools(false)
        // 내장 화면 말고는 어디로도 이동하지 않는다
        .with_navigation_handler(|u| ["http://gn.localhost/", "gn://localhost/", "about:blank"].iter().any(|p| u.starts_with(p)))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |r| {
            if let Ok(v) = serde_json::from_str(r.body()) {
                handler.handle(v);
            }
        })
        .build(&window)
        .unwrap_or_else(|e| fatal(&format!(
            "화면을 띄우지 못했어요.\nMicrosoft Edge WebView2 런타임이 설치되어 있는지 확인해 주세요.\n\n{e}"
        )));

    let mut zoomed = 0.0;
    let mut fit = move |webview: &wry::WebView, window: &tao::window::Window, setting: u32| {
        let s = window.inner_size().to_logical::<f64>(window.scale_factor());
        let z = zoom_for(setting, s.width, s.height);
        // 최소화하면 크기가 0 으로 온다
        if s.width > 0.0 && z != zoomed && webview.zoom(z).is_ok() {
            zoomed = z;
        }
    };
    // 로그인 창. 앱 화면과 저장 폴더를 나눠서, 로그아웃하면 이 폴더만 지운다.
    let main_id = window.id();
    let login_root = root.clone();
    let mut login: Option<(WebView, tao::window::Window)> = None;
    let open_login = {
        let app = app.clone();
        move |target: &tao::event_loop::EventLoopWindowTarget<Value>| -> Result<(WebView, tao::window::Window), String> {
            let site = app.login.site.lock().unwrap().ok_or("사이트 없음")?;
            let window = WindowBuilder::new()
                .with_title(format!("로그인 - {}", site.origin.trim_start_matches("https://")))
                .with_inner_size(LogicalSize::new(560.0, 820.0))
                .with_visible(false)
                .with_window_icon(tao::window::Icon::from_resource(1, None).ok())
                .build(target)
                .map_err(|e| e.to_string())?;
            let mut ctx = WebContext::new(Some(login_root.join(site.dir)));
            let (a, b) = (app.clone(), app.clone());
            let view = WebViewBuilder::new_with_web_context(&mut ctx)
                .with_url(site.start)
                .with_devtools(false)
                .with_navigation_handler(|u| u.starts_with("https://") || u == "about:blank")
                .with_new_window_req_handler(|u, _| if u.starts_with("https://") { NewWindowResponse::Allow } else { NewWindowResponse::Deny })
                .with_on_page_load_handler(move |e, url| {
                    if matches!(e, PageLoadEvent::Finished) && same_site(&url, a.login.origin()) {
                        a.login.loaded.store(true, Ordering::SeqCst);
                    }
                })
                .with_ipc_handler(move |r| b.login.answer(&r.uri().to_string(), r.body()))
                .build(&window)
                .map_err(|e| e.to_string())?;
            Ok((view, window))
        }
    };

    let mut setting = app.store.config().zoom;
    fit(&webview, &window, setting);

    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(v) if v["type"] == "zoom" => {
                setting = app.store.config().zoom;
                fit(&webview, &window, setting);
            }
            Event::UserEvent(v) if v["type"].as_str().is_some_and(|t| t.starts_with("web_")) => match v["type"].as_str().unwrap() {
                "web_open" => {
                    login = None;
                    match open_login(target) {
                        Ok(l) => login = Some(l),
                        Err(e) => {
                            app.log(&format!("로그인 창 실패: {e}"));
                            app.login.end();
                        }
                    }
                }
                "web_get" => {
                    let site = *app.login.site.lock().unwrap();
                    if let (Some((view, _)), Some(site), Some(id), Some(path)) = (&login, site, v["id"].as_u64(), v["path"].as_str()) {
                        let _ = view.evaluate_script(&fetch_script(site, id, path));
                    }
                }
                "web_show" => {
                    if let Some((_, w)) = &login {
                        w.set_visible(v["on"] == true);
                        if v["on"] == true {
                            w.set_focus();
                        }
                    }
                }
                _ => login = None,
            },
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } if window_id != main_id => {
                app.login.end();
                login = None;
            }
            Event::WindowEvent { window_id, event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }, .. } if window_id == main_id => {
                fit(&webview, &window, setting);
            }
            Event::UserEvent(v) => {
                let _ = webview.evaluate_script(&format!("window.receive({v})"));
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
}
