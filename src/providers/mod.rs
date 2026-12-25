//! 게임 목록. 새 게임은 Provider 를 구현하고 all() 에 한 줄 넣으면 탭이 생긴다.
//!  - 호요버스 게임: hoyo::Hoyo 값을 하나 더 만들면 된다 (zzz.rs 참고)
//!  - 그 밖의 게임: 파일을 새로 만들어 Provider 를 직접 구현한다
use crate::model::*;
use crate::store::Store;
use std::collections::BTreeMap;
use std::path::PathBuf;

mod arknights;
mod endfield;
mod hoyo;
mod hoyolab;
mod hsr;
mod zzz;

/// 네트워크 요청. 테스트에서는 가짜로 바꿔 끼운다.
pub trait Http {
    /// 실패 메시지에는 주소를 넣지 않는다 (임시 키가 들어 있음).
    fn get(&self, url: &str) -> Result<String, String>;
    fn pause(&self, ms: u64);
}

/// 로그인 창으로 여는 사이트
#[derive(Debug, PartialEq)]
pub struct Site {
    /// 처음 여는 주소
    pub start: &'static str,
    pub origin: &'static str,
    /// 이 창에서 조회해도 되는 다른 주소
    pub apis: &'static [&'static str],
    /// 로그인 상태를 두는 폴더 이름. 로그아웃하면 이 폴더만 지운다
    pub dir: &'static str,
    /// 로그아웃 메뉴 이름
    pub logout: &'static str,
}

/// 로그인이 필요한 사이트를 여는 창. 요청은 그 창 안에서 나가고, 앱은 답만 받는다.
pub trait Web {
    /// 창을 숨긴 채로 연다.
    fn open(&self, site: &'static Site) -> Result<(), String>;
    /// "/" 로 시작하면 그 사이트 안의 주소, 아니면 `Site::apis` 에 있는 주소를 조회한다.
    fn get(&self, path: &str) -> Result<String, String>;
    fn show(&self);
    fn hide(&self);
    fn close(&self);
    /// 사용자가 창을 닫았는가
    fn closed(&self) -> bool;
}

pub struct Ctx<'a> {
    pub http: &'a dyn Http,
    pub web: &'a dyn Web,
    pub store: &'a Store,
    /// 사용자가 고른 게임 폴더
    pub folder: Option<PathBuf>,
    /// 사용자 홈 (C:\Users\이름)
    pub home: PathBuf,
    /// 이미 있는 기록을 만나도 멈추지 않고 끝까지 받기
    pub full: bool,
    pub now: u64,
    pub progress: &'a dyn Fn(String),
    /// 문제 알리기용 로그. 키, UID, 기록 내용은 넘기지 않는다
    pub log: &'a dyn Fn(&str),
}

#[derive(Debug, PartialEq)]
pub struct Done {
    pub uid: String,
    pub added: usize,
    pub warning: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Fail {
    /// 게임 폴더를 못 찾음 -> 폴더 고르기 안내
    NoGame(String),
    /// 게임에서 기록 화면을 다시 열어야 함
    NeedOpen(String),
    Other(String),
}

impl From<String> for Fail {
    fn from(s: String) -> Self {
        Fail::Other(s)
    }
}

pub trait Provider: Sync {
    fn game(&self) -> &'static Game;
    /// 기록을 받아 저장소에 합친다.
    fn collect(&self, ctx: &Ctx) -> Result<Done, Fail>;
    /// 픽업 채널에서 나온 최고 등급이 픽업이었나. 알 수 없으면 None
    fn featured(&self, pool: &str, pull: &Pull, ups: &Ups) -> Option<bool>;
    /// 계정 목록에 보일 이름
    fn account_label(&self, uid: &str) -> String {
        format!("UID {uid}")
    }
    /// 로그인 창을 쓰는 게임이면 그 사이트
    fn site(&self) -> Option<&'static Site> {
        None
    }
    /// 조회 기간이 지난 옛 기록을 다른 곳에서 채울 수 있으면, 그 메뉴 이름
    fn past_label(&self) -> Option<&'static str> {
        None
    }
    /// 옛 기록을 채우고 결과를 알리는 글을 돌려준다.
    fn past(&self, _ctx: &Ctx, _uid: &str) -> Result<String, String> {
        Err("이 게임은 옛 기록 채우기를 지원하지 않아요.".into())
    }
    /// 다른 곳에서 만든 백업을 읽을 수 있으면, 그 메뉴 이름
    fn import_label(&self) -> Option<&'static str> {
        None
    }
    fn import(&self, _store: &Store, _uid: &str, _raw: &[u8]) -> Result<usize, String> {
        Err("이 게임은 백업 불러오기를 지원하지 않아요.".into())
    }
}

/// 배너마다 확률이 오른 항목의 id. 자료 서버와 저장된 기록에서 모은 것.
pub type Ups = BTreeMap<String, String>;

static ALL: &[&dyn Provider] = &[&zzz::ZZZ, &hsr::HSR, &endfield::Endfield, &arknights::Arknights];

pub fn all() -> &'static [&'static dyn Provider] {
    ALL
}

pub fn find(id: &str) -> Option<&'static dyn Provider> {
    all().iter().copied().find(|p| p.game().id == id)
}

/// 유닉스 초를 "YYYY-MM-DD HH:MM:SS" 로
fn clock(unix: u64, zone: i64) -> String {
    let s = unix as i64 + zone * 3600;
    let (days, t) = (s.div_euclid(86400), s.rem_euclid(86400));
    let z = days + 719468;
    let (era, doe) = (z.div_euclid(146097), z.rem_euclid(146097));
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}-{m:02}-{:02} {:02}:{:02}:{:02}", doy - (153 * mp + 2) / 5 + 1, t / 3600, t / 60 % 60, t % 60)
}

#[cfg(test)]
pub struct NoWeb;
#[cfg(test)]
impl Web for NoWeb {
    fn open(&self, _: &'static Site) -> Result<(), String> { unreachable!() }
    fn get(&self, _: &str) -> Result<String, String> { unreachable!() }
    fn show(&self) {}
    fn hide(&self) {}
    fn close(&self) {}
    fn closed(&self) -> bool { false }
}
