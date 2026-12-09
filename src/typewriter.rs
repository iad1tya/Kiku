use crate::app::Workspace;
use gpui::*;

actions!(workspace, [ToggleTypewriter, ToggleParagraphFocus]);

pub const ICON: &str = "valign-middle";

const KEYS: &str = if cfg!(target_os = "macos") { "ctrl-cmd-t" } else { "alt-shift-t" };
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(KEYS, ToggleTypewriter, None), KeyBinding::new("cmd-shift-f", ToggleParagraphFocus, None)]);
}

impl Workspace {

    pub fn set_typewriter(&mut self, on: bool, toast: bool, cx: &mut Context<Self>) {
        self.set_pref(|p| p.typewriter = on, cx);
        if let Some(ed) = &self.editor {
            ed.update(cx, |e, cx| e.typewriter_changed(cx));
        }
        if toast {
            self.show_toast(if on { crate::settings::tr("打字机模式已打开", "Typewriter mode on") } else { crate::settings::tr("打字机模式已关闭", "Typewriter mode off") }, cx);
        }
        cx.notify();
    }

    pub fn set_paragraph_focus(&mut self, on: bool, toast: bool, cx: &mut Context<Self>) {
        self.set_pref(|p| p.paragraph_focus = on, cx);
        if toast {
            self.show_toast(if on { crate::settings::tr("段落聚焦已打开", "Paragraph focus on") } else { crate::settings::tr("段落聚焦已关闭", "Paragraph focus off") }, cx);
        }
        if let Some(ed) = &self.editor {
            ed.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }
}
