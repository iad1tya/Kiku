include!(concat!(env!("OUT_DIR"), "/guides.rs"));

pub mod zh { include!(concat!(env!("OUT_DIR"), "/guides_zh.rs")); }

pub const ASSETS: &str = ".assets/guides/";

pub fn files(chinese: bool) -> Vec<(&'static str, &'static [u8])> {
    let (en, zh) = bundled();
    if !chinese { return en.to_vec(); }
    zh.iter().chain(en.iter().filter(|(n, _)| n.starts_with(".assets/"))).copied().collect()
}

type Files = Vec<(&'static str, &'static [u8])>;

static LATE: std::sync::OnceLock<(Files, Files)> = std::sync::OnceLock::new();
pub fn set_late(en: Files, zh: Files) { let _ = LATE.set((en, zh)); }
fn bundled() -> (&'static [(&'static str, &'static [u8])], &'static [(&'static str, &'static [u8])]) {
    LATE.get().map_or((FILES, zh::FILES), |(en, zh)| (en.as_slice(), zh.as_slice()))
}

pub fn folder_name(chinese: bool) -> &'static str { if chinese { "Kiku 指南" } else { "Kiku Guide" } }
