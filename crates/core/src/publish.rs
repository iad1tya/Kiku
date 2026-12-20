//! 1-Click "Kiku Publish": static HTML site generator for a Kiku folder.
//! Exports notes (Markdown and DocxXML) into clean, self-contained HTML pages
//! with sidebar navigation, client-side search, Mermaid SVG diagrams,
//! KaTeX-ready math delimiters, backlinks, copied `.assets/`, and a ready-to-deploy
//! `wrangler.jsonc` for Cloudflare Workers Static Assets.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::model::{Block, BlockKind, Document, InlineKind, RichText};
use crate::doc_kind::DocKind;
use crate::store::{Entry, Store};
use crate::table::{Field, Value};
use crate::whiteboard::Board;

#[derive(Clone, Debug, Default)]
pub struct PublishStats {
    pub pages: usize,
    pub assets: usize,
    pub skipped_assets: usize,
    pub total_bytes: u64,
    pub out_dir: PathBuf,
}

#[derive(Clone, Debug)]
pub struct PublishOptions {
    pub slug: Option<String>,
    pub custom_domain: Option<String>,
    pub passcode: Option<String>,
    pub passcode_hash: Option<String>,
    pub noindex: bool,
    pub default_theme: String,
}

impl Default for PublishOptions {
    fn default() -> Self {
        Self {
            slug: None,
            custom_domain: None,
            passcode: None,
            passcode_hash: None,
            noindex: false,
            default_theme: "auto".to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TokenStatus {
    pub valid: bool,
    pub status: String,
    pub expires_on: Option<String>,
    pub message: String,
}

pub fn cf_verify_token(token: &str) -> TokenStatus {
    let token = token.trim();
    if token.is_empty() {
        return TokenStatus { valid: false, status: "missing".into(), expires_on: None, message: "No token saved".into() };
    }
    let agent = cf_agent();
    let res = agent
        .get("https://api.cloudflare.com/client/v4/user/tokens/verify")
        .header("Authorization", &format!("Bearer {token}"))
        .call();
    let Ok(mut resp) = res else {
        return TokenStatus { valid: false, status: "offline".into(), expires_on: None, message: "Could not reach Cloudflare API".into() };
    };
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    if json.get("success").and_then(|v| v.as_bool()) == Some(true) {
        let status = json.pointer("/result/status").and_then(|v| v.as_str()).unwrap_or("active").to_string();
        let expires_on = json.pointer("/result/expires_on").and_then(|v| v.as_str()).map(str::to_string);
        let valid = status.eq_ignore_ascii_case("active");
        let message = match &expires_on {
            Some(exp) => format!("Token {status} · expires {exp}"),
            None => format!("Token {status} · no expiration"),
        };
        TokenStatus { valid, status, expires_on, message }
    } else {
        let msg = json.pointer("/errors/0/message").and_then(|v| v.as_str()).unwrap_or("Invalid API token").to_string();
        TokenStatus { valid: false, status: "invalid".into(), expires_on: None, message: msg }
    }
}

#[derive(Clone, Debug)]
pub struct CloudflareWorker {
    pub name: String,
    pub url: Option<String>,
}

fn cf_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn cf_account_id(agent: &ureq::Agent, token: &str) -> anyhow::Result<String> {
    let mut resp = agent
        .get("https://api.cloudflare.com/client/v4/accounts")
        .header("Authorization", &format!("Bearer {token}"))
        .call()?;
    let text = resp.body_mut().read_to_string()?;
    let json: serde_json::Value = serde_json::from_str(&text)?;
    if json.get("success").and_then(|v| v.as_bool()) != Some(true) {
        let msg = json
            .get("errors")
            .and_then(|e| e.as_array())
            .and_then(|a| a.first())
            .and_then(|o| o.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("Cloudflare API authentication failed");
        anyhow::bail!("{msg}");
    }
    json.get("result")
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .and_then(|o| o.get("id"))
        .and_then(|id| id.as_str())
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("No Cloudflare account found for this token"))
}

pub fn cf_list_workers(token: &str) -> anyhow::Result<Vec<CloudflareWorker>> {
    let agent = cf_agent();
    let account_id = cf_account_id(&agent, token)?;
    let subdomain = agent
        .get(&format!("https://api.cloudflare.com/client/v4/accounts/{account_id}/workers/subdomain"))
        .header("Authorization", &format!("Bearer {token}"))
        .call()
        .ok()
        .and_then(|mut r| r.body_mut().read_to_string().ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|j| j.get("result")?.get("subdomain")?.as_str().map(str::to_string));

    let mut resp = agent
        .get(&format!("https://api.cloudflare.com/client/v4/accounts/{account_id}/workers/scripts"))
        .header("Authorization", &format!("Bearer {token}"))
        .call()?;
    let text = resp.body_mut().read_to_string()?;
    let json: serde_json::Value = serde_json::from_str(&text)?;
    if json.get("success").and_then(|v| v.as_bool()) != Some(true) {
        let msg = json
            .get("errors")
            .and_then(|e| e.as_array())
            .and_then(|a| a.first())
            .and_then(|o| o.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("Failed to list Cloudflare Workers");
        anyhow::bail!("{msg}");
    }
    let mut out = Vec::new();
    if let Some(items) = json.get("result").and_then(|r| r.as_array()) {
        for item in items {
            let Some(name) = item.get("id").and_then(|v| v.as_str()) else { continue };
            if !name.starts_with("kiku-") || name.starts_with("kiku-sync") {
                continue;
            }
            let url = subdomain.as_ref().map(|sub| format!("https://{name}.{sub}.workers.dev"));
            out.push(CloudflareWorker { name: name.to_string(), url });
        }
    }
    Ok(out)
}

pub fn cf_delete_worker(token: &str, worker_name: &str) -> anyhow::Result<()> {
    let agent = cf_agent();
    let account_id = cf_account_id(&agent, token)?;
    let mut resp = agent
        .delete(&format!(
            "https://api.cloudflare.com/client/v4/accounts/{account_id}/workers/scripts/{worker_name}?force=true"
        ))
        .header("Authorization", &format!("Bearer {token}"))
        .call()?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string()?;
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    if status == 404 {
        return Ok(());
    }
    if json.get("success").and_then(|v| v.as_bool()) != Some(true) {
        let msg = json
            .get("errors")
            .and_then(|e| e.as_array())
            .and_then(|a| a.first())
            .and_then(|o| o.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("Failed to delete Worker from Cloudflare");
        anyhow::bail!("{msg}");
    }
    Ok(())
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn slug_for_entry(e: &Entry, used: &mut HashSet<String>) -> String {
    let base: String = e
        .title
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else if c.is_whitespace() { '-' } else { '-' })
        .collect();
    let base = base.trim_matches('-').to_string();
    let base = if base.is_empty() { format!("note-{}", &e.id[..e.id.len().min(8)]) } else { base };
    let mut candidate = base.clone();
    let mut i = 2usize;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}-{i}");
        i += 1;
    }
    candidate
}

fn render_rich_text(rt: &RichText, id_to_href: &HashMap<String, String>) -> String {
    let mut out = String::new();
    for (range, marks) in rt.spans() {
        let slice = rt.text.get(range).unwrap_or("");
        if let Some(inline) = &marks.inline {
            match &inline.kind {
                InlineKind::Equation(tex) => {
                    out.push_str("<span class=\"math-inline\">$");
                    out.push_str(&html_escape(tex));
                    out.push_str("$</span>");
                    continue;
                }
                InlineKind::DocLink(dl) => {
                    let href = id_to_href.get(&dl.id).map(|s| s.as_str()).unwrap_or("#");
                    let label = if dl.title.is_empty() { "Note" } else { &dl.title };
                    out.push_str(&format!("<a class=\"wikilink\" href=\"{}\">{}</a>", html_escape(href), html_escape(label)));
                    continue;
                }
                InlineKind::Footnote(id) => {
                    out.push_str(&format!("<sup class=\"footnote\">[{}]</sup>", html_escape(id)));
                    continue;
                }
                _ => {}
            }
        }
        let mut text = html_escape(slice);
        if marks.code {
            text = format!("<code>{text}</code>");
        }
        if marks.bold {
            text = format!("<strong>{text}</strong>");
        }
        if marks.italic {
            text = format!("<em>{text}</em>");
        }
        if marks.underline {
            text = format!("<u>{text}</u>");
        }
        if marks.strike {
            text = format!("<s>{text}</s>");
        }
        if let Some(link) = &marks.link {
            let href = id_to_href.get(link).map(String::as_str).unwrap_or(link.as_str());
            text = format!("<a href=\"{}\">{text}</a>", html_escape(href));
        }
        out.push_str(&text);
    }
    out
}

fn render_blocks(blocks: &[Block], id_to_href: &HashMap<String, String>, assets_out: &mut HashSet<String>) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < blocks.len() {
        let b = &blocks[i];
        match &b.kind {
            BlockKind::Bullet => {
                out.push_str("<ul>");
                while i < blocks.len() && matches!(blocks[i].kind, BlockKind::Bullet) {
                    let item = &blocks[i];
                    out.push_str("<li>");
                    out.push_str(&render_rich_text(&item.text, id_to_href));
                    if !item.children.is_empty() {
                        out.push_str(&render_blocks(&item.children, id_to_href, assets_out));
                    }
                    out.push_str("</li>");
                    i += 1;
                }
                out.push_str("</ul>");
                continue;
            }
            BlockKind::Ordered { .. } => {
                out.push_str("<ol>");
                while i < blocks.len() && matches!(blocks[i].kind, BlockKind::Ordered { .. }) {
                    let item = &blocks[i];
                    out.push_str("<li>");
                    out.push_str(&render_rich_text(&item.text, id_to_href));
                    if !item.children.is_empty() {
                        out.push_str(&render_blocks(&item.children, id_to_href, assets_out));
                    }
                    out.push_str("</li>");
                    i += 1;
                }
                out.push_str("</ol>");
                continue;
            }
            BlockKind::Todo { .. } => {
                out.push_str("<ul class=\"todo-list\">");
                while i < blocks.len() && matches!(blocks[i].kind, BlockKind::Todo { .. }) {
                    let item = &blocks[i];
                    let done = matches!(item.kind, BlockKind::Todo { done: true });
                    let checked = if done { " checked disabled" } else { " disabled" };
                    out.push_str(&format!("<li class=\"todo\"><input type=\"checkbox\"{checked}/> <span>{}</span>", render_rich_text(&item.text, id_to_href)));
                    if !item.children.is_empty() {
                        out.push_str(&render_blocks(&item.children, id_to_href, assets_out));
                    }
                    out.push_str("</li>");
                    i += 1;
                }
                out.push_str("</ul>");
                continue;
            }
            BlockKind::Heading { level, .. } => {
                let lv = (*level).clamp(1, 6);
                out.push_str(&format!("<h{lv}>{}</h{lv}>", render_rich_text(&b.text, id_to_href)));
            }
            BlockKind::Text => {
                let inner = render_rich_text(&b.text, id_to_href);
                if inner.trim().is_empty() {
                    out.push_str("<p class=\"blank\"></p>");
                } else {
                    out.push_str(&format!("<p>{inner}</p>"));
                }
            }
            BlockKind::Quote => {
                out.push_str("<blockquote>");
                out.push_str(&format!("<p>{}</p>", render_rich_text(&b.text, id_to_href)));
                if !b.children.is_empty() {
                    out.push_str(&render_blocks(&b.children, id_to_href, assets_out));
                }
                out.push_str("</blockquote>");
            }
            BlockKind::Callout { emoji, .. } => {
                out.push_str("<div class=\"callout\">");
                out.push_str(&format!("<div class=\"callout-title\"><span>{}</span> {}</div>", html_escape(emoji), render_rich_text(&b.text, id_to_href)));
                if !b.children.is_empty() {
                    out.push_str(&render_blocks(&b.children, id_to_href, assets_out));
                }
                out.push_str("</div>");
            }
            BlockKind::Code { lang, .. } => {
                if lang.eq_ignore_ascii_case("mermaid") {
                    out.push_str(&format!("<pre class=\"mermaid\">{}</pre>", html_escape(&b.text.text)));
                    i += 1;
                    continue;
                }
                out.push_str(&format!(
                    "<pre><code class=\"language-{}\">{}</code></pre>",
                    html_escape(lang),
                    html_escape(&b.text.text)
                ));
            }
            BlockKind::Divider => out.push_str("<hr/>"),
            BlockKind::Image { src, caption, .. } => {
                if src.starts_with(".assets/") {
                    assets_out.insert(src.clone());
                }
                let cap = caption.as_deref().map(|c| format!("<figcaption>{}</figcaption>", html_escape(c))).unwrap_or_default();
                out.push_str(&format!("<figure><img src=\"{}\" alt=\"\"/>{cap}</figure>", html_escape(src)));
            }
            BlockKind::Table(tbl) => {
                out.push_str("<table><tbody>");
                for (r_idx, row) in tbl.rows.iter().enumerate() {
                    out.push_str("<tr>");
                    let tag = if r_idx == 0 { "th" } else { "td" };
                    for cell in row {
                        out.push_str(&format!("<{tag}>{}</{tag}>", render_blocks(&cell.blocks, id_to_href, assets_out)));
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table>");
            }
            _ => {
                if !b.text.text.is_empty() {
                    out.push_str(&format!("<p>{}</p>", render_rich_text(&b.text, id_to_href)));
                }
                if !b.children.is_empty() {
                    out.push_str(&render_blocks(&b.children, id_to_href, assets_out));
                }
            }
        }
        i += 1;
    }
    out
}

const SITE_CSS: &str = r#"
:root {
  --bg: #ffffff;
  --sidebar: #f7f7f5;
  --fg: #37352f;
  --muted: #787774;
  --border: rgba(55, 53, 47, 0.09);
  --hover: rgba(55, 53, 47, 0.055);
  --active: rgba(55, 53, 47, 0.085);
  --surface: #f7f7f5;
  --code-bg: #f7f6f3;
  --accent: #2383e2;
  --shadow-sm: 0 1px 2px rgba(15, 15, 15, 0.04);
}
:root[data-theme="dark"] {
  --bg: #191919;
  --sidebar: #202020;
  --fg: rgba(255, 255, 255, 0.88);
  --muted: rgba(255, 255, 255, 0.48);
  --border: rgba(255, 255, 255, 0.08);
  --hover: rgba(255, 255, 255, 0.055);
  --active: rgba(255, 255, 255, 0.095);
  --surface: #252525;
  --code-bg: #202020;
  --accent: #529cca;
  --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.25);
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) {
    --bg: #191919;
    --sidebar: #202020;
    --fg: rgba(255, 255, 255, 0.88);
    --muted: rgba(255, 255, 255, 0.48);
    --border: rgba(255, 255, 255, 0.08);
    --hover: rgba(255, 255, 255, 0.055);
    --active: rgba(255, 255, 255, 0.095);
    --surface: #252525;
    --code-bg: #202020;
    --accent: #529cca;
    --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.25);
  }
}
* { box-sizing: border-box; }
html, body { height: 100%; }
body {
  margin: 0;
  font-family: ui-sans-serif, -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, "Apple Color Emoji", Arial, sans-serif;
  background: var(--bg);
  color: var(--fg);
  display: flex;
  line-height: 1.65;
  font-size: 15.5px;
  -webkit-font-smoothing: antialiased;
}
aside {
  width: 276px;
  flex-shrink: 0;
  border-right: 1px solid var(--border);
  padding: 14px 10px 12px;
  background: var(--sidebar);
  display: flex;
  flex-direction: column;
  gap: 8px;
  position: sticky;
  top: 0;
  height: 100vh;
}
.sb-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 4px 8px 2px;
}
.sb-head h2 {
  margin: 0;
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: -0.01em;
  color: var(--fg);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.sb-count {
  font-size: 11px;
  color: var(--muted);
  background: var(--hover);
  padding: 1px 7px;
  border-radius: 999px;
  flex-shrink: 0;
}
.sb-controls {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 2px;
}
.sb-search {
  position: relative;
  flex: 1;
  min-width: 0;
}
.sb-search svg.search-ic {
  position: absolute;
  left: 9px;
  top: 50%;
  transform: translateY(-50%);
  width: 13px;
  height: 13px;
  color: var(--muted);
  pointer-events: none;
}
.sb-search input {
  width: 100%;
  height: 30px;
  padding: 0 26px 0 28px;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--fg);
  font-size: 12.5px;
  outline: none;
  transition: border-color 0.15s ease;
}
.sb-search input::placeholder { color: var(--muted); }
.sb-search input:focus { border-color: var(--accent); }
.sb-clear {
  position: absolute;
  right: 5px;
  top: 50%;
  transform: translateY(-50%);
  width: 18px;
  height: 18px;
  border: none;
  background: transparent;
  color: var(--muted);
  border-radius: 4px;
  cursor: pointer;
  display: none;
  align-items: center;
  justify-content: center;
  font-size: 13px;
  padding: 0;
}
.sb-clear.show { display: flex; }
.sb-clear:hover { background: var(--hover); color: var(--fg); }
.sort-btn {
  height: 30px;
  padding: 0 8px;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 500;
  cursor: pointer;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  transition: background 0.12s ease, color 0.12s ease;
}
.sort-btn:hover { background: var(--hover); color: var(--fg); }
nav {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 2px 0;
}
nav::-webkit-scrollbar { width: 6px; }
nav::-webkit-scrollbar-thumb { background: var(--border); border-radius: 3px; }
details.nav-folder {
  display: flex;
  flex-direction: column;
}
details.nav-folder > summary {
  list-style: none;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 8px;
  border-radius: 6px;
  cursor: pointer;
  user-select: none;
  font-size: 13px;
  font-weight: 500;
  color: var(--fg);
  transition: background 0.12s ease;
}
details.nav-folder > summary::-webkit-details-marker { display: none; }
details.nav-folder > summary:hover { background: var(--hover); }
.folder-chev {
  width: 14px;
  height: 14px;
  flex-shrink: 0;
  color: var(--muted);
  transition: transform 0.15s ease;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
details.nav-folder[open] > summary .folder-chev {
  transform: rotate(90deg);
}
.folder-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.folder-cnt {
  font-size: 11px;
  color: var(--muted);
  flex-shrink: 0;
}
.folder-children {
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding-left: 12px;
  margin-left: 14px;
  border-left: 1px solid var(--border);
  margin-top: 1px;
  margin-bottom: 3px;
}
nav a.nav-item {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 5px 8px;
  border-radius: 6px;
  color: var(--muted);
  text-decoration: none;
  font-size: 13px;
  line-height: 1.4;
  transition: background 0.12s ease, color 0.12s ease;
}
nav a.nav-item:hover {
  background: var(--hover);
  color: var(--fg);
  text-decoration: none;
}
nav a.nav-item.active {
  background: var(--active);
  color: var(--fg);
  font-weight: 500;
}
.nav-ic {
  width: 15px;
  height: 15px;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  opacity: 0.72;
}
nav a.nav-item.active .nav-ic { opacity: 0.95; }
.nav-t {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.nav-empty {
  display: none;
  padding: 18px 10px;
  text-align: center;
  font-size: 12.5px;
  color: var(--muted);
}
.nav-empty.show { display: block; }
.sb-foot {
  padding-top: 8px;
  border-top: 1px solid var(--border);
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11.5px;
  color: var(--muted);
}
.theme-btn {
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--fg);
  border-radius: 6px;
  padding: 4px 9px;
  font-size: 11.5px;
  cursor: pointer;
}
.theme-btn:hover { background: var(--hover); }
.shell {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  height: 100vh;
  overflow-y: auto;
}
.topbar {
  height: 46px;
  flex-shrink: 0;
  padding: 0 28px;
  border-bottom: 1px solid var(--border);
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--muted);
  position: sticky;
  top: 0;
  background: var(--bg);
  z-index: 10;
}
.menu-toggle {
  display: none;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--fg);
  border-radius: 6px;
  padding: 4px 8px;
  font-size: 12px;
  cursor: pointer;
  margin-right: 4px;
}
.topbar .crumb-sep { opacity: 0.45; }
.topbar .crumb-cur { color: var(--fg); font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
main {
  width: 100%;
  max-width: 740px;
  margin: 0 auto;
  padding: 44px 36px 88px;
}
h1.page-title {
  font-size: 2.2rem;
  font-weight: 700;
  letter-spacing: -0.028em;
  line-height: 1.22;
  margin: 0 0 26px;
  display: flex;
  align-items: center;
  gap: 12px;
}
h1, h2, h3, h4 { letter-spacing: -0.015em; margin-top: 1.55em; margin-bottom: 0.5em; font-weight: 600; }
h2 { font-size: 1.4rem; padding-bottom: 4px; }
h3 { font-size: 1.15rem; }
p { margin: 0.6em 0; }
p.blank { height: 0.75em; margin: 0; }
a { color: var(--accent); text-decoration: none; }
a:hover { text-decoration: underline; }
a.wikilink {
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--surface);
  border: 1px solid var(--border);
  color: var(--fg);
}
a.wikilink:hover { border-color: var(--accent); text-decoration: none; }
pre {
  position: relative;
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 14px 16px;
  overflow-x: auto;
  font-size: 13px;
  line-height: 1.55;
  margin: 14px 0;
}
.code-copy {
  position: absolute;
  top: 8px;
  right: 8px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--muted);
  border-radius: 5px;
  padding: 2px 7px;
  font-size: 11px;
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.15s ease;
}
pre:hover .code-copy { opacity: 1; }
.code-copy:hover { color: var(--fg); }
code {
  font-family: ui-monospace, SFMono-Regular, "SF Mono", Menlo, monospace;
  font-size: 0.875em;
  background: var(--surface);
  padding: 2px 5px;
  border-radius: 4px;
}
pre code { background: none; padding: 0; }
blockquote {
  margin: 16px 0;
  padding: 4px 16px;
  border-left: 3px solid var(--border);
  color: var(--muted);
}
.callout {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 12px 16px;
  margin: 16px 0;
}
.callout-title { font-weight: 600; margin-bottom: 4px; display: flex; align-items: center; gap: 8px; }
ul.todo-list { list-style: none; padding-left: 4px; }
li.todo { display: flex; align-items: flex-start; gap: 8px; margin: 4px 0; }
table { width: 100%; border-collapse: collapse; margin: 18px 0; font-size: 14px; }
th, td { border: 1px solid var(--border); padding: 8px 12px; text-align: left; }
th { background: var(--surface); font-weight: 600; }
figure { margin: 20px 0; }
img { max-width: 100%; border-radius: 8px; border: 1px solid var(--border); }
figcaption { font-size: 12px; color: var(--muted); margin-top: 6px; text-align: center; }
hr { border: none; border-top: 1px solid var(--border); margin: 28px 0; }
.pager {
  margin-top: 48px;
  padding-top: 20px;
  border-top: 1px solid var(--border);
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px;
}
.pager a {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 10px 14px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--fg);
  text-decoration: none;
  transition: border-color 0.15s ease, background 0.15s ease;
}
.pager a:hover { border-color: var(--accent); background: var(--hover); text-decoration: none; }
.pager a.next { text-align: right; grid-column: 2; }
.pager .p-dir { font-size: 11px; color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }
.pager .p-title { font-size: 13.5px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.backlinks {
  margin-top: 32px;
  padding-top: 20px;
  border-top: 1px solid var(--border);
}
.backlinks h3 {
  font-size: 11.5px;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--muted);
  margin: 0 0 12px;
}
.backlinks a {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin: 0 8px 8px 0;
  padding: 6px 11px;
  border-radius: 7px;
  background: var(--surface);
  border: 1px solid var(--border);
  color: var(--fg);
  font-size: 13px;
}
.backlinks a:hover { border-color: var(--accent); text-decoration: none; }
@media (max-width: 820px) {
  body { font-size: 15px; }
  aside {
    position: fixed;
    left: 0;
    top: 0;
    bottom: 0;
    width: min(84vw, 310px);
    z-index: 50;
    transform: translateX(-100%);
    transition: transform 0.22s cubic-bezier(0.2, 0.8, 0.2, 1);
    box-shadow: 0 12px 36px rgba(0, 0, 0, 0.32);
    padding-top: max(14px, env(safe-area-inset-top));
    padding-bottom: max(12px, env(safe-area-inset-bottom));
  }
  aside.open { transform: translateX(0); }
  .sb-backdrop {
    display: none;
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.45);
    z-index: 45;
    backdrop-filter: blur(2px);
  }
  .sb-backdrop.open { display: block; }
  .menu-toggle {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 34px;
    min-height: 34px;
    touch-action: manipulation;
  }
  .sb-search input { font-size: 16px; height: 36px; }
  .sort-btn { height: 36px; padding: 0 10px; }
  details.nav-folder > summary, nav a.nav-item { min-height: 38px; padding: 7px 10px; font-size: 14px; }
  .topbar { padding: 0 14px; height: 50px; }
  main { padding: 24px 18px 72px; }
  h1.page-title { font-size: 1.65rem; margin-bottom: 18px; }
  table { display: block; overflow-x: auto; -webkit-overflow-scrolling: touch; }
  .pager { grid-template-columns: 1fr; }
  .pager a.next { grid-column: 1; text-align: left; }
}
"#;

const SITE_JS: &str = r#"
const nav = document.getElementById('kiku-nav');
const search = document.getElementById('kiku-search');
const clearBtn = document.getElementById('kiku-clear');
const emptyEl = document.getElementById('kiku-empty');
const sortBtn = document.getElementById('kiku-sort');

function applyFilter() {
  const q = (search ? search.value : '').trim().toLowerCase();
  if (clearBtn) clearBtn.classList.toggle('show', q.length > 0);
  if (!nav) return;

  const items = Array.from(nav.querySelectorAll('a.nav-item'));
  const folders = Array.from(nav.querySelectorAll('details.nav-folder'));
  let visibleCount = 0;

  for (const a of items) {
    const title = (a.dataset.title || a.textContent || '').toLowerCase();
    const folder = (a.dataset.folder || '').toLowerCase();
    const match = !q || title.includes(q) || folder.includes(q);
    a.style.display = match ? 'flex' : 'none';
    if (match) visibleCount++;
  }

  for (const f of folders) {
    const anyVisible = Array.from(f.querySelectorAll('a.nav-item')).some(a => a.style.display !== 'none');
    f.style.display = anyVisible ? 'flex' : 'none';
    if (q && anyVisible) f.open = true;
  }

  if (emptyEl) emptyEl.classList.toggle('show', visibleCount === 0);
}

if (search) {
  search.addEventListener('input', applyFilter);
  document.addEventListener('keydown', (e) => {
    if ((e.key === 'k' && (e.metaKey || e.ctrlKey)) || (e.key === '/' && document.activeElement !== search && !/INPUT|TEXTAREA/.test(document.activeElement?.tagName || ''))) {
      e.preventDefault();
      search.focus();
      search.select();
    } else if (e.key === 'Escape' && document.activeElement === search) {
      search.value = '';
      applyFilter();
      search.blur();
    }
  });
}
if (clearBtn && search) {
  clearBtn.addEventListener('click', () => {
    search.value = '';
    applyFilter();
    search.focus();
  });
}

if (sortBtn && nav) {
  const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
  let dir = localStorage.getItem('kiku-sort') || 'asc';
  const sortContainer = (container, order) => {
    const kids = Array.from(container.children).filter(el => el.tagName === 'DETAILS' || el.tagName === 'A');
    kids.sort((a, b) => {
      const aDir = a.tagName === 'DETAILS' ? 1 : 0;
      const bDir = b.tagName === 'DETAILS' ? 1 : 0;
      if (aDir !== bDir) return aDir - bDir;
      const ta = a.dataset.sort || a.textContent.trim();
      const tb = b.dataset.sort || b.textContent.trim();
      return order === 'asc' ? collator.compare(ta, tb) : collator.compare(tb, ta);
    });
    for (const k of kids) {
      container.appendChild(k);
      if (k.tagName === 'DETAILS') {
        const sub = k.querySelector(':scope > .folder-children');
        if (sub) sortContainer(sub, order);
      }
    }
  };
  const applySort = () => {
    sortContainer(nav, dir);
    sortBtn.textContent = dir === 'asc' ? 'A–Z' : 'Z–A';
    sortBtn.title = dir === 'asc' ? 'Sorted A–Z (natural)' : 'Sorted Z–A';
  };
  applySort();
  sortBtn.addEventListener('click', () => {
    dir = dir === 'asc' ? 'desc' : 'asc';
    localStorage.setItem('kiku-sort', dir);
    applySort();
  });
}

const root = document.documentElement;
const saved = localStorage.getItem('kiku-theme');
if (saved) root.setAttribute('data-theme', saved);
const btn = document.getElementById('kiku-theme-btn');
if (btn) {
  const syncLabel = () => {
    const cur = root.getAttribute('data-theme') || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
    btn.textContent = cur === 'dark' ? 'Light' : 'Dark';
  };
  syncLabel();
  btn.addEventListener('click', () => {
    const cur = root.getAttribute('data-theme') || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
    const next = cur === 'dark' ? 'light' : 'dark';
    root.setAttribute('data-theme', next);
    localStorage.setItem('kiku-theme', next);
    syncLabel();
  });
}

const menuBtn = document.getElementById('kiku-menu-btn');
const aside = document.querySelector('aside');
const backdrop = document.getElementById('kiku-backdrop');
function setDrawer(open) {
  if (aside) aside.classList.toggle('open', open);
  if (backdrop) backdrop.classList.toggle('open', open);
}
if (menuBtn && aside) {
  menuBtn.addEventListener('click', (e) => {
    e.stopPropagation();
    setDrawer(!aside.classList.contains('open'));
  });
  if (backdrop) {
    backdrop.addEventListener('click', () => setDrawer(false));
  }
  for (const a of aside.querySelectorAll('a.nav-item')) {
    a.addEventListener('click', () => setDrawer(false));
  }
}

for (const pre of document.querySelectorAll('pre')) {
  const copy = document.createElement('button');
  copy.className = 'code-copy';
  copy.type = 'button';
  copy.textContent = 'Copy';
  copy.addEventListener('click', () => {
    const code = pre.querySelector('code');
    navigator.clipboard?.writeText(code ? code.innerText : pre.innerText);
    copy.textContent = 'Copied';
    setTimeout(() => { copy.textContent = 'Copy'; }, 1400);
  });
  pre.appendChild(copy);
}
"#;

fn render_table_value(v: &Value, field: &Field) -> String {
    match v {
        Value::Empty => String::new(),
        Value::Text(s) => html_escape(s),
        Value::Number(n) => {
            if (n.fract()).abs() < 1e-9 {
                format!("{}", *n as i64)
            } else {
                format!("{n:.2}")
            }
        }
        Value::Bool(b) => if *b { "✓".into() } else { String::new() },
        Value::Date(ms) => format!("{ms}"),
        Value::Select(ids) => ids
            .iter()
            .filter_map(|id| field.opts.options.iter().find(|o| o.id == *id).map(|o| html_escape(&o.name)))
            .collect::<Vec<_>>()
            .join(", "),
        Value::Links(ids) => format!("{} linked", ids.len()),
        Value::Files(files) => files.iter().map(|f| html_escape(&f.name)).collect::<Vec<_>>().join(", "),
        Value::List(items) => items
            .iter()
            .map(|x| render_table_value(x, field))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Error(e) => format!("<span class=\"err\">{}</span>", html_escape(e)),
    }
}

fn render_database_html(path: &Path) -> anyhow::Result<String> {
    let base = crate::table::sqlite::load(path)?;
    let mut out = String::new();
    for tbl in &base.tables {
        out.push_str(&format!("<section class=\"db-section\"><h2>{}</h2><div class=\"db-wrap\"><table><thead><tr>", html_escape(&tbl.name)));
        for f in &tbl.fields {
            out.push_str(&format!("<th>{}</th>", html_escape(&f.name)));
        }
        out.push_str("</tr></thead><tbody>");
        for r in &tbl.records {
            out.push_str("<tr>");
            for f in &tbl.fields {
                let val = r.get(f.id);
                out.push_str(&format!("<td>{}</td>", render_table_value(&val, f)));
            }
            out.push_str("</tr>");
        }
        out.push_str("</tbody></table></div></section>");
    }
    Ok(out)
}

fn render_board_html(path: &Path, top_dir: &Path) -> anyhow::Result<String> {
    let json = crate::vfs::read_to_string(path)?;
    let board = Board::from_file(&json)?;
    let svg = board.svg_in(top_dir);
    Ok(format!("<div class=\"board-canvas\">{svg}</div>"))
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut ia, mut ib) = (0usize, 0usize);
    let (ba, bb) = (a.as_bytes(), b.as_bytes());
    while ia < ba.len() && ib < bb.len() {
        if ba[ia].is_ascii_digit() && bb[ib].is_ascii_digit() {
            let sa = ia;
            while ia < ba.len() && ba[ia].is_ascii_digit() {
                ia += 1;
            }
            let sb = ib;
            while ib < bb.len() && bb[ib].is_ascii_digit() {
                ib += 1;
            }
            let na: u64 = a[sa..ia].parse().unwrap_or(u64::MAX);
            let nb: u64 = b[sb..ib].parse().unwrap_or(u64::MAX);
            match na.cmp(&nb) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        let ca = ba[ia].to_ascii_lowercase();
        let cb = bb[ib].to_ascii_lowercase();
        match ca.cmp(&cb) {
            Ordering::Equal => {
                ia += 1;
                ib += 1;
            }
            ord => return ord,
        }
    }
    ba.len().cmp(&bb.len())
}

struct NavFolder<'a> {
    name: String,
    folders: Vec<NavFolder<'a>>,
    pages: Vec<(&'a Entry, String, Vec<String>)>,
}

impl<'a> NavFolder<'a> {
    fn new(name: String) -> Self {
        Self { name, folders: Vec::new(), pages: Vec::new() }
    }

    fn insert(&mut self, parts: &[String], entry: &'a Entry, href: String, full_folder_path: Vec<String>) {
        if parts.is_empty() {
            self.pages.push((entry, href, full_folder_path));
            return;
        }
        let head = &parts[0];
        if let Some(sub) = self.folders.iter_mut().find(|f| &f.name == head) {
            sub.insert(&parts[1..], entry, href, full_folder_path);
        } else {
            let mut sub = NavFolder::new(head.clone());
            sub.insert(&parts[1..], entry, href, full_folder_path);
            self.folders.push(sub);
        }
    }

    fn sort_natural(&mut self) {
        self.pages.sort_by(|a, b| natural_cmp(&a.0.title, &b.0.title));
        self.folders.sort_by(|a, b| natural_cmp(&a.name, &b.name));
        for f in &mut self.folders {
            f.sort_natural();
        }
    }

    fn total_pages(&self) -> usize {
        self.pages.len() + self.folders.iter().map(|f| f.total_pages()).sum::<usize>()
    }

    fn contains_id(&self, id: &str) -> bool {
        self.pages.iter().any(|(e, _, _)| e.id == id) || self.folders.iter().any(|f| f.contains_id(id))
    }

    fn flatten(&self, out: &mut Vec<(&'a Entry, String, Vec<String>)>) {
        for p in &self.pages {
            out.push((p.0, p.1.clone(), p.2.clone()));
        }
        for f in &self.folders {
            f.flatten(out);
        }
    }

    fn render_html(&self, active_id: &str, out: &mut String) {
        const CHEV_SVG: &str = r#"<svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4l4 4-4 4"/></svg>"#;
        const DOC_SVG: &str = r#"<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M4 2.5h5.5L12.5 5.5v8a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-10a1 1 0 0 1 1-1z"/><path d="M9.5 2.5v3h3"/></svg>"#;
        const BOARD_SVG: &str = r#"<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="1.5"/><path d="M5 10l2.5-3 2 2 1.5-1.8L13 10"/></svg>"#;
        const TABLE_SVG: &str = r#"<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2.5" width="12" height="11" rx="1.5"/><path d="M2 6.5h12M6.5 6.5v7"/></svg>"#;

        for (e, href, folder_path) in &self.pages {
            let active = if e.id == active_id { " active" } else { "" };
            let ic_html = if let Some(custom) = &e.icon {
                html_escape(custom)
            } else {
                match e.meta.kind {
                    DocKind::Board => BOARD_SVG.to_string(),
                    DocKind::Table => TABLE_SVG.to_string(),
                    _ => DOC_SVG.to_string(),
                }
            };
            let folder_attr = folder_path.join(" / ");
            out.push_str(&format!(
                "<a class=\"nav-item{active}\" href=\"{}\" data-title=\"{}\" data-folder=\"{}\" data-sort=\"{}\"><span class=\"nav-ic\">{ic_html}</span><span class=\"nav-t\">{}</span></a>\n",
                html_escape(href),
                html_escape(&e.title),
                html_escape(&folder_attr),
                html_escape(&e.title),
                html_escape(&e.title),
            ));
        }

        for f in &self.folders {
            let open_attr = if f.contains_id(active_id) { " open" } else { "" };
            let cnt = f.total_pages();
            out.push_str(&format!(
                "<details class=\"nav-folder\"{open_attr} data-sort=\"{}\">\n<summary><span class=\"folder-chev\">{CHEV_SVG}</span><span class=\"folder-name\">{}</span><span class=\"folder-cnt\">{cnt}</span></summary>\n<div class=\"folder-children\">\n",
                html_escape(&f.name),
                html_escape(&f.name),
            ));
            f.render_html(active_id, out);
            out.push_str("</div>\n</details>\n");
        }
    }
}

/// Returns true if a note's YAML front matter marks it as draft/unlisted (`published: false` or `draft: true`).
fn is_unpublished(props: Option<&str>) -> bool {
    let Some(p) = props else { return false };
    p.lines().any(|line| {
        let l = line.trim().to_ascii_lowercase();
        l == "published: false" || l == "draft: true" || l == "unlisted: true"
    })
}

pub fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn passcode_worker_js(passcode_hash: &str, site_title: &str) -> String {
    let title = html_escape(site_title);
    format!(
        r#"// Kiku Publish passcode gate (Cloudflare Workers Static Assets)
const EXPECTED = "{passcode_hash}";
const COOKIE = "kiku_pub_auth";

async function sha256Hex(str) {{
  const buf = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(str));
  return [...new Uint8Array(buf)].map(b => b.toString(16).padStart(2, "0")).join("");
}}

function safeEq(a, b) {{
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}}

function getCookie(req, name) {{
  const raw = req.headers.get("Cookie") || "";
  for (const part of raw.split(";")) {{
    const [k, ...v] = part.trim().split("=");
    if (k === name) return decodeURIComponent(v.join("="));
  }}
  return "";
}}

function gatePage(err) {{
  return new Response(`<!doctype html><html lang="en"><head><meta charset="utf-8"/><meta name="viewport" content="width=device-width,initial-scale=1"/><meta name="robots" content="noindex,nofollow"/><title>{title} — Locked</title><style>body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;font-family:system-ui,-apple-system,sans-serif;background:#111;color:#eee}}form{{width:100%;max-width:340px;padding:28px;border-radius:14px;background:#1a1a1c;border:1px solid #2c2c30;display:flex;flex-direction:column;gap:12px}}h1{{margin:0;font-size:18px}}p{{margin:0;font-size:13px;color:#9a9aa2}}input{{padding:10px 12px;border-radius:8px;border:1px solid #333;background:#111;color:#fff;font-size:14px}}button{{padding:10px 12px;border-radius:8px;border:0;background:#fff;color:#111;font-weight:600;cursor:pointer}}.err{{color:#f87171;font-size:12px}}</style></head><body><form method="POST" action="/__kiku_auth"><h1>{title}</h1><p>Enter the passcode to view these notes.</p>${{err?'<div class="err">Incorrect passcode. Try again.</div>':''}}<input type="password" name="passcode" placeholder="Passcode" autofocus required/><button type="submit">Unlock</button></form></body></html>`, {{
    status: err ? 401 : 200,
    headers: {{ "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" }}
  }});
}}

export default {{
  async fetch(request, env) {{
    const url = new URL(request.url);
    if (url.pathname === "/robots.txt") {{
      return new Response("User-agent: *\nDisallow: /\n", {{ headers: {{ "Content-Type": "text/plain" }} }});
    }}
    if (url.pathname === "/__kiku_auth" && request.method === "POST") {{
      const fd = await request.formData();
      const got = String(fd.get("passcode") || "");
      const hash = await sha256Hex(got);
      if (safeEq(hash, EXPECTED)) {{
        return new Response(null, {{
          status: 303,
          headers: {{
            "Location": "/",
            "Set-Cookie": `${{COOKIE}}=${{hash}}; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=604800`
          }}
        }});
      }}
      return gatePage(true);
    }}
    const cookie = getCookie(request, COOKIE);
    if (cookie && safeEq(cookie, EXPECTED)) {{
      return env.ASSETS.fetch(request);
    }}
    const auth = request.headers.get("Authorization") || "";
    if (auth.startsWith("Basic ")) {{
      try {{
        const [, pass = ""] = atob(auth.slice(6)).split(":");
        if (safeEq(await sha256Hex(pass), EXPECTED)) return env.ASSETS.fetch(request);
      }} catch {{}}
    }}
    return gatePage(false);
  }}
}};
"#
    )
}

/// Exports all non-trashed notes, whiteboards, and databases in `store`
/// (optionally scoped to `folder_rel`) as a static HTML site in `out_dir`,
/// including `wrangler.jsonc` for Cloudflare Workers Static Assets deployment.
pub fn publish_folder(
    store: &mut Store,
    folder_rel: Option<&str>,
    out_dir: &Path,
    site_title: &str,
) -> anyhow::Result<PublishStats> {
    publish_folder_with_options(store, folder_rel, out_dir, site_title, &PublishOptions::default())
}

pub fn publish_folder_with_options(
    store: &mut Store,
    folder_rel: Option<&str>,
    out_dir: &Path,
    site_title: &str,
    opts: &PublishOptions,
) -> anyhow::Result<PublishStats> {
    let entries = store.list();
    let prefix = folder_rel.map(|r| format!("{}/", r.trim_end_matches('/')));
    let _base_depth = folder_rel.map(|r| r.split('/').count()).unwrap_or(0);
    let docs: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.meta.folder.is_none() && matches!(e.meta.kind, DocKind::Doc | DocKind::Board | DocKind::Table))
        .filter(|e| !is_unpublished(e.props.as_deref()))
        .filter(|e| match &prefix {
            Some(p) => e.meta.rel.starts_with(p),
            None => true,
        })
        .collect();

    let public_dir = out_dir.join("public");
    // Preserve previous asset hash manifest for incremental copies
    let hashes_path = out_dir.join(".kiku-asset-hashes.json");
    let prev_hashes: HashMap<String, String> = std::fs::read_to_string(&hashes_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mut next_hashes: HashMap<String, String> = HashMap::new();

    std::fs::create_dir_all(&public_dir)?;
    // Remove stale .html files from previous exports while keeping cached .assets/ intact
    if let Ok(rd) = std::fs::read_dir(&public_dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|x| x.to_str()) == Some("html") {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    std::fs::write(public_dir.join("style.css"), format!("{SITE_CSS}\n.board-canvas {{ background: var(--surface); border: 1px solid var(--border); border-radius: 10px; padding: 16px; overflow: auto; }}\n.board-canvas svg {{ max-width: 100%; height: auto; display: block; margin: 0 auto; }}\n.db-wrap {{ overflow-x: auto; }}\n"))?;
    std::fs::write(public_dir.join("app.js"), SITE_JS)?;
    let has_passcode = opts.passcode.as_deref().is_some_and(|p| !p.trim().is_empty())
        || opts.passcode_hash.as_deref().is_some_and(|h| !h.trim().is_empty());
    let robots_private = opts.noindex || has_passcode;
    std::fs::write(
        public_dir.join("robots.txt"),
        if robots_private { "User-agent: *\nDisallow: /\n" } else { "User-agent: *\nAllow: /\n" },
    )?;
    let html_theme_attr = match opts.default_theme.as_str() {
        "dark" => " data-theme=\"dark\"",
        "light" => " data-theme=\"light\"",
        _ => "",
    };
    let robots_meta = if robots_private { "<meta name=\"robots\" content=\"noindex,nofollow\"/>\n" } else { "" };

    let mut used_slugs = HashSet::new();
    let mut id_to_href: HashMap<String, String> = HashMap::new();
    for e in &docs {
        let slug = slug_for_entry(e, &mut used_slugs);
        id_to_href.insert(e.id.clone(), format!("{slug}.html"));
    }

    // Build hierarchical folder tree and sort naturally (1, 2, ..., 10, 11)
    let mut tree = NavFolder::new(site_title.to_string());
    for e in &docs {
        let Some(href) = id_to_href.get(&e.id) else { continue };
        let rel = match &prefix {
            Some(p) => e.meta.rel.strip_prefix(p).unwrap_or(&e.meta.rel),
            None => e.meta.rel.as_str(),
        };
        let mut segments: Vec<String> = rel.split('/').filter(|s| !s.is_empty()).map(str::to_string).collect();
        if !segments.is_empty() {
            segments.pop(); // remove filename
        }
        tree.insert(&segments, e, href.clone(), segments.clone());
    }
    tree.sort_natural();

    let mut ordered_docs: Vec<(&Entry, String, Vec<String>)> = Vec::with_capacity(docs.len());
    tree.flatten(&mut ordered_docs);

    // Build backlinks map: target_id -> Vec<(source_title, source_href)>
    let mut backlinks: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (e, src_href, _) in &ordered_docs {
        let mut seen_targets = HashSet::new();
        for link in &e.links {
            if seen_targets.insert(link.target.clone()) && id_to_href.contains_key(&link.target) && link.target != e.id {
                backlinks
                    .entry(link.target.clone())
                    .or_default()
                    .push((e.title.clone(), src_href.clone()));
            }
        }
    }

    let mut assets_needed = HashSet::new();
    let top = store.top_dir().to_path_buf();
    let mut first_html: Option<String> = None;
    let total_pages = ordered_docs.len();
    const SEARCH_SVG: &str = r#"<svg class="search-ic" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/></svg>"#;

    for (idx, (e, href, folder_path)) in ordered_docs.iter().enumerate() {
        let body_html = match e.meta.kind {
            DocKind::Board => store
                .file_path(&e.id)
                .and_then(|p| render_board_html(&p, &top).ok())
                .unwrap_or_else(|| "<p>Unable to render whiteboard.</p>".into()),
            DocKind::Table => store
                .file_path(&e.id)
                .and_then(|p| render_database_html(&p).ok())
                .unwrap_or_else(|| "<p>Unable to render database.</p>".into()),
            _ => {
                let doc: Document = store.load(&e.id)?;
                render_blocks(&doc.blocks, &id_to_href, &mut assets_needed)
            }
        };

        let mut nav_html = String::new();
        tree.render_html(&e.id, &mut nav_html);

        let mut crumbs = format!("<span>{}</span>", html_escape(site_title));
        for seg in folder_path {
            crumbs.push_str(&format!("<span class=\"crumb-sep\">/</span><span>{}</span>", html_escape(seg)));
        }
        crumbs.push_str(&format!("<span class=\"crumb-sep\">/</span><span class=\"crumb-cur\">{}</span>", html_escape(&e.title)));

        let prev_html = if idx > 0 {
            let (pe, phref, _) = &ordered_docs[idx - 1];
            format!("<a class=\"prev\" href=\"{}\"><span class=\"p-dir\">← Previous</span><span class=\"p-title\">{}</span></a>", html_escape(phref), html_escape(&pe.title))
        } else {
            String::new()
        };
        let next_html = if idx + 1 < total_pages {
            let (ne, nhref, _) = &ordered_docs[idx + 1];
            format!("<a class=\"next\" href=\"{}\"><span class=\"p-dir\">Next →</span><span class=\"p-title\">{}</span></a>", html_escape(nhref), html_escape(&ne.title))
        } else {
            String::new()
        };
        let pager_html = if !prev_html.is_empty() || !next_html.is_empty() {
            format!("<nav class=\"pager\">{prev_html}{next_html}</nav>")
        } else {
            String::new()
        };

        let backlinks_html = match backlinks.get(&e.id) {
            Some(list) if !list.is_empty() => {
                let links = list
                    .iter()
                    .map(|(t, h)| format!("<a href=\"{}\">{}</a>", html_escape(h), html_escape(t)))
                    .collect::<Vec<_>>()
                    .join("");
                format!("<section class=\"backlinks\"><h3>Linked Mentions</h3>{links}</section>")
            }
            _ => String::new(),
        };

        let title_icon = e
            .icon
            .as_deref()
            .map(|ic| format!("<span>{}</span> ", html_escape(ic)))
            .unwrap_or_default();

        let page_html = format!(
            "<!doctype html>\n<html lang=\"en\"{html_theme_attr}>\n<head>\n<meta charset=\"utf-8\"/>\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1,viewport-fit=cover\"/>\n{robots_meta}<title>{} — {}</title>\n<link rel=\"stylesheet\" href=\"style.css\"/>\n</head>\n<body>\n<div id=\"kiku-backdrop\" class=\"sb-backdrop\"></div>\n<aside>\n<div class=\"sb-head\"><h2>{}</h2><span class=\"sb-count\">{total_pages}</span></div>\n<div class=\"sb-controls\"><div class=\"sb-search\">{SEARCH_SVG}<input id=\"kiku-search\" type=\"search\" placeholder=\"Search pages… (⌘K)\"/><button id=\"kiku-clear\" class=\"sb-clear\" type=\"button\" aria-label=\"Clear\">×</button></div><button id=\"kiku-sort\" class=\"sort-btn\" type=\"button\" title=\"Sort pages\">A–Z</button></div>\n<nav id=\"kiku-nav\">\n{nav_html}<div id=\"kiku-empty\" class=\"nav-empty\">No matching pages</div>\n</nav>\n<div class=\"sb-foot\"><span>Published with Kiku</span><button id=\"kiku-theme-btn\" class=\"theme-btn\" type=\"button\">Theme</button></div>\n</aside>\n<div class=\"shell\">\n<header class=\"topbar\"><button id=\"kiku-menu-btn\" class=\"menu-toggle\" type=\"button\" aria-label=\"Menu\">☰</button>{crumbs}</header>\n<main>\n<h1 class=\"page-title\">{title_icon}{}</h1>\n{body_html}\n{pager_html}\n{backlinks_html}\n</main>\n</div>\n<script src=\"app.js\"></script>\n</body>\n</html>\n",
            html_escape(&e.title),
            html_escape(site_title),
            html_escape(site_title),
            html_escape(&e.title),
        );
        std::fs::write(public_dir.join(href), &page_html)?;
        if idx == 0 {
            first_html = Some(page_html);
        }
    }

    if let Some(index_html) = first_html {
        std::fs::write(public_dir.join("index.html"), index_html)?;
    } else {
        std::fs::write(
            public_dir.join("index.html"),
            format!("<!doctype html><html><head><meta charset=\"utf-8\"/><title>{}</title><link rel=\"stylesheet\" href=\"style.css\"/></head><body><main><h1>{}</h1><p>No notes found in this folder.</p></main></body></html>", html_escape(site_title), html_escape(site_title)),
        )?;
    }

    // Copy referenced .assets/ incrementally using file size + mtime fingerprint
    let top = store.top_dir().to_path_buf();
    let mut assets_copied = 0usize;
    let mut skipped_assets = 0usize;
    let mut total_bytes = 0u64;
    for rel in assets_needed {
        let src = top.join(&rel);
        if src.is_file() {
            let meta = std::fs::metadata(&src)?;
            let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
            let fp = format!("{}:{mtime}", meta.len());
            let dst = public_dir.join(&rel);
            total_bytes += meta.len();
            if prev_hashes.get(&rel).map(String::as_str) == Some(fp.as_str()) && dst.is_file() {
                skipped_assets += 1;
                next_hashes.insert(rel, fp);
                continue;
            }
            if let Some(p) = dst.parent() {
                std::fs::create_dir_all(p)?;
            }
            if std::fs::copy(&src, &dst).is_ok() {
                assets_copied += 1;
                next_hashes.insert(rel, fp);
            }
        }
    }
    if let Ok(j) = serde_json::to_string_pretty(&next_hashes) {
        let _ = std::fs::write(&hashes_path, j);
    }

    // Include HTML/CSS/JS size in total_bytes
    if let Ok(rd) = std::fs::read_dir(&public_dir) {
        for ent in rd.flatten() {
            if let Ok(m) = ent.metadata() && m.is_file() {
                total_bytes += m.len();
            }
        }
    }

    // Cloudflare Workers Static Assets configuration
    let raw_slug = opts.slug.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(site_title);
    let clean_slug: String = raw_slug
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let worker_name = if clean_slug.is_empty() {
        "kiku-publish".to_string()
    } else if clean_slug.starts_with("kiku-") {
        clean_slug
    } else {
        format!("kiku-{clean_slug}")
    };

    let custom_route = opts
        .custom_domain
        .as_deref()
        .map(|d| d.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/'))
        .filter(|d| !d.is_empty())
        .map(|d| format!(",\n  \"routes\": [{{ \"pattern\": \"{d}\", \"custom_domain\": true }}]"))
        .unwrap_or_default();

    let effective_hash = opts
        .passcode
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(sha256_hex)
        .or_else(|| opts.passcode_hash.as_deref().map(str::trim).filter(|h| !h.is_empty()).map(str::to_string));

    let worker_js_path = out_dir.join("worker.js");
    let wrangler = if let Some(hash) = effective_hash {
        std::fs::write(&worker_js_path, passcode_worker_js(&hash, site_title))?;
        format!(
            "{{\n  \"name\": \"{worker_name}\",\n  \"main\": \"./worker.js\",\n  \"compatibility_date\": \"2025-12-01\",\n  \"assets\": {{\n    \"directory\": \"./public\",\n    \"binding\": \"ASSETS\",\n    \"run_worker_first\": true\n  }}{custom_route}\n}}\n"
        )
    } else {
        let _ = std::fs::remove_file(&worker_js_path);
        format!(
            "{{\n  \"name\": \"{worker_name}\",\n  \"compatibility_date\": \"2025-12-01\",\n  \"assets\": {{\n    \"directory\": \"./public\"\n  }}{custom_route}\n}}\n"
        )
    };
    std::fs::write(out_dir.join("wrangler.jsonc"), wrangler)?;

    Ok(PublishStats {
        pages: docs.len(),
        assets: assets_copied + skipped_assets,
        skipped_assets,
        total_bytes,
        out_dir: out_dir.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Document, RichText};

    #[test]
    fn publishes_notes_with_links_and_backlinks() {
        let dir = std::env::temp_dir().join(format!("kiku-pub-{}", uuid::Uuid::new_v4()));
        let mut store = Store::open_at(dir.clone()).unwrap();
        let target_id = store
            .create_markdown(
                &Document {
                    title: RichText::plain("Target Note"),
                    blocks: vec![Block::text("Target body")],
                    ..Default::default()
                },
                "",
            )
            .unwrap();
        store
            .create_markdown(
                &Document {
                    title: RichText::plain("Source Note"),
                    blocks: vec![Block::text("See [[Target Note]]")],
                    ..Default::default()
                },
                "",
            )
            .unwrap();

        let out = dir.join("_published");
        let stats = publish_folder(&mut store, None, &out, "My Notes").unwrap();
        assert_eq!(stats.pages, 2);
        assert!(out.join("wrangler.jsonc").is_file());
        assert!(out.join("public/index.html").is_file());
        let target_html = std::fs::read_to_string(out.join("public/target-note.html")).unwrap();
        assert!(target_html.contains("Target Note"));
        assert!(target_html.contains("Source Note"));
        let _ = target_id;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn publish_options_passcode_noindex_theme_and_draft_filter() {
        let dir = std::env::temp_dir().join(format!("kiku-pub-opts-{}", uuid::Uuid::new_v4()));
        let mut store = Store::open_at(dir.clone()).unwrap();
        store
            .create_markdown(
                &Document {
                    title: RichText::plain("Public Note"),
                    blocks: vec![Block::text("Hello public")],
                    ..Default::default()
                },
                "",
            )
            .unwrap();
        assert!(is_unpublished(Some("draft: true")));
        assert!(is_unpublished(Some("published: false")));
        assert!(is_unpublished(Some("unlisted: true")));
        assert!(!is_unpublished(Some("published: true")));

        let out = dir.join("_published");
        let opts = PublishOptions {
            slug: Some("custom-slug".into()),
            custom_domain: None,
            passcode: Some("my-secret-pass".into()),
            passcode_hash: None,
            noindex: true,
            default_theme: "dark".into(),
        };
        let stats = publish_folder_with_options(&mut store, None, &out, "My Site", &opts).unwrap();
        assert_eq!(stats.pages, 1);

        let wrangler = std::fs::read_to_string(out.join("wrangler.jsonc")).unwrap();
        assert!(wrangler.contains("\"name\": \"kiku-custom-slug\""));
        assert!(wrangler.contains("\"main\": \"./worker.js\""));
        assert!(wrangler.contains("\"run_worker_first\": true"));

        let worker_js = std::fs::read_to_string(out.join("worker.js")).unwrap();
        assert!(!worker_js.contains("my-secret-pass"));
        assert!(worker_js.contains(&sha256_hex("my-secret-pass")));

        let robots = std::fs::read_to_string(out.join("public/robots.txt")).unwrap();
        assert!(robots.contains("Disallow: /"));

        let index = std::fs::read_to_string(out.join("public/index.html")).unwrap();
        assert!(index.contains("data-theme=\"dark\""));
        assert!(index.contains("noindex,nofollow"));
        assert!(index.contains("Public Note"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
