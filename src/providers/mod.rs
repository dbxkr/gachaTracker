//! 게임 목록. 새 게임은 Provider 를 구현하고 all() 에 한 줄 넣으면 탭이 생긴다.
//!  - 호요버스 게임: hoyo::Hoyo 값을 하나 더 만들면 된다 (zzz.rs 참고)
//!  - 그 밖의 게임: 파일을 새로 만들어 Provider 를 직접 구현한다
use crate::model::*;
use crate::store::Store;
use std::collections::BTreeMap;
use std::path::PathBuf;

mod endfield;
mod hoyo;
mod hsr;
mod zzz;

/// 네트워크 요청. 테스트에서는 가짜로 바꿔 끼운다.
pub trait Http {
    /// 실패 메시지에는 주소를 넣지 않는다 (임시 키가 들어 있음).
    fn get(&self, url: &str) -> Result<String, String>;
    fn pause(&self, ms: u64);
}

pub struct Ctx<'a> {
    pub http: &'a dyn Http,
    pub store: &'a Store,
    /// 사용자가 고른 게임 폴더
    pub folder: Option<PathBuf>,
    /// 사용자 홈 (C:\Users\이름)
    pub home: PathBuf,
    /// 이미 있는 기록을 만나도 멈추지 않고 끝까지 받기
    pub full: bool,
    pub now: u64,
    pub progress: &'a dyn Fn(String),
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
}

/// 배너마다 확률이 오른 항목의 id. 자료 서버와 저장된 기록에서 모은 것.
pub type Ups = BTreeMap<String, String>;

static ALL: &[&dyn Provider] = &[&zzz::ZZZ, &hsr::HSR, &endfield::Endfield];

pub fn all() -> &'static [&'static dyn Provider] {
    ALL
}

pub fn find(id: &str) -> Option<&'static dyn Provider> {
    all().iter().copied().find(|p| p.game().id == id)
}
