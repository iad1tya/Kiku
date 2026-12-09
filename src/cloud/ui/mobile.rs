use super::*;
use crate::design::{Spinner, color, icon};
use crate::phone::{Haptic, haptic, text};
use crate::theme::Theme;
use gpui::prelude::FluentBuilder;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider { Apple, Google, Email }

#[cfg(not(target_os = "android"))]
pub const PROVIDERS: &[Provider] = &[];
#[cfg(target_os = "android")]
pub const PROVIDERS: &[Provider] = &[];

impl Provider {
    fn label(self) -> &'static str {
        match self { Provider::Apple => tr("通过 Apple 登录", "Sign in with Apple"), Provider::Google => tr("用 Google 登录", "Sign in with Google"), Provider::Email => tr("用邮箱登录", "Sign in with Email") }
    }
    fn id(self) -> &'static str { match self { Provider::Apple => "sign-in-apple", Provider::Google => "sign-in-google", Provider::Email => "sign-in-email" } }

    fn mark(self, fg: Hsla) -> AnyElement {
        match self {
            Provider::Apple => svg().path("branding/apple-logo.svg").size(px(20.)).flex_none().text_color(fg).into_any_element(),
            Provider::Google => img("branding/google-g.svg").size(px(20.)).flex_none().into_any_element(),
            Provider::Email => icon("mail", 20., fg).flex_none().into_any_element(),
        }
    }

    fn colors(self) -> Option<(Hsla, Hsla)> {
        match self { Provider::Apple => Some(if crate::theme::dark() { (white(), black()) } else { (black(), white()) }), Provider::Google | Provider::Email => None }
    }
    fn start(self, cx: &mut App) {
        match self {
            Provider::Apple => Cloud::sign_in_apple(cx),
            Provider::Google => Cloud::sign_in(cx),

            Provider::Email => {}
        }
    }
}

thread_local! {
    static HOME_SCROLL: ScrollHandle = ScrollHandle::new();

    static SHIMMER: web_time::Instant = web_time::Instant::now();
}

pub(crate) fn shimmer(k: f32) -> f32 {
    let t = SHIMMER.with(|s| s.elapsed().as_secs_f32());
    0.5 + 0.5 * (std::f32::consts::TAU * (t * 0.6 - k * 0.12)).cos()
}

impl Workspace {

    pub(crate) fn sign_in_gate(&self, cx: &App) -> Option<bool> {
        if !super::super::sync_first() { return None }
        if !Cloud::ready(cx) { return Some(false) }
        matches!(Cloud::status(cx).account, AccountState::SignedOut | AccountState::SigningIn).then_some(true)
    }

    pub(crate) fn render_sign_in(&mut self, ready: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let vp = window.viewport_size();
        let insets = window.insets();
        let (top, bottom) = (f32::from(insets.safe_area.top), f32::from(insets.safe_area.bottom));
        let page = div().id("sign-in-page").w(px(f32::from(vp.width))).h(px(f32::from(vp.height))).bg(color::background()).font_family(crate::theme::ui_family())
            .occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if !ready { return page.into_any_element() }
        let signing = matches!(Cloud::status(cx).account, AccountState::SigningIn);
        let error = Cloud::sign_in_error(cx).filter(|e| !e.contains("cancelled"));
        let col = (f32::from(vp.width) - 48.).min(380.);

        let phone = self.phone(window);

        let spaced = !matches!(crate::settings::lang(), crate::settings::Lang::Zh | crate::settings::Lang::ZhTw | crate::settings::Lang::Ja);
        let button = |p: Provider, cx: &mut Context<Self>| {
            let (bg, fg) = p.colors().unwrap_or((color::background(), color::foreground()));
            div().id(p.id()).w(px(col)).h(px(52.)).flex_none().rounded(px(14.)).flex().items_center().justify_center().gap(px(10.))
            .bg(bg).when(p.colors().is_none(), |d| d.border_1().border_color(color::border()).shadow(crate::design::shadow::frame()))
            .text_size(px(text(17.))).font_weight(FontWeight::SEMIBOLD).text_color(fg)
            .when(!signing, |d| d.cursor_pointer().active(|s| s.opacity(0.6)).on_click(cx.listener(move |w, _, window, cx| { haptic(Haptic::Light); if p == Provider::Email { w.open_email_login(false, window, cx) } else { p.start(cx) } cx.notify(); })))
            .when(signing, |d| d.opacity(0.5))
            .child(p.mark(fg)).child(p.label())
        };
        let mut buttons = div().flex().flex_col().items_center().gap(px(12.));
        for &p in PROVIDERS { buttons = buttons.child(button(p, cx)); }

        let email = self.email_login_inline(col, window, cx);
        let keyboard = f32::from(insets.ime.bottom);
        let buttons = match email { Some(e) => e, None => buttons };
        let base = fdl_core::remote::cloud::local::web_base(&fdl_core::remote::cloud::local::api_base());
        let link = |id: &'static str, label: &'static str, url: String, cx: &mut Context<Self>| div().id(id).text_color(color::foreground()).cursor_pointer()
            .on_click(cx.listener(move |_, _, _, cx| { crate::editor::open_link(cx, &url); })).child(label);
        page.pt(px(top)).pb(px(bottom.max(16.).max(keyboard) + 8.)).px(px(24.)).flex().flex_col().items_center()
            .child(div().flex_1().min_h(px(24.)))
            .child(img(crate::settings::about_icon()).size(px(88.)).flex_none())
            .child(div().pt(px(20.)).text_size(px(34.)).line_height(px(41.)).font_weight(FontWeight::BOLD).text_color(color::foreground()).child("Kiku"))
            .child(div().pt(px(8.)).max_w(px(col)).text_center().text_size(px(text(17.))).line_height(px(text(24.))).text_color(color::muted_foreground())
                .child(tr("登录后，你在电脑上同步的文件夹都在这里，改动随写随存，回到电脑上接着写。", "Sign in and the folders you sync on your computer are here. What you write saves as you go and is waiting back on your computer.")))
            .child(if phone { div().flex_1().min_h(px(32.)) } else { div().h(px(40.)).flex_none() })
            .when(signing, |d| d.child(div().pb(px(16.)).flex().items_center().gap(px(8.)).text_size(px(text(15.))).text_color(color::muted_foreground())
                .child(Spinner::new(16.).id("sign-in-spin")).child(tr("请在弹出的页面中完成登录", "Finish signing in on the page that opened"))))
            .children(error.map(|e| div().pb(px(16.)).max_w(px(col)).text_center().text_size(px(text(15.))).line_height(px(text(20.))).text_color(color::destructive())
                .child(if e == fdl_core::remote::cloud::api::CLOSED_BETA {

                    tr("Kiku 云同步正在封闭测试，这个账号还不在测试名单里。", "Kiku sync is in a closed beta, and this account isn’t on the list yet.").to_string()
                } else { super::page::unreachable_text(&e, false).unwrap_or_else(|| crate::localized_format!("没能登录：{}", "Couldn’t sign in: {}", e)) })))
            .child(buttons)
            .when(signing, |d| d.child(div().id("sign-in-cancel").mt(px(12.)).h(px(44.)).px(px(16.)).flex().items_center().cursor_pointer().active(|s| s.opacity(0.5))
                .text_size(px(text(17.))).text_color(color::foreground()).child(tr("取消", "Cancel"))
                .on_click(cx.listener(|_, _, _, cx| { Cloud::cancel_sign_in(cx); cx.notify(); }))))
            .child(div().pt(px(20.)).max_w(px(col)).flex().flex_wrap().justify_center().when(spaced, |d| d.gap_x(px(4.))).text_size(px(text(12.))).line_height(px(text(17.))).text_color(color::muted_foreground())
                .child(tr("继续即表示你同意", "By continuing you agree to the"))
                .child(link("sign-in-terms", tr("服务条款", "Terms of Service"), format!("{base}/terms"), cx))
                .child(tr("和", "and"))
                .child(link("sign-in-privacy", tr("隐私政策", "Privacy Policy"), format!("{base}/privacy"), cx)))
            .when(!phone, |d| d.child(div().flex_1().min_h(px(24.))))
            .into_any_element()
    }

    pub(crate) fn first_downloading(&self, folder: &str, cx: &App) -> bool {
        let Some(top) = self.entries.iter().find(|e| e.id == folder).map(|e| e.top.clone()).filter(|t| !t.is_empty()) else { return false };
        Cloud::folder(&top, cx).is_some_and(|f| matches!(f.state, SyncState::Syncing { phase: Phase::FirstDownload, .. }))
    }

    pub(crate) fn skeleton_cards(&self, count: usize, first: usize, cols: usize, col_w: f32, card_h: f32, gap: f32, window: &Window) -> Div {
        window.request_animation_frame();
        let t = SHIMMER.with(|s| s.elapsed().as_secs_f32());
        let cols = cols.max(1);
        let mut grid = div().flex_none().flex().flex_col();
        for row in 0..count.div_ceil(cols) {
            let mut line = div().h(px(card_h + gap)).pb(px(gap)).flex().gap(px(gap));
            for k in row * cols..((row + 1) * cols).min(count) {
                let lit = 0.5 + 0.5 * (std::f32::consts::TAU * (t * 0.6 - (first + k) as f32 * 0.12)).cos();
                line = line.child(div().w(px(col_w)).h(px(card_h)).flex_none().child(crate::folder_card::folder_skeleton(col_w, card_h, lit)));
            }
            grid = grid.child(line);
        }
        grid
    }

    pub(crate) fn render_cloud_home(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let s = Cloud::status(cx).clone();
        let phone = self.phone(window);
        let vw = f32::from(window.viewport_size().width);
        let main_w = vw - if self.sidebar_open && !self.drawer(window) { self.sidebar_w(window) } else { 0. };
        let bottom = f32::from(window.insets().safe_area.bottom);
        let signed_in = matches!(s.account, AccountState::SignedIn { .. });

        let (n, gap, pad) = if phone { (2usize, 20., 16.) } else {
            let (avail, gap) = ((main_w - 48.).max(1.), 24.);
            let wide = (((avail + gap) / (200. + gap)).floor() as usize).max(1);
            (if wide >= 4 { (((avail + gap) / (240. + gap)).floor() as usize).max(4) } else { (((avail + gap) / (160. + gap)).floor() as usize).clamp(1, 3) }, gap, 24.)
        };
        let col_w = ((main_w - 2. * pad - gap * (n - 1) as f32) / n as f32).max(1.);
        let card_h = if phone { (col_w * 1.2).round() } else { col_w * 6. / 5. };

        let coming = signed_in && (!s.elsewhere.is_empty() || s.usage.is_none());
        let grid = coming.then(|| div().pt(px(8.)).px(px(pad)).child(self.skeleton_cards(if phone { 4 } else { n.max(2) }, 0, n, col_w, card_h, gap, window)));

        let expired = matches!(s.account, AccountState::Expired { .. }).then(|| div().id("cloud-expired").mx(px(pad)).mb(px(8.)).px(px(16.)).py(px(12.)).rounded(px(14.)).bg(color::muted())
            .flex().items_center().gap(px(12.))
            .child(div().flex_1().text_size(px(text(15.))).line_height(px(text(20.))).text_color(color::foreground())
                .child(tr("登录已过期。改动先保存在这里，重新登录后自动补传。", "Your sign-in has expired. Changes are kept here and upload once you sign in again.")))
            .child(crate::design::Button::primary("cloud-sign-in-again").label(tr("重新登录", "Sign in again")).on_click(cx.listener(|_, _, _, cx| Cloud::sign_in(cx)))));

        let empty = (!coming).then(|| div().mx(px(32.)).pt(px(72.)).flex().flex_col().items_center().gap(px(10.))
            .child(icon("folder", 40., color::muted_foreground()))
            .child(div().text_size(px(text(17.))).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child(tr("还没有文件夹", "No folders yet")))
            .child(div().max_w(px(320.)).text_center().text_size(px(text(15.))).line_height(px(text(20.))).text_color(color::muted_foreground())
                .child(tr("新建一个文件夹开始写。它会同步到云端，在电脑上的 Kiku 里也能打开。", "Make a folder to start writing. It syncs to the cloud, and opens in Kiku on your computer too.")))
            .child(div().pt(px(10.)).child(crate::design::Button::primary("cloud-new-folder").icon("folder-plus").label(tr("新建文件夹", "New Folder"))
                .on_click(cx.listener(|w, _, window, cx| { haptic(Haptic::Light); w.new_cloud_folder(window, cx); })))));

        let column = div().id("cloud-home-rows").flex_1().min_h_0().overflow_y_scroll().track_scroll(&HOME_SCROLL.with(|s| s.clone()))
            .child(div().w_full().flex().flex_col().when(!phone, |d| d.pt(px(8.)))
                .children(expired)
                .children(grid)
                .children(empty)
                .child(div().h(px(bottom + 32.))));

        let lead = crate::design::Button::ghost("open-sidebar").icon(crate::sidebar::toggle_glyph(false))
            .on_click(cx.listener(move |w, _, _, cx| if phone { w.sidebar_open = true; cx.notify(); } else { w.set_sidebar(true, cx) })).into_any_element();
        let bar = div().h(px(crate::phone::BAR_H)).flex_none().flex().items_center().pl(px(crate::sidebar::TOUCH_BUTTON_X)).pr(px(12.))
            .when(phone || !self.sidebar_open, |d| d.child(lead));
        div().relative().flex_1().min_w_0().h_full().flex().flex_col().bg(Theme::bg_body()).font_family(crate::theme::ui_family())
            .child(bar).child(column).into_any_element()
    }

    pub(crate) fn new_cloud_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {

        let s = Cloud::status(cx);
        let taken = |n: &str| s.elsewhere.iter().any(|l| l.name == n) || s.folders.iter().any(|f| f.name == n);
        let base = tr("笔记", "Notes");
        let name = (1..).map(|i| if i == 1 { base.to_string() } else { format!("{base} ({i})") }).find(|n| !taken(n)).unwrap_or_default();
        let dir = super::super::default_place(&name, cx);
        if std::fs::create_dir_all(&dir).is_err() { return }
        self.add_download_folder(&dir, window, cx);
        let Some(key) = cx.global::<crate::shared_store::SharedStore>().folder_of_path(&dir) else { return };
        Cloud::set_folder(&key, true, cx);
        let row = crate::shared_store::top_row(&key);
        cx.defer_in(window, move |w, window, cx| { w.open_folder(&row, window, cx); });
    }
}
