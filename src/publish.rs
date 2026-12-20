//! 1-Click "Kiku Publish" modal dialog:
//! Exports any folder to a static HTML site (`fdl_core::publish`) and deploys it
//! to Cloudflare Workers Static Assets (`npx wrangler deploy`) in a single click.
//! Saves the Cloudflare API token once so subsequent publishes need zero setup.

use crate::app::Workspace;
use crate::design::{Button, ButtonSize, Field, FieldSize, Spinner, color, geo};
use crate::input::TextField;
use crate::l10n::tr;
use crate::theme::Theme;
use crate::ui::icon;
use fdl_core::publish::{CloudflareWorker, PublishOptions, PublishStats, TokenStatus};
use gpui::{prelude::FluentBuilder, *};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Default)]
struct CfRemoteState {
    loading: bool,
    loaded_token: Option<String>,
    workers: Vec<CloudflareWorker>,
    error: Option<String>,
    busy_worker: Option<String>,
    verifying: bool,
    verified_token: Option<String>,
    token_status: Option<TokenStatus>,
}

static CF_REMOTE: Mutex<CfRemoteState> = Mutex::new(CfRemoteState {
    loading: false,
    loaded_token: None,
    workers: Vec::new(),
    error: None,
    busy_worker: None,
    verifying: false,
    verified_token: None,
    token_status: None,
});

pub struct PublishDialog {
    pub folder_key: Option<String>,
    pub folder_rel: Option<String>,
    pub title: String,
    pub out_dir: PathBuf,
    pub token_field: Entity<TextField>,
    pub slug_field: Entity<TextField>,
    pub passcode_field: Entity<TextField>,
    pub existing_passcode_hash: Option<String>,
    pub noindex: bool,
    pub default_theme: String,
    pub auto_republish: bool,
    pub show_advanced: bool,
    pub has_saved_token: bool,
    pub editing_token: bool,
    pub busy: bool,
    pub stats: Option<PublishStats>,
    pub deployed_url: Option<String>,
    pub status: Option<String>,
    pub error: Option<String>,
}

fn token_path() -> PathBuf {
    fdl_core::store::Store::settings_dir().join("publish_token")
}

fn registry_path() -> PathBuf {
    fdl_core::store::Store::settings_dir().join("published.json")
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PublishedSite {
    pub title: String,
    pub out_dir: String,
    pub worker_name: String,
    pub url: Option<String>,
    pub pages: usize,
    pub assets: usize,
    pub updated_at: u64,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub custom_domain: Option<String>,
    #[serde(default)]
    pub has_passcode: bool,
    #[serde(default)]
    pub passcode_hash: Option<String>,
    #[serde(default)]
    pub noindex: bool,
    #[serde(default)]
    pub default_theme: String,
    #[serde(default)]
    pub auto_republish: bool,
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return String::new();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    if (bytes as f64) >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else if (bytes as f64) >= KB {
        format!("{:.0} KB", bytes as f64 / KB)
    } else {
        format!("{bytes} B")
    }
}

fn format_updated_at(ts: u64) -> String {
    if ts == 0 {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let diff = now.saturating_sub(ts);
    if diff < 60 {
        tr("刚刚", "just now").to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

fn load_registry() -> Vec<PublishedSite> {
    std::fs::read_to_string(registry_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<PublishedSite>>(&s).ok())
        .unwrap_or_default()
}

fn save_registry(list: &[PublishedSite]) {
    let p = registry_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let _ = std::fs::write(p, json);
    }
}

fn worker_name_for(title: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    if slug.is_empty() { "kiku-publish".to_string() } else { format!("kiku-{slug}") }
}

#[allow(clippy::too_many_arguments)]
fn record_published_site(
    title: &str,
    out_dir: &std::path::Path,
    url: Option<String>,
    stats: &PublishStats,
    opts: &PublishOptions,
    auto_republish: bool,
) {
    let out_str = out_dir.to_string_lossy().into_owned();
    let mut list = load_registry();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let worker_name = read_worker_name_from_wrangler(out_dir)
        .or_else(|| opts.slug.clone().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| worker_name_for(title));
    let has_passcode = opts.passcode.as_deref().is_some_and(|p| !p.trim().is_empty())
        || opts.passcode_hash.as_deref().is_some_and(|h| !h.trim().is_empty());
    let passcode_hash = opts
        .passcode
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(fdl_core::publish::sha256_hex)
        .or_else(|| opts.passcode_hash.clone());
    if let Some(existing) = list.iter_mut().find(|s| s.out_dir == out_str) {
        existing.title = title.to_string();
        existing.worker_name = worker_name;
        if url.is_some() {
            existing.url = url;
        }
        existing.pages = stats.pages;
        existing.assets = stats.assets;
        existing.total_bytes = stats.total_bytes;
        existing.slug = opts.slug.clone().filter(|s| !s.is_empty());
        existing.custom_domain = None;
        existing.has_passcode = has_passcode;
        existing.passcode_hash = passcode_hash;
        existing.noindex = opts.noindex;
        existing.default_theme = opts.default_theme.clone();
        existing.auto_republish = auto_republish;
        existing.updated_at = now;
    } else {
        list.push(PublishedSite {
            title: title.to_string(),
            out_dir: out_str,
            worker_name,
            url,
            pages: stats.pages,
            assets: stats.assets,
            updated_at: now,
            total_bytes: stats.total_bytes,
            slug: opts.slug.clone().filter(|s| !s.is_empty()),
            custom_domain: None,
            has_passcode,
            passcode_hash,
            noindex: opts.noindex,
            default_theme: opts.default_theme.clone(),
            auto_republish,
        });
    }
    save_registry(&list);
}

fn read_worker_name_from_wrangler(out_dir: &std::path::Path) -> Option<String> {
    let raw = std::fs::read_to_string(out_dir.join("wrangler.jsonc")).ok()?;
    let val = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    val.get("name")?.as_str().map(str::to_string)
}

pub fn list_published_sites() -> Vec<PublishedSite> {
    let mut list: Vec<PublishedSite> = load_registry()
        .into_iter()
        .filter(|s| std::path::Path::new(&s.out_dir).exists() || s.url.is_some())
        .collect();
    let root = dirs::document_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Kiku Published");
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let out_str = p.to_string_lossy().into_owned();
            if list.iter().any(|s| s.out_dir == out_str) {
                continue;
            }
            let has_pub = p.join("public/index.html").is_file() || p.join("wrangler.jsonc").is_file();
            if !has_pub {
                continue;
            }
            let dir_name = p.file_name().and_then(|n| n.to_str()).unwrap_or("site").to_string();
            let worker_name = read_worker_name_from_wrangler(&p).unwrap_or_else(|| worker_name_for(&dir_name));
            let pages = std::fs::read_dir(p.join("public"))
                .ok()
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("html") && e.file_name() != "index.html")
                        .count()
                })
                .unwrap_or(0);
            list.push(PublishedSite {
                title: dir_name,
                out_dir: out_str,
                worker_name,
                url: None,
                pages,
                assets: 0,
                updated_at: 0,
                total_bytes: 0,
                slug: None,
                custom_domain: None,
                has_passcode: false,
                passcode_hash: None,
                noindex: false,
                default_theme: "auto".to_string(),
                auto_republish: false,
            });
        }
    }
    list.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.title.cmp(&b.title)));
    list
}

fn load_saved_token() -> String {
    if let Ok(t) = std::fs::read_to_string(token_path()) {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return t;
        }
    }
    fdl_core::remote::cloud::local::Home::new()
        .cloudflare_token()
        .unwrap_or_default()
}

fn save_token(token: &str) {
    let t = token.trim();
    if t.is_empty() {
        return;
    }
    let p = token_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if std::fs::write(&p, t.as_bytes()).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
        }
    }
}

fn find_npx() -> Option<(PathBuf, String)> {
    let bin_name = if cfg!(windows) { "npx.cmd" } else { "npx" };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path_os) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_os));
    }
    #[cfg(not(windows))]
    {
        for p in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
            dirs.push(PathBuf::from(p));
        }
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".volta/bin"));
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".fnm/aliases/default/bin"));
            let nvm = home.join(".nvm/versions/node");
            if let Ok(entries) = std::fs::read_dir(&nvm) {
                let mut vers: Vec<PathBuf> = entries.flatten().map(|e| e.path().join("bin")).collect();
                vers.sort();
                vers.reverse();
                dirs.extend(vers);
            }
        }
    }
    for d in &dirs {
        let cand = d.join(bin_name);
        if cand.is_file() {
            let mut merged: Vec<PathBuf> = vec![d.clone()];
            for p in &dirs {
                if p != d && !merged.contains(p) {
                    merged.push(p.clone());
                }
            }
            let joined = std::env::join_paths(merged).ok()?.to_string_lossy().into_owned();
            return Some((cand, joined));
        }
    }
    None
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for ch in chars.by_ref() {
                if ch.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn friendly_deploy_error(raw: &str) -> String {
    if raw.contains("CLOUDFLARE_API_TOKEN") || raw.contains("non-interactive") {
        return tr(
            "需要 Cloudflare API 令牌。请在上方粘贴令牌（仅需一次，会自动保存）或点击「获取令牌」。",
            "Cloudflare API Token is required. Paste your token above (saved automatically for future publishes) or click Get Token.",
        )
        .into();
    }
    if raw.contains("Authentication error") || raw.contains("code: 10000") || raw.contains("Invalid API Token") {
        return tr(
            "Cloudflare 未接受此令牌，请检查权限或点击「获取令牌」重新生成。",
            "Cloudflare rejected this API token. Check its permissions or click Get Token to create a new one.",
        )
        .into();
    }
    let cleaned: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && !l.starts_with("🪵")
                && !l.contains(".wrangler/logs")
                && !l.starts_with("Set WRANGLER_HIDE_BANNER")
        })
        .take(3)
        .collect();
    if cleaned.is_empty() {
        tr("部署失败，请检查网络连接或 Cloudflare 令牌。", "Deployment failed. Check your network connection or Cloudflare token.").into()
    } else {
        cleaned.join(" ")
    }
}

impl Workspace {
    pub(crate) fn open_publish_dialog(
        &mut self,
        folder_key: Option<String>,
        folder_rel: Option<String>,
        title: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slug: String = title
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        let out_dir = dirs::document_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Kiku Published")
            .join(if slug.is_empty() { "site".to_string() } else { slug });
        let saved_token = load_saved_token();
        let has_saved_token = !saved_token.is_empty();
        let token_field = cx.new(|cx| {
            let mut tf = TextField::new(
                tr("粘贴 Cloudflare API 令牌（仅需一次）", "Paste Cloudflare API Token (saved once)"),
                cx,
            );
            if has_saved_token {
                tf.set_text(&saved_token, cx);
            }
            tf
        });
        let existing = list_published_sites()
            .into_iter()
            .find(|s| s.out_dir == out_dir.to_string_lossy().as_ref());
        let default_slug = existing
            .as_ref()
            .and_then(|s| s.slug.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| worker_name_for(&title));
        let existing_passcode_hash = existing
            .as_ref()
            .and_then(|s| s.passcode_hash.clone());
        let noindex = existing.as_ref().is_some_and(|s| s.noindex);
        let default_theme = existing
            .as_ref()
            .map(|s| s.default_theme.clone())
            .filter(|t| t == "light" || t == "dark" || t == "auto")
            .unwrap_or_else(|| "auto".to_string());
        let auto_republish = existing.as_ref().is_some_and(|s| s.auto_republish);

        let slug_field = cx.new(|cx| {
            let mut tf = TextField::new("kiku-my-notes", cx);
            tf.set_text(&default_slug, cx);
            tf
        });
        let passcode_placeholder = if existing_passcode_hash.is_some() {
            "Passcode active (enter new to change)"
        } else {
            "Leave empty for public access"
        };
        let passcode_field = cx.new(|cx| {
            TextField::new(passcode_placeholder, cx)
        });

        let (stats, deployed_url, status) = match existing {
            Some(s) if s.url.is_some() => {
                let sz = format_bytes(s.total_bytes);
                let tail = if sz.is_empty() { String::new() } else { format!(" · {sz}") };
                (
                    Some(PublishStats {
                        pages: s.pages,
                        assets: s.assets,
                        skipped_assets: 0,
                        total_bytes: s.total_bytes,
                        out_dir: out_dir.clone(),
                    }),
                    s.url,
                    Some(format!(
                        "{} · {} pages, {} assets{tail}",
                        tr("已发布到 Cloudflare", "Published to Cloudflare"),
                        s.pages,
                        s.assets
                    )),
                )
            }
            _ => (None, None, None),
        };
        self.publish_dlg = Some(PublishDialog {
            folder_key,
            folder_rel,
            title,
            out_dir,
            token_field,
            slug_field,
            passcode_field,
            existing_passcode_hash,
            noindex,
            default_theme,
            auto_republish,
            show_advanced: false,
            has_saved_token,
            editing_token: !has_saved_token,
            busy: false,
            stats,
            deployed_url,
            status,
            error: None,
        });
        cx.notify();
    }

    pub(crate) fn run_publish(&mut self, deploy_cf: bool, cx: &mut Context<Self>) {
        let Some(dlg) = &mut self.publish_dlg else { return };
        let out_dir = dlg.out_dir.clone();
        let title = dlg.title.clone();
        let rel = dlg.folder_rel.clone();
        let folder_key = dlg.folder_key.clone();
        let token = dlg.token_field.read(cx).text.trim().to_string();
        let slug = dlg.slug_field.read(cx).text.trim().to_string();
        let passcode = dlg.passcode_field.read(cx).text.trim().to_string();
        let auto_republish = dlg.auto_republish;
        let opts = PublishOptions {
            slug: (!slug.is_empty()).then_some(slug),
            custom_domain: None,
            passcode: (!passcode.is_empty()).then_some(passcode),
            passcode_hash: dlg.existing_passcode_hash.clone(),
            noindex: dlg.noindex,
            default_theme: dlg.default_theme.clone(),
        };

        if deploy_cf && !token.is_empty() {
            save_token(&token);
            dlg.has_saved_token = true;
            dlg.editing_token = false;
        }

        dlg.busy = true;
        dlg.error = None;
        dlg.deployed_url = None;
        dlg.status = Some(if deploy_cf {
            tr("正在导出并部署到 Cloudflare…", "Exporting and deploying to Cloudflare…").into()
        } else {
            tr("正在导出静态站点…", "Exporting static site…").into()
        });
        cx.notify();

        let store_dir = folder_key
            .as_deref()
            .and_then(|k| self.store.top_path(k))
            .or_else(|| self.store.active_top().and_then(|k| self.store.top_path(&k)))
            .or_else(|| self.store.top_dirs().into_iter().next())
            .unwrap_or_else(|| PathBuf::from("."));

        let opts_bg = opts.clone();
        let task = cx.background_executor().spawn(async move {
            let mut s = fdl_core::store::Store::open_at(store_dir)?;
            let stats = fdl_core::publish::publish_folder_with_options(&mut s, rel.as_deref(), &out_dir, &title, &opts_bg)?;
            if !deploy_cf {
                return Ok((stats, None));
            }
            let Some((npx_bin, path_env)) = find_npx() else {
                return Err(anyhow::anyhow!("{}", tr(
                    "未找到 Node.js / npx，请先安装 Node.js（例如 brew install node）后再发布到 Cloudflare。",
                    "Node.js / npx was not found. Install Node.js (e.g. brew install node) to publish to Cloudflare.",
                )));
            };
            let mut cmd = std::process::Command::new(&npx_bin);
            cmd.args(["--yes", "wrangler", "deploy"])
                .env("PATH", &path_env)
                .env("WRANGLER_HIDE_BANNER", "true")
                .env("NO_COLOR", "1")
                .current_dir(&out_dir);
            if !token.is_empty() {
                cmd.env("CLOUDFLARE_API_TOKEN", &token);
            }
            let out = cmd.output()?;
            if out.status.success() {
                let stdout = strip_ansi(&String::from_utf8_lossy(&out.stdout));
                let url = stdout
                    .split_whitespace()
                    .find(|w| w.starts_with("https://") && w.contains("workers.dev"))
                    .or_else(|| stdout.split_whitespace().find(|w| w.starts_with("https://")))
                    .map(|u| u.trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/' && c != '-' && c != '.').to_string());
                Ok((stats, url))
            } else {
                let err_raw = strip_ansi(&String::from_utf8_lossy(&out.stderr));
                let out_raw = strip_ansi(&String::from_utf8_lossy(&out.stdout));
                let msg = if err_raw.trim().is_empty() { out_raw } else { err_raw };
                Err(anyhow::anyhow!("{}", friendly_deploy_error(&msg)))
            }
        });

        let title_for_reg = dlg.title.clone();
        let out_for_reg = dlg.out_dir.clone();
        cx.spawn(async move |w, cx| {
            let res = task.await;
            let _ = w.update(cx, |w, cx| {
                if let Some(dlg) = &mut w.publish_dlg {
                    dlg.busy = false;
                    match res {
                        Ok((st, Some(url))) => {
                            record_published_site(&title_for_reg, &out_for_reg, Some(url.clone()), &st, &opts, auto_republish);
                            let sz = format_bytes(st.total_bytes);
                            let cached = if st.skipped_assets > 0 { format!(" ({} cached)", st.skipped_assets) } else { String::new() };
                            let tail = if sz.is_empty() { String::new() } else { format!(" · {sz}") };
                            dlg.status = Some(format!(
                                "{} · {} pages, {} assets{cached}{tail}",
                                tr("已发布到 Cloudflare", "Published to Cloudflare"),
                                st.pages,
                                st.assets
                            ));
                            dlg.deployed_url = Some(url);
                            dlg.stats = Some(st);
                        }
                        Ok((st, None)) => {
                            record_published_site(&title_for_reg, &out_for_reg, None, &st, &opts, auto_republish);
                            let sz = format_bytes(st.total_bytes);
                            let cached = if st.skipped_assets > 0 { format!(" ({} cached)", st.skipped_assets) } else { String::new() };
                            let tail = if sz.is_empty() { String::new() } else { format!(" · {sz}") };
                            dlg.status = Some(format!(
                                "{} · {} pages, {} assets{cached}{tail}",
                                tr("静态站点已就绪", "Static site ready"),
                                st.pages,
                                st.assets
                            ));
                            dlg.stats = Some(st);
                        }
                        Err(e) => {
                            dlg.status = None;
                            dlg.error = Some(e.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn render_publish_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dlg = self.publish_dlg.as_ref()?;
        let g = geo();
        let index_path = dlg.stats.as_ref().map(|s| s.out_dir.join("public/index.html"));
        let out_path = dlg.stats.as_ref().map(|s| s.out_dir.clone());
        let live_url = dlg.deployed_url.clone();
        let folder_display = dlg.out_dir.to_string_lossy().into_owned();

        Some(
            div()
                .id("publish-modal-scrim")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000080))
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, cx.listener(|w, _, _, cx| {
                    w.publish_dlg = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("publish-modal-card")
                        .w(px(520.))
                        .max_w(px(520.))
                        .p(px(20.))
                        .rounded(px(g.field_r + 4.))
                        .bg(Theme::bg_body())
                        .border_1()
                        .border_color(color::border())
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(icon("globe", 16., color::primary()))
                                        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child(format!("{} — {}", tr("发布站点", "Kiku Publish"), dlg.title))),
                                )
                                .child(
                                    div()
                                        .id("publish-close")
                                        .p(px(5.))
                                        .rounded(px(6.))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(color::muted()))
                                        .child(icon("x", 14., color::muted_foreground()))
                                        .on_click(cx.listener(|w, _, _, cx| {
                                            w.publish_dlg = None;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .text_color(color::muted_foreground())
                                .child(tr("一键将此文件夹发布为在线网站（含搜索、反向链接、画板与数据库）。", "Publish this folder as a live site in one click — notes, whiteboards, databases, and backlinks included.")),
                        )
                        .when(dlg.has_saved_token && !dlg.editing_token, |d| {
                            d.child(
                                div()
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(g.field_r))
                                    .bg(color::muted())
                                    .border_1()
                                    .border_color(color::border())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(icon("check", 14., color::primary()))
                                            .child(div().text_size(px(12.)).text_color(color::foreground()).child(tr("Cloudflare 令牌已保存", "Cloudflare Token saved"))),
                                    )
                                    .child(
                                        Button::ghost("pub-change-token")
                                            .sized(ButtonSize::Xs)
                                            .label(tr("更换", "Change"))
                                            .on_click(cx.listener(|w, _, _, cx| {
                                                if let Some(d) = &mut w.publish_dlg {
                                                    d.editing_token = true;
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            )
                        })
                        .when(dlg.editing_token || !dlg.has_saved_token, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                Field::new("publish-token-field")
                                                    .sized(FieldSize::Default)
                                                    .child(div().flex_1().min_w_0().child(dlg.token_field.clone())),
                                            ),
                                    )
                                    .child(
                                        Button::outline("pub-get-token")
                                            .sized(ButtonSize::Sm)
                                            .label(tr("获取令牌", "Get Token"))
                                            .on_click(cx.listener(|_, _, _, cx| {
                                                crate::urls::open(cx, "https://dash.cloudflare.com/profile/api-tokens");
                                            })),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(g.field_r))
                                .bg(color::muted())
                                .border_1()
                                .border_color(color::border())
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(div().text_size(px(10.5)).text_color(color::muted_foreground()).child(tr("导出路径", "Output folder")))
                                        .child(div().text_size(px(11.5)).text_color(color::foreground()).truncate().child(folder_display)),
                                )
                                .child(
                                    Button::outline("pub-toggle-options")
                                        .sized(ButtonSize::Sm)
                                        .label(if dlg.show_advanced {
                                            tr("隐藏选项", "Hide Options")
                                        } else {
                                            tr("发布选项", "Options")
                                        })
                                        .on_click(cx.listener(|w, _, _, cx| {
                                            if let Some(d) = &mut w.publish_dlg {
                                                d.show_advanced = !d.show_advanced;
                                            }
                                            cx.notify();
                                        })),
                                ),
                        )
                        .when(dlg.show_advanced, |d| {
                            let cur_theme = dlg.default_theme.clone();
                            let noindex = dlg.noindex;
                            let auto_rep = dlg.auto_republish;
                            let has_pass = dlg.existing_passcode_hash.is_some();
                            d.child(
                                div()
                                    .p(px(12.))
                                    .rounded(px(g.field_r))
                                    .bg(color::muted())
                                    .border_1()
                                    .border_color(color::border())
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.))
                                            .child(div().text_size(px(11.)).text_color(color::muted_foreground()).child(tr("Worker 名称", "Worker slug")))
                                            .child(Field::new("pub-slug-field").sized(FieldSize::Sm).child(div().flex_1().min_w_0().child(dlg.slug_field.clone()))),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(div().text_size(px(11.)).text_color(color::muted_foreground()).child(tr("访问密码（可选，以 SHA-256 哈希保护）", "Passcode (optional, protected via SHA-256 hash)")))
                                                    .when(has_pass, |r| {
                                                        r.child(
                                                            Button::ghost("pub-clear-pass")
                                                                .sized(ButtonSize::Xs)
                                                                .label(tr("移除密码", "Remove passcode"))
                                                                .on_click(cx.listener(|w, _, _, cx| {
                                                                    if let Some(d) = &mut w.publish_dlg {
                                                                        d.existing_passcode_hash = None;
                                                                    }
                                                                    cx.notify();
                                                                })),
                                                        )
                                                    }),
                                            )
                                            .child(Field::new("pub-passcode-field").sized(FieldSize::Sm).child(div().flex_1().min_w_0().child(dlg.passcode_field.clone()))),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.))
                                            .child(div().text_size(px(11.5)).text_color(color::foreground()).child(tr("默认主题", "Default theme")))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.))
                                                    .children(["auto", "light", "dark"].into_iter().map(|t| {
                                                        let selected = cur_theme == t;
                                                        let label = match t {
                                                            "light" => tr("浅色", "Light"),
                                                            "dark" => tr("深色", "Dark"),
                                                            _ => tr("自动", "Auto"),
                                                        };
                                                        let t_owned = t.to_string();
                                                        let btn = if selected {
                                                            Button::primary(SharedString::from(format!("pub-theme-{t}")))
                                                        } else {
                                                            Button::outline(SharedString::from(format!("pub-theme-{t}")))
                                                        };
                                                        btn.sized(ButtonSize::Xs)
                                                            .label(label)
                                                            .on_click(cx.listener(move |w, _, _, cx| {
                                                                if let Some(d) = &mut w.publish_dlg {
                                                                    d.default_theme = t_owned.clone();
                                                                }
                                                                cx.notify();
                                                            }))
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(div().text_size(px(11.5)).text_color(color::foreground()).child(tr("对搜索引擎隐藏 (noindex & robots.txt)", "Hide from search engines (noindex & robots.txt)")))
                                            .child(
                                                crate::design::rows::switch("pub-noindex-sw", noindex)
                                                    .on_click(cx.listener(|w, _, _, cx| {
                                                        if let Some(d) = &mut w.publish_dlg {
                                                            d.noindex = !d.noindex;
                                                        }
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(div().text_size(px(11.5)).text_color(color::foreground()).child(tr("保持在线同步（保存时自动重新发布）", "Keep live in sync (auto-republish on save)")))
                                            .child(
                                                crate::design::rows::switch("pub-autorep-sw", auto_rep)
                                                    .on_click(cx.listener(|w, _, _, cx| {
                                                        if let Some(d) = &mut w.publish_dlg {
                                                            d.auto_republish = !d.auto_republish;
                                                        }
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                        })
                        .when(dlg.busy || dlg.stats.is_some() || dlg.status.is_some(), |d| {
                            let qr_url = (!dlg.busy && dlg.stats.is_some()).then(|| live_url.clone()).flatten();
                            d.child(
                                div()
                                    .p(px(14.))
                                    .rounded(px(g.field_r))
                                    .bg(color::muted())
                                    .border_1()
                                    .border_color(color::border())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(16.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.))
                                            .when_some(dlg.status.clone(), |c, st| {
                                                c.child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(8.))
                                                        .when(dlg.busy, |r| r.child(Spinner::new(13.).id("pub-spin")))
                                                        .child(
                                                            div()
                                                                .text_size(px(12.5))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(color::foreground())
                                                                .child(st),
                                                        ),
                                                )
                                            })
                                            .when(dlg.busy, |col| {
                                                col.child(
                                                    div()
                                                        .pl(px(21.))
                                                        .text_size(px(11.5))
                                                        .text_color(color::muted_foreground())
                                                        .child(tr("正在生成静态页面并上传资源，请稍候…", "Generating static pages and uploading assets…")),
                                                )
                                            })
                                            .when_some(live_url.clone(), |col, u| {
                                                col.child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(color::muted_foreground())
                                                        .truncate()
                                                        .child(u),
                                                )
                                            })
                                            .when(!dlg.busy && dlg.stats.is_some(), |col| {
                                                col.child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .gap(px(8.))
                                                        .pt(px(2.))
                                                        .when_some(live_url.clone(), |r, u| {
                                                            r.child(Button::primary("pub-live-url").sized(ButtonSize::Xs).label(tr("打开网站", "Open Live Site")).on_click(cx.listener(move |_, _, _, cx| {
                                                                crate::urls::open(cx, &u);
                                                            })))
                                                        })
                                                        .when_some(index_path.clone(), |r, p| {
                                                            r.child(Button::outline("pub-preview").sized(ButtonSize::Xs).label(tr("本地预览", "Preview Local")).on_click(cx.listener(move |_, _, _, cx| {
                                                                cx.open_with_system(&p);
                                                            })))
                                                        })
                                                        .when_some(out_path.clone(), |r, p| {
                                                            r.child(Button::outline("pub-reveal").sized(ButtonSize::Xs).label(tr("打开目录", "Reveal Folder")).on_click(cx.listener(move |_, _, _, cx| {
                                                                cx.reveal_path(&p);
                                                            })))
                                                        }),
                                                )
                                            }),
                                    )
                                    .when_some(qr_url, |row, u| {
                                        row.child(
                                            div()
                                                .flex_none()
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .gap(px(4.))
                                                .child(
                                                    div()
                                                        .p(px(5.))
                                                        .rounded(px(6.))
                                                        .bg(rgb(0xffffff))
                                                        .child(crate::cloud::ui::own::qr(&u, 2.)),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.))
                                                        .text_color(color::muted_foreground())
                                                        .child(tr("扫码访问", "Scan on phone")),
                                                ),
                                        )
                                    }),
                            )
                        })
                        .when_some(dlg.error.clone(), |d, err| {
                            d.child(
                                div()
                                    .p(px(12.))
                                    .rounded(px(g.field_r))
                                    .bg(color::muted())
                                    .border_1()
                                    .border_color(color::border())
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(color::destructive()).child(tr("发布未成功", "Couldn’t publish")))
                                    .child(div().text_size(px(12.)).text_color(color::muted_foreground()).child(err)),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(8.))
                                .pt(px(2.))
                                .child(
                                    Button::outline("pub-export")
                                        .sized(ButtonSize::Sm)
                                        .disabled(dlg.busy)
                                        .label(tr("仅导出本地", "Export Local"))
                                        .on_click(cx.listener(|w, _, _, cx| w.run_publish(false, cx))),
                                )
                                .child(
                                    Button::primary("pub-deploy")
                                        .sized(ButtonSize::Sm)
                                        .disabled(dlg.busy)
                                        .label(if dlg.busy {
                                            tr("发布中…", "Publishing…")
                                        } else if live_url.is_some() {
                                            tr("重新发布", "Republish")
                                        } else {
                                            tr("一键发布到 Cloudflare", "Publish to Cloudflare")
                                        })
                                        .on_click(cx.listener(|w, _, _, cx| w.run_publish(true, cx))),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn remove_published_local(&mut self, out_dir: String, cx: &mut Context<Self>) {
        let p = PathBuf::from(&out_dir);
        if p.exists() {
            let _ = std::fs::remove_dir_all(&p);
        }
        let mut list = load_registry();
        list.retain(|s| s.out_dir != out_dir);
        save_registry(&list);
        self.show_toast_kind(crate::ui::ToastKind::Success, tr("已移除本地发布目录", "Removed local published folder"), cx);
        cx.notify();
    }

    pub(crate) fn refresh_cloudflare_sites(&self, cx: &mut Context<Self>) {
        let token = load_saved_token();
        if token.is_empty() {
            return;
        }
        {
            let mut st = CF_REMOTE.lock().unwrap();
            if st.loading {
                return;
            }
            st.loading = true;
            st.error = None;
            st.loaded_token = Some(token.clone());
        }
        cx.notify();

        let tok = token.clone();
        let task = cx.background_executor().spawn(async move {
            fdl_core::publish::cf_list_workers(&tok)
        });

        cx.spawn(async move |w, cx| {
            let res = task.await;
            let _ = w.update(cx, |_, cx| {
                let mut st = CF_REMOTE.lock().unwrap();
                st.loading = false;
                match res {
                    Ok(workers) => {
                        st.workers = workers;
                        st.error = None;
                    }
                    Err(e) => {
                        st.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn unpublish_cloudflare(&mut self, out_dir: String, worker_name: String, cx: &mut Context<Self>) {
        let token = load_saved_token();
        if token.is_empty() {
            self.show_toast_kind(crate::ui::ToastKind::Error, tr("请先保存 Cloudflare API 令牌", "Save a Cloudflare API token first"), cx);
            return;
        }
        {
            let mut st = CF_REMOTE.lock().unwrap();
            if st.busy_worker.is_some() {
                return;
            }
            st.busy_worker = Some(worker_name.clone());
        }
        cx.notify();

        let out_c = out_dir.clone();
        let worker_c = worker_name.clone();
        let task = cx.background_executor().spawn(async move {
            if !worker_c.is_empty() {
                fdl_core::publish::cf_delete_worker(&token, &worker_c)?;
            }
            if !out_c.is_empty() {
                let p = PathBuf::from(&out_c);
                if p.exists() {
                    let _ = std::fs::remove_dir_all(&p);
                }
            }
            let mut list = load_registry();
            list.retain(|s| s.out_dir != out_c && s.worker_name != worker_c);
            save_registry(&list);
            Ok::<_, anyhow::Error>(worker_c)
        });

        cx.spawn(async move |w, cx| {
            let res = task.await;
            let _ = w.update(cx, |w, cx| {
                {
                    let mut st = CF_REMOTE.lock().unwrap();
                    st.busy_worker = None;
                    if let Ok(ref deleted) = res {
                        st.workers.retain(|wk| wk.name != *deleted);
                    }
                }
                match res {
                    Ok(_) => w.show_toast_kind(crate::ui::ToastKind::Success, tr("已从 Cloudflare 下线并移除", "Unpublished from Cloudflare and removed"), cx),
                    Err(e) => w.show_toast_with(crate::design::Toast::new(crate::ui::ToastKind::Error, tr("下线失败", "Unpublish failed")).description(e.to_string()), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn verify_cloudflare_token(&self, cx: &mut Context<Self>) {
        let token = load_saved_token();
        if token.is_empty() {
            return;
        }
        {
            let mut st = CF_REMOTE.lock().unwrap();
            if st.verifying {
                return;
            }
            st.verifying = true;
            st.verified_token = Some(token.clone());
        }
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            fdl_core::publish::cf_verify_token(&token)
        });
        cx.spawn(async move |w, cx| {
            let status = task.await;
            let _ = w.update(cx, |_, cx| {
                let mut st = CF_REMOTE.lock().unwrap();
                st.verifying = false;
                st.token_status = Some(status);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn published_settings_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let g = geo();
        let saved_token = load_saved_token();
        let has_token = !saved_token.is_empty();

        let (cf_loading, cf_workers, cf_error, busy_worker, needs_fetch, cf_verifying, token_status, needs_verify) = {
            let st = CF_REMOTE.lock().unwrap();
            let needs = has_token && !st.loading && st.loaded_token.as_deref() != Some(saved_token.as_str());
            let needs_v = has_token && !st.verifying && st.verified_token.as_deref() != Some(saved_token.as_str());
            (
                st.loading,
                st.workers.clone(),
                st.error.clone(),
                st.busy_worker.clone(),
                needs,
                st.verifying,
                st.token_status.clone(),
                needs_v,
            )
        };
        if needs_fetch {
            self.refresh_cloudflare_sites(cx);
        }
        if needs_verify {
            self.verify_cloudflare_token(cx);
        }

        let mut sites = list_published_sites();
        // Merge remote Cloudflare Workers onto local sites or add remote-only sites
        for wk in &cf_workers {
            if let Some(local) = sites.iter_mut().find(|s| s.worker_name == wk.name) {
                if local.url.is_none() {
                    local.url = wk.url.clone();
                }
            } else {
                let title = wk.name.strip_prefix("kiku-").unwrap_or(&wk.name).replace('-', " ");
                sites.push(PublishedSite {
                    title,
                    out_dir: String::new(),
                    worker_name: wk.name.clone(),
                    url: wk.url.clone(),
                    pages: 0,
                    assets: 0,
                    updated_at: 0,
                    total_bytes: 0,
                    slug: None,
                    custom_domain: None,
                    has_passcode: false,
                    passcode_hash: None,
                    noindex: false,
                    default_theme: "auto".to_string(),
                    auto_republish: false,
                });
            }
        }

        let token_desc = match (&token_status, has_token, cf_verifying) {
            (_, false, _) => tr(
                "保存一次即可同时用于 Kiku Publish 和自建 Cloudflare 同步。",
                "Saved once and shared across Kiku Publish and self-hosted Cloudflare Sync.",
            )
            .to_string(),
            (_, true, true) => tr("正在验证令牌有效性…", "Verifying token health…").to_string(),
            (Some(st), true, false) => format!(
                "{} · {}",
                st.message,
                tr("与同步共用此令牌", "Shared with Sync")
            ),
            (None, true, false) => tr(
                "与自建 Cloudflare 同步共用，用于一键发布、列出并下线站点。",
                "Shared with self-hosted Cloudflare Sync. Used to deploy, list, and unpublish sites.",
            )
            .to_string(),
        };

        let token_title = match (&token_status, has_token) {
            (Some(st), true) if st.valid => tr("Cloudflare 令牌 · 有效", "Cloudflare Token · Active"),
            (Some(st), true) if st.status == "invalid" => tr("Cloudflare 令牌 · 已失效", "Cloudflare Token · Invalid"),
            (_, true) => tr("Cloudflare API 令牌已保存", "Cloudflare API Token saved"),
            (_, false) => tr("未保存 Cloudflare API 令牌", "No Cloudflare API Token saved"),
        };

        let token_card = crate::design::rows::group(
            "pub-token-group",
            Some(tr("Cloudflare 令牌", "Cloudflare Token")),
            vec![
                crate::design::rows::row(
                    token_title,
                    Some(token_desc.into()),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .when(has_token, |d| {
                            d.child(
                                Button::outline("pub-settings-verify")
                                    .sized(ButtonSize::Sm)
                                    .disabled(cf_verifying)
                                    .label(if cf_verifying { tr("检查中…", "Checking…") } else { tr("验证", "Verify") })
                                    .on_click(cx.listener(|w, _, _, cx| {
                                        {
                                            let mut st = CF_REMOTE.lock().unwrap();
                                            st.verified_token = None;
                                        }
                                        w.verify_cloudflare_token(cx);
                                    })),
                            )
                        })
                        .when(has_token, |d| {
                            d.child(
                                Button::outline("pub-settings-refresh")
                                    .sized(ButtonSize::Sm)
                                    .disabled(cf_loading)
                                    .label(if cf_loading { tr("刷新中…", "Refreshing…") } else { tr("刷新列表", "Refresh") })
                                    .on_click(cx.listener(|w, _, _, cx| {
                                        {
                                            let mut st = CF_REMOTE.lock().unwrap();
                                            st.loaded_token = None;
                                        }
                                        w.refresh_cloudflare_sites(cx);
                                    })),
                            )
                        })
                        .child(
                            Button::outline("pub-settings-get-token")
                                .sized(ButtonSize::Sm)
                                .label(if has_token { tr("轮换令牌", "Rotate Token") } else { tr("获取令牌", "Get Token") })
                                .on_click(cx.listener(|_, _, _, cx| {
                                    crate::urls::open(cx, "https://dash.cloudflare.com/profile/api-tokens");
                                })),
                        )
                        .when(has_token, |d| {
                            d.child(
                                Button::ghost("pub-settings-clear-token")
                                    .sized(ButtonSize::Sm)
                                    .label(tr("清除", "Clear"))
                                    .on_click(cx.listener(|w, _, _, cx| {
                                        let _ = std::fs::remove_file(token_path());
                                        {
                                            let mut st = CF_REMOTE.lock().unwrap();
                                            st.loaded_token = None;
                                            st.verified_token = None;
                                            st.token_status = None;
                                            st.workers.clear();
                                            st.error = None;
                                        }
                                        w.show_toast_kind(crate::ui::ToastKind::Success, tr("已清除 Cloudflare 令牌", "Cleared Cloudflare token"), cx);
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .into_any_element(),
            ],
        );

        let folder_rows: Vec<AnyElement> = if sites.is_empty() {
            vec![
                div()
                    .w_full()
                    .px(px(g.item_px))
                    .py(px(g.item_py))
                    .text_size(px(g.text))
                    .text_color(color::muted_foreground())
                    .child(if cf_loading {
                        tr("正在从 Cloudflare 加载已发布站点…", "Loading published sites from Cloudflare…").to_string()
                    } else if let Some(err) = cf_error {
                        err
                    } else {
                        tr("还没有已发布的文件夹。在侧栏任意文件夹的「…」菜单中点击「发布站点…」即可发布。", "No published folders yet. Open any folder’s … menu and choose Publish Folder… to deploy.").to_string()
                    })
                    .into_any_element(),
            ]
        } else {
            sites
                .into_iter()
                .enumerate()
                .map(|(idx, site)| {
                    let out_dir = site.out_dir.clone();
                    let has_dir = !out_dir.is_empty() && PathBuf::from(&out_dir).exists();
                    let index_html = PathBuf::from(&site.out_dir).join("public/index.html");
                    let has_index = has_dir && index_html.is_file();
                    let live_url = site.url.clone();
                    let worker_name = site.worker_name.clone();
                    let is_busy = busy_worker.as_deref() == Some(worker_name.as_str());
                    let mut meta_parts: Vec<String> = Vec::new();
                    if let Some(ref d) = site.custom_domain {
                        meta_parts.push(d.clone());
                    } else if let Some(ref u) = live_url {
                        meta_parts.push(u.clone());
                    } else if !site.out_dir.is_empty() {
                        meta_parts.push(site.out_dir.clone());
                    }
                    if site.pages > 0 {
                        meta_parts.push(format!("{} pages", site.pages));
                    }
                    let sz = format_bytes(site.total_bytes);
                    if !sz.is_empty() {
                        meta_parts.push(sz);
                    }
                    let ago = format_updated_at(site.updated_at);
                    if !ago.is_empty() {
                        meta_parts.push(ago);
                    }
                    let subtitle = meta_parts.join(" · ");
                    div()
                        .w_full()
                        .px(px(g.item_px))
                        .py(px(g.item_py))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(div().text_size(px(g.text)).font_weight(FontWeight::MEDIUM).text_color(color::foreground()).truncate().child(site.title))
                                        .when(site.has_passcode, |r| r.child(icon("lock", 13., color::muted_foreground())))
                                        .when(site.noindex, |r| r.child(crate::design::Badge::secondary(tr("不索引", "Private"))))
                                        .when(site.auto_republish, |r| r.child(crate::design::Badge::secondary(tr("自动同步", "Live Sync")))),
                                )
                                .child(div().text_size(px(g.text_xs)).text_color(color::muted_foreground()).truncate().child(subtitle)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .when_some(live_url, |d, u| {
                                    d.child(
                                        Button::primary(SharedString::from(format!("pub-set-open-{idx}")))
                                            .sized(ButtonSize::Sm)
                                            .label(tr("打开", "Open"))
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                crate::urls::open(cx, &u);
                                            })),
                                    )
                                })
                                .when(has_index, |d| {
                                    let p = index_html.clone();
                                    d.child(
                                        Button::outline(SharedString::from(format!("pub-set-prev-{idx}")))
                                            .sized(ButtonSize::Sm)
                                            .label(tr("预览", "Preview"))
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                cx.open_with_system(&p);
                                            })),
                                    )
                                })
                                .when(has_dir, |d| {
                                    let p = PathBuf::from(&out_dir);
                                    d.child(
                                        Button::outline(SharedString::from(format!("pub-set-rev-{idx}")))
                                            .sized(ButtonSize::Sm)
                                            .label(tr("目录", "Reveal"))
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                cx.reveal_path(&p);
                                            })),
                                    )
                                })
                                .when(!worker_name.is_empty() && has_token, |d| {
                                    let od = out_dir.clone();
                                    let wn = worker_name.clone();
                                    d.child(
                                        Button::destructive(SharedString::from(format!("pub-set-unpub-{idx}")))
                                            .sized(ButtonSize::Sm)
                                            .disabled(is_busy)
                                            .label(if is_busy { tr("下线中…", "Unpublishing…") } else { tr("下线删除", "Unpublish") })
                                            .on_click(cx.listener(move |w, _, _, cx| {
                                                w.unpublish_cloudflare(od.clone(), wn.clone(), cx);
                                            })),
                                    )
                                }),
                        )
                        .into_any_element()
                })
                .collect()
        };

        let sites_card = crate::design::rows::group(
            "pub-sites-group",
            Some(tr("已发布的文件夹", "Published Folders")),
            folder_rows,
        );

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(g.section_gap))
            .child(token_card)
            .child(sites_card)
            .into_any_element()
    }
}
