//! Settings › AI Capabilities, Ask Your Notes (local Ollama RAG), and Voice-to-Notes (local Whisper).

use crate::app::Workspace;
use crate::design::{Badge, Button, ButtonSize, Field, FieldSize, Spinner, color, geo};
use crate::input::TextField;
use crate::settings::{group, row, tr};
use crate::theme::Theme;
use crate::ui::{ToastKind, icon};
use fdl_core::ai::{
    CHAT_MODELS, DeviceSpecs, VOICE_MODELS, download_whisper_model, find_brew, find_ollama,
    find_whisper_cli, format_voice_notes, install_whisper_brew, ollama_chat,
    ollama_installed_models, pull_ollama_model, start_ollama, start_recording, stop_recording,
    transcribe_wav, whisper_model_path,
};
use gpui::{prelude::FluentBuilder, *};
use std::path::PathBuf;
use std::process::Child;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct AiRuntimeState {
    specs: Option<DeviceSpecs>,
    ollama_installed: bool,
    ollama_models: Option<Vec<String>>,
    whisper_installed: bool,
    brew_available: bool,
    probing: bool,
    probed: bool,
    pulling_chat: Option<(String, u8, String)>,
    downloading_voice: Option<(String, u8, u64, u64)>,
    installing_whisper: Option<String>,
}

static AI_STATE: Mutex<AiRuntimeState> = Mutex::new(AiRuntimeState {
    specs: None,
    ollama_installed: false,
    ollama_models: None,
    whisper_installed: false,
    brew_available: false,
    probing: false,
    probed: false,
    pulling_chat: None,
    downloading_voice: None,
    installing_whisper: None,
});

fn progress_bar(pct: u8, width: f32) -> Div {
    let frac = (pct.min(100) as f32) / 100.0;
    div()
        .w(px(width))
        .h(px(4.))
        .rounded_full()
        .bg(color::border())
        .overflow_hidden()
        .child(div().h_full().rounded_full().bg(color::primary()).w(relative(frac)))
}

#[derive(Clone, Debug)]
pub struct ChatTurn {
    pub question: String,
    pub answer: String,
    pub sources: Vec<(String, String)>, // (id, title)
}

pub struct AiChatState {
    pub input: Entity<TextField>,
    pub turns: Vec<ChatTurn>,
    pub busy: bool,
    pub error: Option<String>,
}

pub struct VoiceRecState {
    pub wav_path: PathBuf,
    pub child: Arc<Mutex<Option<Child>>>,
    pub started_at: std::time::Instant,
    pub transcribing: bool,
}

fn active_chat_model(_w: &Workspace) -> String {
    let pref = crate::settings::prefs().ai_chat_model;
    if !pref.trim().is_empty() {
        return pref;
    }
    AI_STATE
        .lock()
        .unwrap()
        .specs
        .as_ref()
        .map(|s| s.recommended_chat_model().to_string())
        .unwrap_or_else(|| "qwen2.5:7b".to_string())
}

fn active_voice_model(_w: &Workspace) -> String {
    let pref = crate::settings::prefs().ai_voice_model;
    if !pref.trim().is_empty() {
        return pref;
    }
    AI_STATE
        .lock()
        .unwrap()
        .specs
        .as_ref()
        .map(|s| s.recommended_voice_model().to_string())
        .unwrap_or_else(|| "small".to_string())
}

fn model_installed(list: &[String], target: &str) -> bool {
    list.iter().any(|m| m == target || m.strip_suffix(":latest") == Some(target))
}

impl Workspace {
    pub(crate) fn probe_ai_capabilities(&self, cx: &mut Context<Self>) {
        {
            let mut st = AI_STATE.lock().unwrap();
            if st.probing {
                return;
            }
            st.probing = true;
        }
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            let specs = DeviceSpecs::detect();
            let ollama_installed = find_ollama().is_some();
            let ollama_models = ollama_installed_models();
            let whisper_installed = find_whisper_cli().is_some();
            let brew_available = find_brew().is_some();
            (specs, ollama_installed, ollama_models, whisper_installed, brew_available)
        });

        cx.spawn(async move |w, cx| {
            let (specs, ollama_installed, ollama_models, whisper_installed, brew_available) = task.await;
            let _ = w.update(cx, |_, cx| {
                let mut st = AI_STATE.lock().unwrap();
                st.specs = Some(specs);
                st.ollama_installed = ollama_installed;
                st.ollama_models = ollama_models;
                st.whisper_installed = whisper_installed;
                st.brew_available = brew_available;
                st.probing = false;
                st.probed = true;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn start_ollama_service(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move { start_ollama() });
        cx.spawn(async move |w, cx| {
            let res = task.await;
            let _ = w.update(cx, |w, cx| match res {
                Ok(()) => {
                    w.show_toast_kind(ToastKind::Success, tr("Ollama 已启动", "Ollama started"), cx);
                    w.probe_ai_capabilities(cx);
                }
                Err(e) => {
                    w.show_toast_with(crate::design::Toast::new(ToastKind::Error, tr("启动失败", "Failed to start Ollama")).description(e.to_string()), cx);
                }
            });
        })
        .detach();
    }

    fn start_ai_progress_ticker(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |w, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
                let active = {
                    let st = AI_STATE.lock().unwrap();
                    st.pulling_chat.is_some() || st.downloading_voice.is_some() || st.installing_whisper.is_some()
                };
                let ok = w.update(cx, |_, cx| cx.notify()).is_ok();
                if !active || !ok {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn pull_chat_model(&mut self, model: String, cx: &mut Context<Self>) {
        {
            let mut st = AI_STATE.lock().unwrap();
            if st.pulling_chat.is_some() {
                return;
            }
            st.pulling_chat = Some((model.clone(), 0, "Starting…".into()));
        }
        self.set_pref(|p| p.ai_chat_model = model.clone(), cx);
        self.start_ai_progress_ticker(cx);
        cx.notify();

        let m = model.clone();
        let task = cx.background_executor().spawn(async move {
            pull_ollama_model(&m, |pct, status| {
                if let Ok(mut st) = AI_STATE.lock() {
                    st.pulling_chat = Some((m.clone(), pct, status.to_string()));
                }
            })
        });

        cx.spawn(async move |w, cx| {
            let res = task.await;
            let _ = w.update(cx, |w, cx| {
                {
                    let mut st = AI_STATE.lock().unwrap();
                    st.pulling_chat = None;
                }
                match res {
                    Ok(()) => {
                        w.show_toast_kind(ToastKind::Success, tr("模型下载完成", "Chat model ready"), cx);
                        w.probe_ai_capabilities(cx);
                    }
                    Err(e) => {
                        w.show_toast_with(crate::design::Toast::new(ToastKind::Error, tr("下载失败", "Model download failed")).description(e.to_string()), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn download_voice_model_ui(&mut self, model: String, cx: &mut Context<Self>) {
        {
            let mut st = AI_STATE.lock().unwrap();
            if st.downloading_voice.is_some() {
                return;
            }
            st.downloading_voice = Some((model.clone(), 0, 0, 0));
        }
        self.set_pref(|p| p.ai_voice_model = model.clone(), cx);
        self.start_ai_progress_ticker(cx);
        cx.notify();

        let m = model.clone();
        let task = cx.background_executor().spawn(async move {
            download_whisper_model(&m, |pct, got, total| {
                if let Ok(mut st) = AI_STATE.lock() {
                    st.downloading_voice = Some((m.clone(), pct, got, total));
                }
            })
        });

        cx.spawn(async move |w, cx| {
            let res = task.await;
            let _ = w.update(cx, |w, cx| {
                {
                    let mut st = AI_STATE.lock().unwrap();
                    st.downloading_voice = None;
                }
                match res {
                    Ok(_) => w.show_toast_kind(ToastKind::Success, tr("语音模型已就绪", "Voice model ready"), cx),
                    Err(e) => w.show_toast_with(crate::design::Toast::new(ToastKind::Error, tr("下载失败", "Download failed")).description(e.to_string()), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn install_whisper_cli_ui(&mut self, cx: &mut Context<Self>) {
        {
            let mut st = AI_STATE.lock().unwrap();
            if st.installing_whisper.is_some() {
                return;
            }
            st.installing_whisper = Some("Starting Homebrew…".into());
        }
        self.start_ai_progress_ticker(cx);
        cx.notify();

        let task = cx.background_executor().spawn(async move {
            install_whisper_brew(|status| {
                if let Ok(mut st) = AI_STATE.lock() {
                    st.installing_whisper = Some(status.to_string());
                }
            })
        });
        cx.spawn(async move |w, cx| {
            let res = task.await;
            let _ = w.update(cx, |w, cx| {
                {
                    let mut st = AI_STATE.lock().unwrap();
                    st.installing_whisper = None;
                }
                match res {
                    Ok(()) => {
                        w.show_toast_kind(ToastKind::Success, tr("Whisper CLI 已安装", "Whisper CLI installed"), cx);
                        w.probe_ai_capabilities(cx);
                    }
                    Err(e) => {
                        w.show_toast_with(crate::design::Toast::new(ToastKind::Error, tr("安装失败", "Install failed")).description(e.to_string()), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn ai_settings_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let g = geo();
        let (probed, probing, specs, ollama_installed, ollama_models, whisper_installed, brew_available, pulling_chat, downloading_voice, installing_whisper) = {
            let st = AI_STATE.lock().unwrap();
            (
                st.probed,
                st.probing,
                st.specs.clone(),
                st.ollama_installed,
                st.ollama_models.clone(),
                st.whisper_installed,
                st.brew_available,
                st.pulling_chat.clone(),
                st.downloading_voice.clone(),
                st.installing_whisper.clone(),
            )
        };
        if !probed && !probing {
            self.probe_ai_capabilities(cx);
        }

        let cur_chat = active_chat_model(self);
        let cur_voice = active_voice_model(self);
        let rec_chat = specs.as_ref().map(|s| s.recommended_chat_model()).unwrap_or("qwen2.5:7b");
        let rec_voice = specs.as_ref().map(|s| s.recommended_voice_model()).unwrap_or("small");

        let specs_rows: Vec<AnyElement> = match &specs {
            Some(sp) => vec![
                row(
                    tr("处理器与内存", "Hardware"),
                    Some(format!("{} · {} cores · {} GB RAM · {} GB free", sp.chip, sp.cores, sp.ram_gb, sp.free_disk_gb).into()),
                    Badge::new(sp.tier.label()).into_any_element(),
                )
                .into_any_element(),
            ],
            None => vec![
                div()
                    .w_full()
                    .px(px(g.item_px))
                    .py(px(g.item_py))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(Spinner::new(13.).id("ai-spec-spin"))
                    .child(div().text_size(px(g.text)).text_color(color::muted_foreground()).child(tr("正在检测设备配置…", "Detecting device specifications…")))
                    .into_any_element(),
            ],
        };
        let specs_card = group("ai-specs-group", Some(tr("设备配置", "Device Specs")), specs_rows);

        // Chat with Notes (Ollama)
        let ollama_running = ollama_models.is_some();
        let ollama_status_row = row(
            "Ollama",
            Some(
                if ollama_running {
                    tr("本地服务运行中，可离线问答你的笔记。", "Running locally — ready to answer questions from your notes.")
                } else if ollama_installed {
                    tr("已安装 Ollama，点击启动即可使用。", "Ollama is installed. Start it to enable local note chat.")
                } else {
                    tr("安装免费的 Ollama 后即可在本地运行开源大模型。", "Install free Ollama to run open-source models 100% locally.")
                }
                .into(),
            ),
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(Badge::new(if ollama_running {
                    tr("运行中", "Running")
                } else if ollama_installed {
                    tr("未启动", "Stopped")
                } else {
                    tr("未安装", "Not Installed")
                }))
                .when(!ollama_running && ollama_installed, |d| {
                    d.child(
                        Button::primary("ai-start-ollama")
                            .sized(ButtonSize::Sm)
                            .label(tr("启动", "Start Ollama"))
                            .on_click(cx.listener(|w, _, _, cx| w.start_ollama_service(cx))),
                    )
                })
                .when(!ollama_installed, |d| {
                    d.child(
                        Button::primary("ai-get-ollama")
                            .sized(ButtonSize::Sm)
                            .label(tr("下载 Ollama", "Get Ollama"))
                            .on_click(cx.listener(|_, _, _, cx| { crate::editor::open_link(cx, "https://ollama.com/download"); })),
                    )
                })
                .child(
                    Button::outline("ai-refresh")
                        .sized(ButtonSize::Sm)
                        .disabled(probing)
                        .label(tr("刷新", "Refresh"))
                        .on_click(cx.listener(|w, _, _, cx| w.probe_ai_capabilities(cx))),
                ),
        )
        .into_any_element();

        let mut chat_rows = vec![ollama_status_row];
        for (idx, (id, name, desc)) in CHAT_MODELS.iter().enumerate() {
            let installed = ollama_models.as_ref().is_some_and(|list| model_installed(list, id));
            let is_active = cur_chat == *id;
            let is_rec = rec_chat == *id;
            let pulling_this = pulling_chat.as_ref().filter(|(m, _, _)| m == id).cloned();
            let id_owned = (*id).to_string();
            let id_use = (*id).to_string();

            chat_rows.push(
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
                                    .gap(px(8.))
                                    .child(div().text_size(px(g.text)).font_weight(FontWeight::MEDIUM).text_color(color::foreground()).child(*name))
                                    .when(is_rec, |d| d.child(Badge::new(tr("推荐", "Recommended")))),
                            )
                            .child(div().text_size(px(g.text_xs)).text_color(color::muted_foreground()).child(*desc)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when_some(pulling_this, |d, (_, pct, status)| {
                                d.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_end()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(Spinner::new(11.).id(SharedString::from(format!("pull-spin-{idx}"))))
                                                .child(div().text_size(px(11.)).text_color(color::muted_foreground()).child(format!("{status} · {pct}%"))),
                                        )
                                        .child(progress_bar(pct, 130.)),
                                )
                            })
                            .when(pulling_chat.is_none(), |d| {
                                d.when(installed && !is_active, |b| {
                                    b.child(
                                        Button::outline(SharedString::from(format!("ai-chat-use-{idx}")))
                                            .sized(ButtonSize::Xs)
                                            .label(tr("使用", "Use"))
                                            .on_click(cx.listener(move |w, _, _, cx| {
                                                w.set_pref(|p| p.ai_chat_model = id_use.clone(), cx);
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(installed && is_active, |b| {
                                    b.child(div().flex().items_center().gap(px(4.)).child(icon("check", 13., color::primary())).child(div().text_size(px(g.text_xs)).text_color(color::muted_foreground()).child(tr("已就绪", "Ready"))))
                                })
                                .when(!installed, |b| {
                                    b.child(
                                        Button::outline(SharedString::from(format!("ai-chat-pull-{idx}")))
                                            .sized(ButtonSize::Xs)
                                            .disabled(!ollama_installed)
                                            .label(tr("下载模型", "Download"))
                                            .on_click(cx.listener(move |w, _, _, cx| w.pull_chat_model(id_owned.clone(), cx))),
                                    )
                                })
                            }),
                    )
                    .into_any_element(),
            );
        }
        let chat_card = group("ai-chat-group", Some(tr("笔记问答模型（本地对话）", "Chat with Notes (Local LLM)")), chat_rows);

        // Voice-to-Notes (Whisper)
        let whisper_row = row(
            "Whisper CLI",
            Some(
                if whisper_installed {
                    tr("已安装 whisper-cli，可点击顶部麦克风按钮语音记笔记。", "whisper-cli is installed — click the mic button in the toolbar to dictate notes.")
                } else {
                    tr("使用开源 whisper.cpp 在本地离线转录语音为笔记。", "Uses open-source whisper.cpp for 100% offline speech-to-notes.")
                }
                .into(),
            ),
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(Badge::new(if whisper_installed { tr("已安装", "Installed") } else { tr("未安装", "Not Installed") }))
                .when(!whisper_installed && brew_available, |d| {
                    let is_inst = installing_whisper.is_some();
                    let status_txt = installing_whisper.clone().unwrap_or_default();
                    d.when(is_inst, |b| {
                        b.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(Spinner::new(12.).id("whisper-inst-spin"))
                                .child(div().text_size(px(g.text_xs)).text_color(color::muted_foreground()).child(status_txt)),
                        )
                    })
                    .when(!is_inst, |b| {
                        b.child(
                            Button::primary("ai-install-whisper")
                                .sized(ButtonSize::Sm)
                                .label(tr("一键安装", "Install (Homebrew)"))
                                .on_click(cx.listener(|w, _, _, cx| w.install_whisper_cli_ui(cx))),
                        )
                    })
                }),
        )
        .into_any_element();

        let mut voice_rows = vec![whisper_row];
        for (idx, (id, name, desc)) in VOICE_MODELS.iter().enumerate() {
            let downloaded = whisper_model_path(id).is_file();
            let is_active = cur_voice == *id;
            let is_rec = rec_voice == *id;
            let dl_this = downloading_voice.as_ref().filter(|(m, _, _, _)| m == id).map(|(_, p, g, t)| (*p, *g, *t));
            let id_owned = (*id).to_string();
            let id_use = (*id).to_string();

            voice_rows.push(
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
                                    .gap(px(8.))
                                    .child(div().text_size(px(g.text)).font_weight(FontWeight::MEDIUM).text_color(color::foreground()).child(*name))
                                    .when(is_rec, |d| d.child(Badge::new(tr("推荐", "Recommended")))),
                            )
                            .child(div().text_size(px(g.text_xs)).text_color(color::muted_foreground()).child(*desc)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when_some(dl_this, |d, (pct, got, total)| {
                                let label = if total > 0 {
                                    format!("{pct}% · {:.0}/{:.0} MB", got as f64 / 1_048_576., total as f64 / 1_048_576.)
                                } else {
                                    format!("{:.1} MB", got as f64 / 1_048_576.)
                                };
                                d.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_end()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(Spinner::new(11.).id(SharedString::from(format!("voice-spin-{idx}"))))
                                                .child(div().text_size(px(11.)).text_color(color::muted_foreground()).child(label)),
                                        )
                                        .child(progress_bar(pct, 130.)),
                                )
                            })
                            .when(downloading_voice.is_none(), |d| {
                                d.when(downloaded && !is_active, |b| {
                                    b.child(
                                        Button::outline(SharedString::from(format!("ai-voice-use-{idx}")))
                                            .sized(ButtonSize::Xs)
                                            .label(tr("使用", "Use"))
                                            .on_click(cx.listener(move |w, _, _, cx| {
                                                w.set_pref(|p| p.ai_voice_model = id_use.clone(), cx);
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(downloaded && is_active, |b| {
                                    b.child(div().flex().items_center().gap(px(4.)).child(icon("check", 13., color::primary())).child(div().text_size(px(g.text_xs)).text_color(color::muted_foreground()).child(tr("已就绪", "Ready"))))
                                })
                                .when(!downloaded, |b| {
                                    b.child(
                                        Button::outline(SharedString::from(format!("ai-voice-dl-{idx}")))
                                            .sized(ButtonSize::Xs)
                                            .label(tr("下载模型", "Download"))
                                            .on_click(cx.listener(move |w, _, _, cx| w.download_voice_model_ui(id_owned.clone(), cx))),
                                    )
                                })
                            }),
                    )
                    .into_any_element(),
            );
        }
        let voice_card = group("ai-voice-group", Some(tr("语音记笔记（本地 Whisper）", "Voice-to-Notes (Local Whisper)")), voice_rows);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(g.section_gap))
            .child(specs_card)
            .child(chat_card)
            .child(voice_card)
            .into_any_element()
    }

    pub(crate) fn open_ai_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ai_chat.is_some() {
            self.ai_chat = None;
            cx.notify();
            return;
        }
        let input = cx.new(|cx| TextField::new(tr("向你的笔记提问…", "Ask anything about your notes…"), cx));
        let focus = input.focus_handle(cx);
        self.ai_chat = Some(AiChatState { input, turns: vec![], busy: false, error: None });
        window.focus(&focus, cx);
        if !AI_STATE.lock().unwrap().probed {
            self.probe_ai_capabilities(cx);
        }
        cx.notify();
    }

    pub(crate) fn ask_notes_submit(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = &mut self.ai_chat else { return };
        if chat.busy {
            return;
        }
        let question = chat.input.read(cx).text.trim().to_string();
        if question.is_empty() {
            return;
        }
        chat.input.update(cx, |tf, cx| tf.set_text("", cx));
        chat.busy = true;
        chat.error = None;
        cx.notify();

        let model = active_chat_model(self);
        // Retrieve top matching notes from open vault
        let terms: Vec<String> = question
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 2)
            .map(str::to_string)
            .collect();
        let mut scored: Vec<(usize, String, String)> = self
            .entries
            .iter()
            .filter(|e| e.meta.folder.is_none() && e.meta.kind.is_doc())
            .map(|e| {
                let hay = format!("{} {}", e.title.to_lowercase(), e.tags.join(" ").to_lowercase());
                let score = terms.iter().filter(|t| hay.contains(t.as_str())).count() * 3
                    + usize::from(self.current.as_deref() == Some(e.id.as_str()));
                (score, e.id.clone(), e.title.clone())
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
        scored.truncate(6);

        let mut context_blocks = Vec::new();
        let mut sources = Vec::new();
        for (_, id, title) in scored {
            if let Ok(doc) = self.store.load(&id) {
                let mut body = String::new();
                for b in &doc.blocks {
                    let t = b.text.text.trim();
                    if !t.is_empty() {
                        body.push_str(t);
                        body.push('\n');
                    }
                    if body.len() > 1400 {
                        body.truncate(1400);
                        break;
                    }
                }
                context_blocks.push(format!("### Note: {title}\n{body}"));
                sources.push((id, title));
            }
        }

        let context_str = if context_blocks.is_empty() {
            "No notes found in the workspace yet.".to_string()
        } else {
            context_blocks.join("\n\n")
        };
        let system = "You are Kiku, a helpful local note assistant. Answer the user's question concisely using the provided notes. Cite note titles when relevant.";
        let prompt = format!("Notes context:\n{context_str}\n\nQuestion: {question}");

        let task = cx.background_executor().spawn(async move { ollama_chat(&model, system, &prompt) });
        cx.spawn(async move |w, cx| {
            let res = task.await;
            let _ = w.update(cx, |w, cx| {
                if let Some(chat) = &mut w.ai_chat {
                    chat.busy = false;
                    match res {
                        Ok(answer) => chat.turns.push(ChatTurn { question, answer, sources }),
                        Err(e) => chat.error = Some(e.to_string()),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn render_ai_chat(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.ai_chat.as_ref()?;
        let g = geo();
        let model = active_chat_model(self);

        Some(
            div()
                .id("ai-chat-panel")
                .w(px(360.))
                .flex_none()
                .h_full()
                .border_l_1()
                .border_color(color::border())
                .bg(Theme::bg_body())
                .flex()
                .flex_col()
                .on_key_down(cx.listener(|w, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" {
                        w.ai_chat = None;
                        cx.notify();
                    } else if ev.keystroke.key == "enter" && !ev.keystroke.modifiers.modified() {
                        w.ask_notes_submit(cx);
                    }
                }))
                .child(
                    div()
                        .h(px(crate::app::HEADER_H))
                        .flex_none()
                        .px(px(14.))
                        .border_b_1()
                        .border_color(color::border())
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .min_w_0()
                                .child(icon("ask-agent", 15., color::primary()))
                                .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).truncate().child(tr("向笔记提问", "Ask Notes")))
                                .child(Badge::new(model)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    Button::ghost("ai-chat-settings")
                                        .sized(ButtonSize::Xs)
                                        .icon("settings-gear")
                                        .on_click(cx.listener(|w, _, _, cx| {
                                            w.open_settings(crate::settings::Page::Ai, cx);
                                        })),
                                )
                                .child(
                                    Button::ghost("ai-chat-close")
                                        .sized(ButtonSize::Xs)
                                        .icon("x")
                                        .on_click(cx.listener(|w, _, _, cx| {
                                            w.ai_chat = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("ai-chat-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p(px(14.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .when(chat.turns.is_empty() && !chat.busy, |d| {
                            d.child(
                                div()
                                    .py(px(40.))
                                    .px(px(12.))
                                    .text_center()
                                    .text_size(px(12.5))
                                    .text_color(color::muted_foreground())
                                    .child(tr("在右侧边栏直接向你的笔记提问，全部在本地离线运行。", "Ask anything about your notes while reading — 100% private and local via Ollama.")),
                            )
                        })
                        .children(chat.turns.iter().enumerate().map(|(ti, turn)| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .self_end()
                                        .max_w(px(280.))
                                        .px(px(10.))
                                        .py(px(7.))
                                        .rounded(px(g.field_r))
                                        .bg(color::primary())
                                        .text_color(rgb(0xffffff))
                                        .text_size(px(12.5))
                                        .child(turn.question.clone()),
                                )
                                .child(
                                    div()
                                        .p(px(10.))
                                        .rounded(px(g.field_r))
                                        .bg(color::muted())
                                        .border_1()
                                        .border_color(color::border())
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.))
                                        .child(div().text_size(px(12.5)).line_height(px(19.)).text_color(color::foreground()).child(turn.answer.clone()))
                                        .when(!turn.sources.is_empty(), |c| {
                                            c.child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap(px(5.))
                                                    .children(turn.sources.iter().enumerate().map(|(si, (id, title))| {
                                                        let id = id.clone();
                                                        Button::outline(SharedString::from(format!("ai-src-{ti}-{si}")))
                                                            .sized(ButtonSize::Xs)
                                                            .label(title.clone())
                                                            .on_click(cx.listener(move |w, _, window, cx| {
                                                                w.open(&id, window, cx);
                                                            }))
                                                    })),
                                            )
                                        }),
                                )
                                .into_any_element()
                        }))
                        .when(chat.busy, |d| {
                            d.child(
                                div()
                                    .p(px(8.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(Spinner::new(13.).id("ai-chat-spin"))
                                    .child(div().text_size(px(12.5)).text_color(color::muted_foreground()).child(tr("正在思考…", "Thinking…"))),
                            )
                        }),
                )
                .when_some(chat.error.clone(), |d, err| {
                    d.child(
                        div()
                            .mx(px(14.))
                            .mb(px(8.))
                            .p(px(10.))
                            .rounded(px(g.field_r))
                            .bg(color::muted())
                            .border_1()
                            .border_color(color::border())
                            .text_size(px(12.))
                            .text_color(color::destructive())
                            .child(err),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .p(px(12.))
                        .border_t_1()
                        .border_color(color::border())
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Field::new("ai-chat-field").sized(FieldSize::Default).child(div().flex_1().min_w_0().child(chat.input.clone()))),
                        )
                        .child(
                            Button::primary("ai-chat-send")
                                .sized(ButtonSize::Sm)
                                .disabled(chat.busy)
                                .label(tr("发送", "Ask"))
                                .on_click(cx.listener(|w, _, _, cx| w.ask_notes_submit(cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn toggle_voice_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(rec) = self.voice_rec.as_mut() {
            if rec.transcribing {
                return;
            }
            rec.transcribing = true;
            let wav = rec.wav_path.clone();
            let child = rec.child.lock().unwrap().take();
            let voice_model = active_voice_model(self);
            let chat_model = active_chat_model(self);
            let parent = self.creation_parent();
            let task = cx.background_executor().spawn(async move {
                if let Some(c) = child {
                    stop_recording(c);
                }
                let raw = transcribe_wav(&voice_model, &wav)?;
                let _ = std::fs::remove_file(&wav);
                let formatted = format_voice_notes(&raw, &chat_model);
                Ok::<_, anyhow::Error>(formatted)
            });

            let win_handle = window.window_handle();
            cx.spawn(async move |w, cx| {
                let res = task.await;
                let _ = cx.update_window(win_handle, |_, window, cx| {
                    let _ = w.update(cx, |w, cx| {
                        w.voice_rec = None;
                        match res {
                            Ok(formatted) => {
                                if w.view == crate::app::View::Doc
                                    && let Some(ed) = w.editor.clone()
                                {
                                    ed.update(cx, |e, cx| e.insert_markdown_at_cursor(&formatted, window, cx));
                                    w.show_toast_kind(ToastKind::Success, tr("已插入语音笔记", "Inserted formatted voice note"), cx);
                                } else {
                                    let doc = crate::model::Document {
                                        title: crate::model::RichText::plain(tr("语音笔记", "Voice Note")),
                                        blocks: vec![crate::model::Block::text("")],
                                        ..Default::default()
                                    };
                                    match w.store.create_markdown_in(&doc, "", parent.as_deref()) {
                                        Ok(id) => {
                                            w.entries.set(w.store.list());
                                            w.sort();
                                            w.reveal_in_tree(&id);
                                            w.open(&id, window, cx);
                                            if let Some(ed) = w.editor.clone() {
                                                ed.update(cx, |e, cx| e.insert_markdown_at_cursor(&formatted, window, cx));
                                            }
                                            w.show_toast_kind(ToastKind::Success, tr("已生成语音笔记", "Created voice note"), cx);
                                        }
                                        Err(e) => {
                                            w.show_toast_with(crate::design::Toast::new(ToastKind::Error, tr("保存失败", "Failed to save note")).description(e.to_string()), cx);
                                        }
                                    }
                                }
                                cx.notify();
                            }
                            Err(e) => {
                                w.show_toast_with(crate::design::Toast::new(ToastKind::Error, tr("转录失败", "Transcription failed")).description(e.to_string()), cx);
                                cx.notify();
                            }
                        }
                    });
                });
            })
            .detach();
            cx.notify();
            return;
        }

        let wav = fdl_core::store::Store::settings_dir().join(format!("voice-{}.wav", uuid::Uuid::new_v4()));
        match start_recording(&wav) {
            Ok(child) => {
                self.voice_rec = Some(VoiceRecState {
                    wav_path: wav,
                    child: Arc::new(Mutex::new(Some(child))),
                    started_at: std::time::Instant::now(),
                    transcribing: false,
                });
                cx.notify();
            }
            Err(e) => {
                self.show_toast_with(crate::design::Toast::new(ToastKind::Error, tr("无法录音", "Could not start recording")).description(e.to_string()), cx);
            }
        }
    }

    pub(crate) fn render_voice_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let rec = self.voice_rec.as_ref()?;
        let elapsed = rec.started_at.elapsed().as_secs_f32();
        let secs = elapsed as u64;
        let timer = format!("{}:{:02}", secs / 60, secs % 60);
        let pulse = 0.55 + 0.45 * (elapsed * 4.2).sin();
        let transcribing = rec.transcribing;

        Some(
            div()
                .id("voice-rec-overlay")
                .absolute()
                .bottom(px(22.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("voice-rec-pill")
                        .occlude()
                        .px(px(14.))
                        .py(px(8.))
                        .rounded_full()
                        .bg(color::popover())
                        .border_1()
                        .border_color(color::border())
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .when(!transcribing, |d| {
                            d.child(
                                canvas(
                                    |_, _, _| {},
                                    |_, _, window, _| {
                                        window.request_animation_frame();
                                    },
                                )
                                .absolute()
                                .size_0(),
                            )
                            .child(
                                div()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(rgba(0xef4444ff).opacity(pulse)),
                            )
                            .child(
                                div()
                                    .h(px(18.))
                                    .flex()
                                    .items_center()
                                    .gap(px(3.))
                                    .children((0..7).map(|i| {
                                        let h = 5.0 + 11.0 * ((elapsed * 7.5 + i as f32 * 0.9).sin() * 0.5 + 0.5);
                                        div().w(px(2.5)).h(px(h)).rounded_full().bg(color::primary())
                                    })),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(color::foreground())
                                    .child(format!("{} · {timer}", tr("正在聆听", "Listening"))),
                            )
                            .child(
                                Button::primary("voice-pill-stop")
                                    .sized(ButtonSize::Xs)
                                    .label(tr("完成", "Stop"))
                                    .on_click(cx.listener(|w, _, window, cx| w.toggle_voice_recording(window, cx))),
                            )
                        })
                        .when(transcribing, |d| {
                            d.child(Spinner::new(13.).id("voice-pill-spin")).child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(color::foreground())
                                    .child(tr("正在转录并排版…", "Transcribing & formatting…")),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}
