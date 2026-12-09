use super::api::{Library, Session, SignInMethod, Usage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudStatus {
    pub account: AccountState,

    pub usage: Option<Usage>,

    pub folders: Vec<FolderSync>,

    pub elsewhere: Vec<Library>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<Session>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in_error: Option<String>,

    #[serde(default)]
    pub deleted: Vec<super::api::DeletedLibrary>,

    #[serde(default)]
    pub export: Option<super::api::Export>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sign_ins: Vec<SignInMethod>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adding: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<SpaceView>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceView {
    #[serde(default)]
    pub space: Option<super::api::Space>,
    #[serde(default)]
    pub busy: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AccountState {
    #[default]
    SignedOut,

    SigningIn,
    SignedIn { email: String, name: String, picture: Option<String> },

    Expired { email: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSync {

    pub key: String,
    pub name: String,

    pub library: Option<String>,
    pub state: SyncState,

    pub conflicts: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SyncState {

    #[default]
    Off,

    Synced { at: u64 },

    Syncing { phase: Phase, done: u64, total: u64, bytes: Option<(u64, u64)> },

    Offline,

    Paused { done: u64, total: u64 },

    Attention(Reason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase { Checking, Uploading, Downloading, FirstUpload, FirstDownload }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Reason {

    QuotaFull,

    TooLarge { files: Vec<(String, u64)> },

    BadNames { files: Vec<String> },

    SignIn,

    Upgrade,

    FirstChoice,

    LibraryGone,

    OtherSync,

    LocalOnly,

    Local { message: String },

    Other { message: String },
}
