use crate::app::Workspace;
use crate::design::{Badge, Button, color, geo};
use crate::settings::tr;
use crate::ui::ToastKind;
use gpui::{prelude::FluentBuilder, *};

#[cfg(target_os = "macos")]
use {crate::design::ButtonSize, std::path::PathBuf};

const SKILL_ADD: &str = "npx skills add iad1tya/Kiku";

#[cfg(target_os = "macos")]
fn bundled_cli() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join(if cfg!(windows) { "kiku-cli.exe" } else { "kiku-cli" });
    p.is_file().then_some(p)
}

#[cfg(target_os = "macos")]
fn link_path() -> Option<PathBuf> { dirs::home_dir().map(|h| h.join(".local/bin/kiku-cli")) }

#[cfg(target_os = "macos")]
fn linked() -> bool {
    match (link_path().and_then(|l| std::fs::canonicalize(l).ok()), bundled_cli().and_then(|b| std::fs::canonicalize(b).ok())) { (Some(a), Some(b)) => a == b, _ => false }
}

#[cfg(target_os = "macos")]
fn install_link() -> std::io::Result<PathBuf> {
    let (link, cli) = (link_path().ok_or(std::io::ErrorKind::NotFound)?, bundled_cli().ok_or(std::io::ErrorKind::NotFound)?);
    std::fs::create_dir_all(link.parent().unwrap())?;

    if std::fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()) { std::fs::remove_file(&link)?; }
    std::os::unix::fs::symlink(&cli, &link)?;
    Ok(link)
}

fn code(id: &'static str, text: String, cx: &mut Context<Workspace>) -> Div { snippet(id, text, true, cx) }

fn snippet(id: &'static str, text: String, mono: bool, cx: &mut Context<Workspace>) -> Div {
    let g = geo();
    let copied = text.clone();
    div().w_full().flex().items_start().gap(px(8.)).pl(px(12.)).pr(px(6.)).py(px(8.)).rounded(px(g.field_r)).bg(color::background()).border_1().border_color(color::border())
        .child(div().flex_1().min_w_0().py(px(2.)).when(mono, |d| d.font_family(crate::theme::MONO_FONT).text_size(px(g.text_xs)).line_height(px(g.text_xs * 1.6))).when(!mono, |d| d.text_size(px(g.text)).line_height(px(g.text * 1.5))).text_color(color::foreground()).child(text))
        .child(Button::ghost(id).icon("copy").on_click(cx.listener(move |w, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            w.show_toast_kind(ToastKind::Success, tr("已复制", "Copied"), cx);
        })))
}

fn part(title: &'static str, badge: Option<&'static str>, line: &'static str, body: Vec<AnyElement>) -> AnyElement {
    let g = geo();
    div().w_full().px(px(g.item_px)).py(px(g.item_py)).flex().flex_col().gap(px(10.))
        .child(div().flex().flex_col().gap(px(4.))
            .child(div().flex().items_center().gap(px(8.)).text_size(px(g.text)).line_height(px(g.text * 1.375)).text_color(color::foreground()).child(title).when_some(badge, |d, b| d.child(Badge::new(b))))
            .child(div().text_size(px(g.text)).line_height(px(g.text * 1.5)).text_color(color::muted_foreground()).child(line)))
        .children(body)
        .into_any_element()
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn small(s: &'static str) -> Div { div().text_size(px(geo().text_xs)).line_height(px(geo().text_xs * 1.5)).text_color(color::muted_foreground()).child(s) }

pub(crate) fn page(cx: &mut Context<Workspace>) -> AnyElement {
    let skill = part(tr("安装 Skill", "Install the skill"), Some(tr("推荐", "Recommended")), tr("把这行粘贴给你的 Agent，它会自己装好，之后就知道怎么用 Kiku。", "Paste this line to your agent. It installs itself and learns how to use Kiku."), vec![
        code("copy-skill", SKILL_ADD.into(), cx).into_any_element(),
    ]);

    #[cfg(target_os = "macos")]
    let platform = {
        let done = linked();
        Some(div().flex().items_center().gap(px(10.))
            .child(Button::outline("install-cli").sized(ButtonSize::Sm).label(if done { tr("已安装", "Installed") } else { tr("安装命令行工具", "Install Command") }).disabled(done || bundled_cli().is_none())
                .on_click(cx.listener(|w, _, _, cx| match install_link() {
                    Ok(_) => { w.show_toast_kind(ToastKind::Success, tr("已安装到 ~/.local/bin", "Installed in ~/.local/bin"), cx); cx.notify(); }
                    Err(e) => w.show_toast_with(crate::design::Toast::new(ToastKind::Error, tr("安装失败", "Install failed")).description(e.to_string()), cx),
                })))
            .child(small(tr("装到 ~/.local/bin，不需要管理员密码", "Goes in ~/.local/bin, no password needed")))
            .into_any_element())
    };
    #[cfg(target_os = "windows")]
    let platform = Some(small(tr("安装程序已把 kiku-cli 加入 PATH，新开的终端里就能用。", "The installer puts kiku-cli on your PATH; open a new terminal to use it.")).into_any_element());
    #[cfg(target_os = "linux")]
    let platform = Some(small(tr("kiku-cli 在安装包的 bin 文件夹里，和 Kiku 放在一起。", "kiku-cli is in the package's bin folder, beside Kiku.")).into_any_element());
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    let platform: Option<AnyElement> = None;
    let cli_body = platform.into_iter().chain([code("copy-cli", tr("kiku-cli ls\nkiku-cli read 文件夹/文档\nkiku-cli help", "kiku-cli ls\nkiku-cli read Folder/Note\nkiku-cli help").into(), cx).into_any_element()]).collect();
    let cli = part("CLI", None, tr("Skill 配套的命令行工具：在终端里用 kiku-cli 命令列出、读写、搜索文档和数据库。", "The command the skill uses: list, read, write and search documents and databases with kiku-cli."), cli_body);
    let card = |id: &'static str, part: AnyElement| crate::design::Card::new(id).w_full().overflow_hidden().child(part).into_any_element();
    div().w_full().flex().flex_col().gap(px(geo().section_gap))
        .child(card("agents-skill", skill)).child(card("agents-cli", cli))
        .into_any_element()
}
