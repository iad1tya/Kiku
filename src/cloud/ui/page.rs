use super::*;
use crate::design::{Avatar, Button, ButtonSize, Card, Item, Notice, Progress, Separator, Spinner, alpha, color, geo, icon};
use gpui::FontWeight;
use crate::settings::group;
use fdl_core::remote::cloud::api::{DeletedLibrary, Export, Library, Session};
use gpui::prelude::FluentBuilder;

pub struct Local { pub rows: std::collections::HashMap<String, (String, AnyElement)>, pub add: AnyElement, pub drives: std::collections::HashMap<String, String> }

pub fn drive_name(id: &str) -> String {
    match id {
        "icloud" => tr("iCloud 云盘", "iCloud Drive").into(),
        "google" => tr("Google 云端硬盘", "Google Drive").into(),
        "nutstore" => tr("坚果云", "Nutstore").into(),
        "baidu" => tr("百度网盘", "Baidu Netdisk").into(),
        "onedrive" => "OneDrive".into(),
        "dropbox" => "Dropbox".into(),
        "box" => "Box".into(),
        other => other.to_string(),
    }
}

pub fn drive_note(id: &str, on: bool) -> String {
    let n = drive_name(id);
    match (id == "icloud", on) {
        (true, false) => crate::localized_format!("这个文件夹在{}里，已经在你的苹果设备之间同步。只在苹果设备上用，可以不开 Kiku 同步；要在 Windows、安卓或网页上用，再打开。", "This folder is in {}, so your Apple devices already keep it in sync. If you only use Apple devices, you can leave Kiku sync off; turn it on to use it on Windows, Android or the web.", n),
        (false, false) => crate::localized_format!("这个文件夹已经由 {} 同步。只在装了 {} 的电脑上用，可以不开 Kiku 同步；要在手机或网页上用，再打开。", "{} already keeps this folder in sync. If you only use it on computers with {}, you can leave Kiku sync off; turn it on to use it on your phone or the web.", n, n),
        (_, true) => crate::localized_format!("这个文件夹也由 {} 同步，云端会各存一份。同一篇在两台设备上同时改时，Kiku 会合并，{} 可能另存一份冲突副本。", "{} also keeps this folder in sync, so there are two copies in the cloud. If the same note changes on two devices at once, Kiku merges it, and {} may keep a conflict copy.", n, n),
    }
}

pub fn page(s: &CloudStatus, on: &OnAct, local: Option<Local>, server: Option<Div>) -> Div {
    let g = geo();
    let body = div().w_full().flex().flex_col().gap(px(g.section_gap)).children(server);
    match &s.account {
        AccountState::SignedOut => body.child(signed_out(s.sign_in_error.as_deref(), on)).children(local.map(|l| folders(s, on, Some(l)))),
        AccountState::SigningIn => body.child(signing_in(on)).children(local.map(|l| folders(s, on, Some(l)))),
        AccountState::SignedIn { email, name, picture } => body
            .child(account(name, email, picture.clone(), s, on))
            .child(folders(s, on, local))
            .children((!s.elsewhere.is_empty()).then(|| elsewhere(&s.elsewhere, on)))
            .child(footer(true, on)),
        AccountState::Expired { email } => body
            .child(account("", email, None, s, on))
            .child(folders(s, on, local))
            .child(footer(false, on)),
    }
}

fn text_sm(s: impl Into<SharedString>) -> Div { div().text_size(px(geo().text)).line_height(px(geo().text * 1.5)).child(crate::ui::ui_para(s.into())) }

fn hero(icon_el: AnyElement, title: &str, text: &str, actions: Vec<AnyElement>) -> Card {
    Card::new("sync-hero").w_full().items_center().px(px(32.)).py(px(36.)).gap(px(12.))
        .child(div().size(px(48.)).rounded_full().bg(color::muted()).flex().items_center().justify_center().child(icon_el))
        .child(div().pt(px(4.)).text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child(title.to_string()))
        .child(text_sm(text.to_string()).max_w(px(420.)).text_center().text_color(color::muted_foreground()))
        .child(div().pt(px(8.)).flex().flex_wrap().justify_center().gap(px(8.)).children(actions))
}

pub fn signed_out(error: Option<&str>, on: &OnAct) -> Card {
    let g = geo();
    let step = |n: &'static str, title: &'static str, body: &'static str| {
        div().w_full().flex().items_start().gap(px(8.))
            .child(div().text_size(px(g.text)).line_height(px(g.text * 1.5)).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child(n))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.))
                .child(div().text_size(px(g.text)).line_height(px(g.text * 1.5)).font_weight(FontWeight::MEDIUM).text_color(color::foreground()).child(title))
                .child(div().text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(color::muted_foreground()).child(crate::ui::ui_para(body))))
    };
    let card = Card::new("sync-hero").w_full().px(px(g.item_px)).py(px(g.item_py)).gap(px(12.))
        .child(div().text_size(px(15.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child("Sync with your own Cloudflare Worker"))
        .child(text_sm("Your notes stay local files on your Mac and sync through your own free Cloudflare Worker and D1 database (no R2 or card required).").text_color(color::muted_foreground()))
        .child(Separator::new())
        .child(div().w_full().flex().flex_col().gap(px(10.))
            .child(step("1.", "Deploy to Cloudflare (One-Click)", "Click \"Deploy to Cloudflare\" below, sign in to your free Cloudflare account, and authorize GitHub. Cloudflare will automatically build and deploy your sync Worker."))
            .child(step("2.", "Set SYNC_TOKEN & copy Worker URL", "In your Cloudflare Worker dashboard, open Settings › Variables and Secrets, add a secret named SYNC_TOKEN (any password you choose), and copy your live Worker URL (e.g. https://kiku-sync.yourname.workers.dev)."))
            .child(step("3.", "Paste & turn on folder sync", "Paste your Worker URL and SYNC_TOKEN above, then toggle sync on for any folder under Folders on this computer below. Use the same URL and token on your other devices.")))
        .child(div().w_full().pt(px(2.)).pl(px(20.)).flex().items_center().gap(px(8.))
            .child(Button::primary("sync-deploy-cf").sized(ButtonSize::Sm).label("Deploy to Cloudflare").on_click(send(on, Act::DeployCloudflare))));
    let Some(e) = error else { return card };
    let text = unreachable_text(e, !web() && !cfg!(target_os = "ios")).unwrap_or_else(|| format!("Sync error: {e}"));
    card.child(div().w_full().child(Notice::new(text)))
}

pub fn unreachable_text(e: &str, field: bool) -> Option<String> {
    let rest = e.strip_prefix("unreachable:")?;
    let (who, said) = rest.split_once(':').unwrap_or((rest, ""));
    let host = fdl_core::remote::cloud::local::host(&fdl_core::remote::cloud::local::api_base());
    let text = match (who == "google", field) {
        (true, true) => tr("连不上 Google 的登录服务器。浏览器能打开 Google 而 Kiku 不行，多半是代理只对浏览器生效：请在 设置 › 网络与隐私 ›「网络代理」填代理软件的地址（如 127.0.0.1:7890），或打开代理软件的 TUN 模式，再登录一次。", "Couldn’t reach Google’s sign-in servers. If your browser can open Google but Kiku can’t, your proxy probably applies to the browser only: enter your proxy app’s address under Settings › Network & Privacy › Proxy (such as 127.0.0.1:7890), or turn on its TUN mode, then sign in again.").to_string(),
        (true, false) => tr("连不上 Google 的登录服务器。如果用了代理，请打开代理软件的 TUN 模式，再登录一次。", "Couldn’t reach Google’s sign-in servers. If you use a proxy, turn on its TUN mode, then sign in again.").to_string(),
        (false, true) => format!("Couldn’t reach Kiku’s sync server ({host}). Check your connection or custom server URL; if you use a proxy, enter its address under Settings › Network & Privacy › Proxy, or turn on its TUN mode, then try again."),
        (false, false) => format!("Couldn’t reach Kiku’s sync server ({host}). Check your connection or custom server URL, then try again."),
    };
    Some(if said.trim().is_empty() { text.to_string() } else { format!("{text}\n{}", said.trim()) })
}

pub fn signing_in(on: &OnAct) -> Card {
    hero(Spinner::new(22.).id("sync-signing-in").color(color::foreground()).into_any_element(),
        tr("请在浏览器中完成登录", "Finish signing in in your browser"),
        tr("登录完成后回到这里，会自动继续。", "Come back here when you’re done; Kiku carries on by itself."),
        vec![Button::outline("sync-cancel").label(tr("取消", "Cancel")).on_click(send(on, Act::CancelSignIn)).into_any_element()])
}

pub fn account(name: &str, email: &str, picture: Option<String>, s: &CloudStatus, on: &OnAct) -> Card {
    let g = geo();
    let expired = matches!(s.account, AccountState::Expired { .. });
    let who = if name.is_empty() { email } else { name };
    let mut card = Card::new("sync-account").w_full()
        .child(div().w_full().px(px(g.item_px)).py(px(g.item_py)).flex().items_center().gap(px(12.))
            .child(Avatar::new(who).picture(picture).sized(40.))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.))
                .when(!name.is_empty(), |d| d.child(div().text_size(px(g.text)).line_height(px(g.text * 1.375)).font_weight(FontWeight::MEDIUM).text_color(color::foreground()).truncate().child(name.to_string())))
                .child(div().text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(color::muted_foreground()).truncate().child(email.to_string()))));
    if expired {
        card = card.child(Separator::new()).child(div().px(px(g.item_px)).py(px(g.item_py)).child(Notice::new(if phone_like() { tr("登录已过期。文件夹照常在这台设备上使用，重新登录后自动补传改动。", "Your sign-in has expired. Folders keep working on this device, and changes upload once you sign in again.") } else { tr("登录已过期。文件夹照常在这台电脑上使用，重新登录后自动补传改动。", "Your sign-in has expired. Folders keep working on this computer, and changes upload once you sign in again.") }).plain()
            .action(Button::primary("sync-sign-in-again").sized(ButtonSize::Sm).label(tr("重新登录", "Sign in again")).on_click(send(on, Act::SignInAgain)))));
    }
    if let Some(u) = &s.usage {
        let q = u.quota.max(1) as f32;
        let full = u.current + u.history >= u.quota;
        let legend = |c: Hsla, label: String| div().flex().items_center().gap(px(6.)).child(div().size(px(8.)).rounded_full().bg(c)).child(label);
        card = card.child(Separator::new()).child(div().w_full().px(px(g.item_px)).py(px(g.item_py)).flex().flex_col().gap(px(10.))
            .child(div().flex().items_baseline().justify_between().gap(px(12.))
                .child(div().text_size(px(g.text)).line_height(px(g.text * 1.375)).text_color(color::foreground()).child(tr("云空间", "Cloud storage")))
                .child(div().text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(if full { color::warning_foreground() } else { color::muted_foreground() })
                    .child(crate::localized_format!("已用 {} / {}", "{} of {} used", size(u.current + u.history), size(u.quota)))))
            .child(Progress::new(u.current as f32 / q).then(u.history as f32 / q))
            .child(div().flex().flex_wrap().gap_x(px(16.)).gap_y(px(4.)).text_size(px(g.text_xs)).line_height(px(16.)).text_color(color::muted_foreground())
                .child(legend(color::primary(), crate::localized_format!("当前文件 {}", "Current files {}", size(u.current))))
                .child(legend(alpha(color::primary(), 0.45), crate::localized_format!("历史版本 {}", "Version history {}", size(u.history)))))

            .when(s.space.is_none() && !web() && !phone_like() && !expired, |d| d.child(div().flex().child(Button::outline("sync-manage-space").sized(ButtonSize::Sm).label(tr("管理空间", "Manage Storage")).on_click(send(on, Act::ManageSpace))))));
    }
    card
}

pub fn sign_ins(s: &CloudStatus, on: &OnAct) -> Div {
    let only = s.sign_ins.len() < 2;
    let rows = [("google", "Google"), ("apple", "Apple")].into_iter().map(|(p, name)| {
        let id = SharedString::from(format!("sync-sign-in-method-{p}"));
        let (desc, button) = match s.sign_ins.iter().find(|m| m.provider == p) {
            Some(m) => (if only { crate::localized_format!("{} · 唯一的登录方式，不能移除", "{} · your only way to sign in, so it stays", m.email) } else { m.email.clone() },
                Button::outline(id).sized(ButtonSize::Sm).label(tr("移除", "Remove")).disabled(only).on_click(send(on, Act::RemoveSignIn(p.into())))),
            None if s.adding.as_deref() == Some(p) => (tr("正在等待登录完成…", "Waiting for the sign-in to finish…").to_string(),
                Button::outline(id).sized(ButtonSize::Sm).label(tr("取消", "Cancel")).on_click(send(on, Act::CancelAdd))),
            None => (tr("添加后，用它也能登录这个账号。", "Add it to sign in to this account with it too.").to_string(),
                Button::outline(id).sized(ButtonSize::Sm).label(tr("添加", "Add")).disabled(s.adding.is_some()).on_click(send(on, Act::AddSignIn(p.into())))),
        };
        div().w_full().child(Item::new(name.to_string()).description(Some(desc)).child(button)).into_any_element()
    }).collect();
    group("sync-sign-ins", Some(tr("登录方式", "Ways to sign in")), rows)
}

pub fn added_text(provider: &str) -> String {
    let name = match provider { "apple" => "Apple", "email" => tr("邮箱", "Email"), _ => "Google" };
    crate::localized_format!("已添加 {}，以后用它也能登录这个账号。", "{} added. You can sign in to this account with it from now on.", name)
}

pub fn link_error_text(code: &str) -> String {
    match code {
        "in_use" => tr("这个账号已经用来登录另一个有文件夹的 Kiku 账号，不能合到这里。可以先用它登录那个账号，删掉那里的文件夹或注销它，再回来添加。", "That account already signs in to another Kiku account that has folders, so it can’t join this one. Sign in with it, remove that account’s folders or delete it, then add it here.").to_string(),
        "has_one" => tr("这个账号已经有一个同类的登录方式，先移除它再添加。", "This account already has a sign-in of that kind. Remove it first, then add the new one.").to_string(),
        "signed_out" => tr("登录已失效，请重新登录后再添加。", "You’re signed out. Sign in again, then add it.").to_string(),
        "failed" => tr("没能添加登录方式，请再试一次。", "Couldn’t add the sign-in. Please try again.").to_string(),
        m => unreachable_text(m, !web() && !cfg!(target_os = "ios")).unwrap_or_else(|| format!("{}{m}", tr("没能添加登录方式：", "Couldn’t add the sign-in: "))),
    }
}

pub fn folder_row(f: &FolderSync, quota: Option<u64>, signed_in: bool, on: &OnAct, local: Option<(String, AnyElement)>, drive: Option<&str>) -> Div {
    let g = geo();
    let synced = f.library.is_some();
    let attention = attention(f, quota);
    let line = match &attention { Some((s, _)) => crate::localized_format!("需要处理：{}", "Needs attention: {}", s), None => state_line(f) };
    let (place, menu) = local.map_or((None, None), |(p, m)| (Some(p), Some(m)));
    let id = SharedString::from(format!("sync-folder-{}", f.key));
    let (k, now) = (f.key.clone(), !synced);
    let switch = crate::settings::switch(id.clone(), synced).when(signed_in, |d| d.on_click(send(on, Act::Toggle(k, now)))).when(!signed_in, |d| d.opacity(0.5).cursor_default());
    let lead = match &f.state {
        SyncState::Syncing { phase, .. } if *phase != Phase::Checking => Some(Spinner::new(14.).id(SharedString::from(format!("{id}-spin"))).into_any_element()),
        SyncState::Offline => Some(icon("cloud-slash", 14., color::muted_foreground()).into_any_element()),
        SyncState::Attention(_) => Some(crate::design::StatusDot::new().into_any_element()),
        _ => None,
    };
    let progress = progress(&f.state);
    let paused = matches!(f.state, SyncState::Paused { .. });
    div().w_full().flex().flex_col()
        .child(div().w_full().px(px(g.item_px)).py(px(g.item_py)).flex().items_center().gap(px(14.))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.))
                .child(div().text_size(px(g.text)).line_height(px(g.text * 1.375)).text_color(color::foreground()).truncate().child(crate::ui::ui_text(f.name.clone())))

                .children(place.map(|p| div().text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(color::muted_foreground()).truncate().child(p)))
                .child(div().flex().items_start().gap(px(6.)).text_size(px(g.text)).line_height(px(g.text * 1.5))
                    .text_color(if attention.is_some() { color::foreground() } else { color::muted_foreground() })
                    .children(lead.map(|l| div().h(px(g.text * 1.5)).flex().items_center().child(l)))
                    .child(div().flex_1().min_w_0().child(crate::ui::ui_para(line))))
                .children(drive.map(|d| div().flex().items_start().gap(px(6.)).text_size(px(g.text_xs)).line_height(px(g.text_xs * 1.5)).text_color(color::muted_foreground())
                    .child(div().h(px(g.text_xs * 1.5)).flex().items_center().child(icon("info", 12., color::muted_foreground())))
                    .child(div().flex_1().min_w_0().child(crate::ui::ui_para(drive_note(d, synced)))))))
            .children(menu)

            .when(!crate::cloud::sync_first(), |d| d.child(switch)))
        .when_some(progress, |d, p| d.child(div().w_full().px(px(g.item_px)).pb(px(g.item_py)).flex().items_center().gap(px(12.))
            .child(Progress::new(p).id(SharedString::from(format!("{id}-progress"))).flex_1())

            .when(!web(), |d| d.child(Button::outline(SharedString::from(format!("{id}-pause"))).sized(ButtonSize::Sm).label(if paused { tr("继续", "Resume") } else { tr("暂停", "Pause") })
                .on_click(send(on, Act::Pause(f.key.clone(), !paused)))))))
        .when_some(attention, |d, (_, fixes)| d.child(div().w_full().px(px(g.item_px)).pb(px(g.item_py)).flex().gap(px(8.)).children(fix_buttons(&id, fixes, on))))
}

fn web() -> bool { crate::cloud::web_client() }

fn phone_like() -> bool { crate::cloud::sync_first() }

pub fn folders(s: &CloudStatus, on: &OnAct, local: Option<Local>) -> Div {
    let signed_in = matches!(s.account, AccountState::SignedIn { .. });
    let quota = s.usage.map(|u| u.quota);
    let (mut places, add, drives) = local.map_or((Default::default(), None, Default::default()), |l| (l.rows, Some(l.add), l.drives));
    let mut rows: Vec<AnyElement> = if s.folders.is_empty() {
        vec![div().px(px(geo().item_px)).py(px(geo().item_py)).text_size(px(geo().text)).text_color(color::muted_foreground()).child(if web() { tr("这个浏览器里还没有打开文件夹。", "No folders are open in this browser yet.") } else if phone_like() { tr("这台设备上还没有文件夹。", "There are no folders on this device yet.") } else { tr("这台电脑上还没有文件夹。", "There are no folders on this computer yet.") }).into_any_element()]
    } else { s.folders.iter().map(|f| folder_row(f, quota, signed_in, on, places.remove(&f.key), drives.get(&f.key).map(String::as_str)).into_any_element()).collect() };
    rows.extend(add);
    group("sync-folders", Some(if web() { tr("在这个浏览器中打开的文件夹", "Folders open in this browser") } else if phone_like() { tr("这台设备上的文件夹", "Folders on this device") } else { tr("这台电脑上的文件夹", "Folders on this computer") }), rows)
}

pub fn elsewhere_row(l: &Library, on: &OnAct) -> Div {
    let files = crate::localized_count!(l.files as usize, "{} 个文件", "{} file", "{} files", count(l.files));
    let desc = format!("{} · {files} · {}", size(l.bytes), crate::localized_format!("更新于 {}", "Changed {}", ago(l.updated)));
    div().w_full().child(Item::new(l.name.clone()).description(Some(desc))
        .child(Button::outline(SharedString::from(format!("sync-download-{}", l.id))).sized(ButtonSize::Sm).icon("cloud-download").label(if web() { tr("在这个浏览器中打开", "Open in this browser") } else if phone_like() { tr("同步到这台设备", "Sync to this device") } else { tr("同步到这台电脑", "Sync to this computer") })
            .on_click(send(on, Act::SyncHere(l.id.clone(), l.name.clone())))))
}

pub fn elsewhere(libs: &[Library], on: &OnAct) -> Div {
    group("sync-elsewhere", Some(tr("云端的其他文件夹", "More folders in the cloud")), libs.iter().map(|l| elsewhere_row(l, on).into_any_element()).collect())
}

pub fn devices(list: &[Session], on: &OnAct) -> Div {
    let mut rows: Vec<AnyElement> = list.iter().map(|d| {
        let kind = match d.kind.as_str() { "app" => tr("Kiku 应用", "Kiku app"), "cli" => tr("命令行", "Command line"), "web" => tr("网页", "Web"), k => k };
        let name = if d.device_name.is_empty() { kind.to_string() } else { d.device_name.clone() };
        let used = if d.current { if web() { tr("这个浏览器", "This browser") } else if phone_like() { tr("这台设备", "This device") } else { tr("这台电脑", "This computer") }.to_string() } else { crate::localized_format!("上次使用 {}", "Last used {}", ago(d.last_seen)) };
        let desc = [kind.to_string(), d.app_version.clone(), used].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");

        let act = if d.current { Act::SignOut } else { Act::SignOutDevice(d.id.clone()) };
        div().w_full().child(Item::new(name).description(Some(desc))
            .child(Button::outline(SharedString::from(format!("sync-device-{}", d.id))).sized(ButtonSize::Sm).label(tr("退出", "Sign out")).on_click(send(on, act))))
            .into_any_element()
    }).collect();
    rows.push(div().w_full().child(Item::new(tr("退出所有设备", "Sign out everywhere").to_string())
        .description(Some(if web() { tr("包括这个浏览器（这里的副本会被清除）。其他设备上的文件夹都会保留，重新登录后接着同步。", "This browser too (its copies are cleared). Folders stay on every other device and sync again once you sign in there.") } else if phone_like() { tr("包括这台设备。各设备上的文件夹都会保留，重新登录后接着同步。", "This device too. Folders stay on every device and sync again once you sign in there.") } else { tr("包括这台电脑。各设备上的文件夹都会保留，重新登录后接着同步。", "This computer too. Folders stay on every device and sync again once you sign in there.") }.to_string()))
        .child(Button::destructive("sync-sign-out-everywhere").sized(ButtonSize::Sm).label(tr("全部退出", "Sign out all")).on_click(send(on, Act::SignOutEverywhere)))).into_any_element());
    group("sync-devices", Some(tr("登录的设备", "Where you’re signed in")), rows)
}

pub fn deleted_row(d: &DeletedLibrary, on: &OnAct) -> Div {
    let l = &d.library;

    let left = d.purge_at.saturating_sub(crate::time::now_ms()).div_ceil(86_400_000).clamp(1, 30);
    let desc = format!("{} · {} · {}", size(l.bytes), crate::localized_format!("删除于 {}", "Removed {}", ago(d.deleted)),
        crate::localized_count!(left as usize, "{} 天后彻底删除", "deleted for good in {} day", "deleted for good in {} days", left));
    div().w_full().child(Item::new(l.name.clone()).description(Some(desc))
        .child(Button::outline(SharedString::from(format!("sync-restore-{}", l.id))).sized(ButtonSize::Sm).label(tr("找回", "Restore"))
            .on_click(send(on, Act::Restore(l.id.clone())))))
}

pub fn space(v: &SpaceView, s: &CloudStatus, on: &OnAct) -> Div {
    let g = geo();
    let intro = div().w_full().px(px(g.item_px)).py(px(g.item_py)).text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(color::muted_foreground())
        .child(crate::ui::ui_para(tr("云端存着同步的文件夹里的所有文件，包括回收站。删掉的文件作为历史版本保留 30 天，清除历史版本后空间马上释放。删掉页面后，它用到的图片仍留在文件夹里：清空回收站，再检查未使用资源，就能把它们删掉。", "The cloud holds every file in your synced folders, the Trash included. Deleted files are kept as version history for 30 days; clearing the history frees the space at once. Pictures used by deleted pages stay in the folder: empty the Trash, then check for unused assets to remove them.")))
        .into_any_element();
    let Some(sp) = &v.space else {
        let wait = div().w_full().px(px(g.item_px)).py(px(g.item_py)).flex().items_center().gap(px(8.)).text_size(px(g.text)).text_color(color::muted_foreground())
            .child(Spinner::new(14.).id("sync-space-spin")).child(tr("正在统计…", "Counting…")).into_any_element();
        return group("sync-space", Some(tr("云端空间", "Cloud storage")), vec![intro, wait]);
    };
    let mut rows = vec![intro];
    rows.extend(sp.libraries.iter().map(|l| space_row(l, s.folders.iter().find(|f| f.library.as_deref() == Some(l.id.as_str())), v.busy.as_deref() == Some(l.id.as_str()), on).into_any_element()));
    rows.extend(sp.deleted.iter().map(|l| {
        let busy = v.busy.as_deref() == Some(l.id.as_str());
        let desc = format!("{} · {}", size(l.current.bytes + l.history.bytes), tr("已从云端删除，30 天内可以找回", "removed from the cloud, restorable for 30 days"));
        div().w_full().child(Item::new(l.name.clone()).description(Some(desc))
            .child(Button::destructive(SharedString::from(format!("sync-purge-{}", l.id))).sized(ButtonSize::Sm).label(tr("永久删除…", "Delete Permanently…")).disabled(busy)
                .on_click(send(on, Act::PurgeLibrary(l.id.clone(), l.name.clone()))))).into_any_element()
    }));
    group("sync-space", Some(tr("云端空间", "Cloud storage")), rows)
}

pub fn space_row(l: &fdl_core::remote::cloud::api::LibrarySpace, here: Option<&FolderSync>, busy: bool, on: &OnAct) -> Div {
    let g = geo();
    let id = SharedString::from(format!("sync-space-{}", l.id));
    let muted = |t: String| div().text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(color::muted_foreground()).child(crate::ui::ui_para(t));
    let k = &l.kinds;
    let mut parts = vec![crate::localized_format!("文档 {}", "Documents {}", size(k.documents.bytes)), crate::localized_format!("图片和附件 {}", "Pictures and attachments {}", size(k.attachments.bytes))];
    if k.trash.files > 0 { parts.push(crate::localized_format!("回收站 {}", "Trash {}", size(k.trash.bytes))) }
    let list = |title: &str, items: Vec<(String, String)>| div().flex().flex_col().gap(px(2.))
        .child(div().text_size(px(g.text_xs)).line_height(px(16.)).font_weight(FontWeight::MEDIUM).text_color(color::muted_foreground()).child(title.to_string()))
        .children(items.into_iter().map(|(path, what)| div().flex().items_center().gap(px(12.)).text_size(px(g.text_xs)).line_height(px(18.))
            .child(div().flex_1().min_w_0().truncate().text_color(color::foreground()).child(crate::ui::ui_text(path)))
            .child(div().flex_none().text_color(color::muted_foreground()).child(what))));
    let largest: Vec<(String, String)> = l.largest.iter().take(5).map(|f| (f.path.clone(), size(f.size))).collect();
    let kept: Vec<(String, String)> = l.largest_history.iter().take(5).map(|h| (h.path.clone(), if h.deleted { crate::localized_format!("{} · 已删除", "{} · deleted", size(h.bytes)) } else { crate::localized_count!(h.versions as usize, "{} · {} 个旧版本", "{} · {} older version", "{} · {} older versions", size(h.bytes), h.versions) })).collect();
    let mut actions: Vec<AnyElement> = vec![];
    if let Some(f) = here.filter(|_| !web() && !phone_like()) {
        if k.trash.files > 0 { actions.push(Button::outline(SharedString::from(format!("{id}-trash"))).sized(ButtonSize::Sm).label(tr("清空回收站…", "Empty Trash…")).on_click(send(on, Act::EmptyTrashOf(f.key.clone(), f.name.clone()))).into_any_element()) }
        if k.attachments.files > 0 { actions.push(Button::outline(SharedString::from(format!("{id}-unused"))).sized(ButtonSize::Sm).label(tr("检查未使用资源", "Check for Unused Assets")).on_click(send(on, Act::CheckUnused(f.key.clone()))).into_any_element()) }
    }
    if l.history.bytes > 0 { actions.push(Button::outline(SharedString::from(format!("{id}-history"))).sized(ButtonSize::Sm).label(tr("清除历史版本…", "Clear Version History…")).disabled(busy).on_click(send(on, Act::ClearHistory(l.id.clone(), l.name.clone(), l.history.bytes))).into_any_element()) }
    div().w_full().px(px(g.item_px)).py(px(g.item_py)).flex().flex_col().gap(px(10.))
        .child(div().flex().flex_col().gap(px(2.))
            .child(div().flex().items_baseline().justify_between().gap(px(12.))
                .child(div().flex_1().min_w_0().truncate().text_size(px(g.text)).line_height(px(g.text * 1.375)).text_color(color::foreground()).child(crate::ui::ui_text(l.name.clone())))
                .child(div().flex_none().text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(color::muted_foreground())
                    .child(crate::localized_format!("当前文件 {} · 历史版本 {}", "Current {} · History {}", size(l.current.bytes), size(l.history.bytes)))))
            .child(muted(parts.join(" · "))))
        .when(busy, |d| d.child(div().flex().items_center().gap(px(8.)).text_size(px(g.text)).text_color(color::muted_foreground())
            .child(Spinner::new(14.).id(SharedString::from(format!("{id}-spin")))).child(tr("正在释放空间…", "Freeing space…"))))
        .when(!largest.is_empty(), |d| d.child(list(tr("最大的文件", "Largest files"), largest)))
        .when(!kept.is_empty(), |d| d.child(list(tr("历史版本占用最多", "Most space in version history"), kept)))
        .when(!actions.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(8.)).children(actions)))
}

pub fn deleted(libs: &[DeletedLibrary], on: &OnAct) -> Div {
    group("sync-deleted", Some(tr("最近从云端删除", "Recently removed from the cloud")), libs.iter().map(|d| deleted_row(d, on).into_any_element()).collect())
}

pub fn data(x: Option<&Export>, on: &OnAct) -> Div {
    let now = crate::time::now() * 1000;
    let start = |history: bool, label: &str| Button::outline(SharedString::from(format!("sync-export-{history}"))).sized(ButtonSize::Sm).label(label.to_string()).on_click(send(on, Act::StartExport(history))).into_any_element();
    let fresh = || vec![start(false, tr("导出", "Export")), start(true, tr("连同历史版本导出", "Export with history"))];
    let (desc, lead, controls): (String, Option<AnyElement>, Vec<AnyElement>) = match x {
        Some(x) if x.status == "running" => (tr("正在打包，完成后在这里下载。可以先做别的。", "Packing it up; download it here when it’s done. Feel free to carry on meanwhile.").into(),
            Some(Spinner::new(14.).id("sync-export-spin").into_any_element()), vec![]),
        Some(x) if x.status == "ready" && x.expires.is_some_and(|e| e > now) => (
            format!("{} · {} · {}", size(x.bytes), crate::localized_count!(x.files as usize, "{} 个文件", "{} file", "{} files", count(x.files)),
                crate::localized_format!("{}前可以下载", "download by {}", crate::ui::format_time(x.expires.unwrap_or(0) / 1000))),
            None,
            vec![Button::primary("sync-export-download").sized(ButtonSize::Sm).icon("cloud-download").label(tr("下载", "Download")).on_click(send(on, Act::DownloadExport(x.id.clone()))).into_any_element(),
                start(x.history, tr("重新导出", "Export again"))]),
        Some(x) if x.status == "failed" => (tr("上次导出没有完成，请再试一次。", "The last export didn’t finish; try again.").into(), None, fresh()),
        _ => (tr("把云端所有文件夹打包成一个 zip，里面是原样的文件。", "Pack every folder in the cloud into one zip of plain files.").into(), None, fresh()),
    };
    let g = geo();
    group("sync-data", Some(tr("导出数据", "Export your data")), vec![
        div().w_full().px(px(g.item_px)).py(px(g.item_py)).flex().flex_col().gap(px(10.))
            .child(div().flex().items_start().gap(px(6.)).text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(color::muted_foreground())
                .children(lead.map(|l| div().h(px(g.text * 1.5)).flex().items_center().child(l)))
                .child(div().flex_1().min_w_0().child(crate::ui::ui_para(desc))))
            .when(!controls.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(8.)).children(controls)))
            .into_any_element(),
    ])
}

fn footer(signed_in: bool, on: &OnAct) -> Div {
    let row = |title: &str, desc: &str, control: Button| div().w_full().child(Item::new(title.to_string()).description(Some(desc.to_string())).child(control)).into_any_element();
    let mut rows = vec![row(tr("退出登录", "Sign out"), if web() { tr("这个浏览器里的副本会被清除，云端的文件夹不受影响。", "The copies in this browser are cleared; your folders in the cloud stay as they are.") } else if phone_like() { tr("这台设备上的文件夹和文件都会保留，只是不再同步。", "Folders and files on this device stay as they are; they just stop syncing.") } else { tr("这台电脑上的文件夹和文件都会保留，只是不再同步。", "Folders and files on this computer stay as they are; they just stop syncing.") },
        Button::outline("sync-sign-out").sized(ButtonSize::Sm).label(tr("退出登录", "Sign out")).on_click(send(on, Act::SignOut)))];
    if signed_in {
        rows.push(row(tr("注销账号", "Delete account"), if web() { tr("删除账号和云端的所有文件夹，无法找回；这个浏览器里的副本也会清除，其他电脑上的文件保留。", "Deletes the account and every folder in the cloud for good, and clears this browser’s copies; the files on your computers stay.") } else if phone_like() { tr("删除账号和云端的所有文件夹，无法找回；这台设备上的文件保留。", "Deletes the account and every folder in the cloud for good; the files on this device stay.") } else { tr("删除账号和云端的所有文件夹，无法找回；这台电脑上的文件保留。", "Deletes the account and every folder in the cloud for good; the files on this computer stay.") },
            Button::destructive("sync-delete-account").sized(ButtonSize::Sm).label(tr("注销账号…", "Delete Account…")).on_click(send(on, Act::DeleteAccount))));
    }
    group("sync-footer", None, rows)
}

impl Workspace {
    pub(crate) fn sync_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = self.cloud_on(cx);

        let local = (!web() && !crate::cloud::sync_first()).then(|| self.local_folders(cx));
        let server = (!web() && !cfg!(mobile)).then(|| self.sync_server_group(cx));

        if cx.global::<Cloud>().fake && let Some(l) = &local {
            let mut s = Cloud::status(cx).clone();
            let tops = self.store.top_folders();
            for (f, t) in s.folders.iter_mut().zip(&tops) { (f.key, f.name) = (t.0.clone(), t.1.clone()); }
            if l.rows.len() > s.folders.len() { s.folders.extend(tops[s.folders.len()..].iter().map(|t| FolderSync { key: t.0.clone(), name: t.1.clone(), library: None, state: SyncState::Off, conflicts: 0 })); }
            return page(&s, &on, local, server).into_any_element();
        }
        page(Cloud::status(cx), &on, local, server).into_any_element()
    }

    pub(crate) fn sync_server_typed(&mut self, text: String, cx: &mut Context<Self>) {
        let normalized = fdl_core::remote::cloud::local::normalize_api_url(&text);
        if normalized.is_empty() || fdl_core::remote::cloud::local::valid_api_url(&normalized) {
            let token = crate::settings::prefs().sync_token;
            self.set_pref(|p| p.sync_server = normalized.clone(), cx);
            crate::cloud::Cloud::configure_sync(&normalized, &token, cx);
        }
        cx.notify();
    }

    pub(crate) fn sync_token_typed(&mut self, text: String, cx: &mut Context<Self>) {
        let trimmed = text.trim().to_string();
        let server = crate::settings::prefs().sync_server;
        self.set_pref(|p| p.sync_token = trimmed.clone(), cx);
        crate::cloud::Cloud::configure_sync(&server, &trimmed, cx);
        cx.notify();
    }

    pub(crate) fn sync_server_group(&self, cx: &mut Context<Self>) -> Div {
        let f = self.sync_server_field.read(cx);
        let text = f.text.trim().to_string();
        let ok = text.is_empty() || fdl_core::remote::cloud::local::valid_api_url(&text);
        let url_field = crate::design::Field::new("sync-server").sized(crate::design::FieldSize::Sm).invalid(!ok).w(px(240.))
            .child(div().flex_1().min_w_0().child(self.sync_server_field.clone()));
        let token_field = crate::design::Field::new("sync-token").sized(crate::design::FieldSize::Sm).w(px(240.))
            .child(div().flex_1().min_w_0().child(self.sync_token_field.clone()));
        group("sync-server-group", None, vec![
            div().w_full().child(Item::new("Custom Sync Server URL".to_string())
                .description(Some("Paste your own Cloudflare Worker URL (e.g. https://kiku-sync.yourname.workers.dev).".to_string()))
                .child(url_field)).into_any_element(),
            div().w_full().child(Item::new("Sync Token".to_string())
                .description(Some("Enter the SYNC_TOKEN secret you set in your Cloudflare Worker settings.".to_string()))
                .child(token_field)).into_any_element(),
        ])
    }

    pub(crate) fn proxy_typed(&mut self, text: String, cx: &mut Context<Self>) {
        #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
        if text.is_empty() || fdl_core::remote::proxy::valid(&text) {
            fdl_core::remote::proxy::set_override(Some(text.clone()));
            self.set_pref(|p| p.sync_proxy = text, cx);
        }
        #[cfg(any(target_family = "wasm", target_os = "ios"))]
        let _ = text;
        cx.notify();
    }

    pub(crate) fn proxy_group(&self, cx: &mut Context<Self>) -> Div {
        let f = self.sync_proxy_field.read(cx);
        let text = f.text.trim().to_string();
        #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
        let ok = text.is_empty() || fdl_core::remote::proxy::valid(&text);
        #[cfg(any(target_family = "wasm", target_os = "ios"))]
        let ok = { let _ = text; true };
        let field = crate::design::Field::new("sync-proxy").sized(crate::design::FieldSize::Sm).invalid(!ok).w(px(200.))
            .child(div().flex_1().min_w_0().child(self.sync_proxy_field.clone()));
        group("privacy-proxy", None, vec![div().w_full().child(Item::new(tr("网络代理", "Proxy").to_string())
            .description(Some(tr("留空则跟随系统代理。连不上时填代理地址，如 127.0.0.1:7890。", "Empty follows the system proxy. Can’t connect? Enter your proxy’s address, like 127.0.0.1:7890.").to_string()))
            .child(field)).into_any_element()])
    }
}
