use crate::config::OmarchyTheme;
use crate::ipc::{UiEvent, UserAction, VisualMode};
use crate::local_actions::LocalAction;
use crate::overlay_gl::OverlayController;
use gtk4::{CssProvider, cairo, gdk, glib, pango};
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Instant;
use tokio::sync::mpsc;

struct SiriAnimState {
    mode: VisualMode,
    is_local: bool,
    target_audio: f32,
    smoothed_audio: f32,
    phase: f64,
    start_instant: Instant,
    last_frame_us: Option<i64>,
    tick_running: bool,
}

pub struct HudController {
    window: gtk4::Window,
    css_provider: CssProvider,
    anim_state: Rc<RefCell<SiriAnimState>>,
    pill_glow_area: gtk4::DrawingArea,
    orb_area: gtk4::DrawingArea,
    entry: gtk4::Entry,
    cwd_popover_label: gtk4::Label,
    model_popover_btn: gtk4::Button,
    tts_popover_btn: gtk4::Button,
    wake_popover_btn: gtk4::Button,
    mute_btn: gtk4::Button,
    panel_revealer: gtk4::Revealer,
    result_card: gtk4::Box,
    status_chip: gtk4::Label,
    transcript_label: gtk4::Label,
    tool_box: gtk4::Box,
    tool_label: gtk4::Label,
    response_scroll: gtk4::ScrolledWindow,
    response_label: gtk4::Label,
    response_buffer: Rc<RefCell<String>>,
    suppress_typing_event: Rc<Cell<bool>>,
    overlay: OverlayController,
}

impl HudController {
    pub fn new(
        overlay: OverlayController,
        action_tx: mpsc::UnboundedSender<UserAction>,
    ) -> Self {
        let css_provider = CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css_provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let window = gtk4::Window::builder()
            .decorated(false)
            .resizable(false)
            .title("Aura Siri")
            .default_width(472)
            .build();

        window.init_layer_shell();
        window.set_namespace(Some("aura-hud"));
        window.set_layer(Layer::Overlay);
        window.set_anchor(Edge::Top, true);
        window.set_margin(Edge::Top, 48);
        window.set_exclusive_zone(0);
        window.set_keyboard_mode(KeyboardMode::Exclusive);
        window.add_css_class("aura-hud-win");

        let anim_state = Rc::new(RefCell::new(SiriAnimState {
            mode: VisualMode::Listening,
            is_local: false,
            target_audio: 0.0,
            smoothed_audio: 0.0,
            phase: 0.0,
            start_instant: Instant::now(),
            last_frame_us: None,
            tick_running: false,
        }));

        // Outer container with subtle padding so the RGB halo around the Siri pill never clips
        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        root.add_css_class("siri-root");
        root.set_width_request(472);

        // ============================================================
        // 1. ICONIC MACOS SEQUOIA SIRI PILL (with 60 FPS RGB rim glow)
        // ============================================================
        let pill_overlay = gtk4::Overlay::new();
        pill_overlay.set_hexpand(true);

        let pill_glow_area = gtk4::DrawingArea::new();
        pill_glow_area.set_hexpand(true);
        pill_glow_area.set_vexpand(true);
        pill_glow_area.set_can_target(false);
        {
            let st = Rc::clone(&anim_state);
            pill_glow_area.set_draw_func(move |_area, cr, w, h| {
                let s = st.borrow();
                draw_siri_pill_rgb_frame(
                    cr,
                    w as f64,
                    h as f64,
                    s.phase,
                    s.smoothed_audio as f64,
                    s.mode,
                    s.is_local,
                );
            });
        }
        pill_overlay.set_child(Some(&pill_glow_area));

        let pill_inner = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        pill_inner.add_css_class("siri-pill-inner");
        pill_inner.set_valign(gtk4::Align::Center);
        pill_inner.set_margin_top(9);
        pill_inner.set_margin_bottom(9);
        pill_inner.set_margin_start(9);
        pill_inner.set_margin_end(9);

        // Liquid 60 FPS Apple Intelligence Siri Orb
        let orb_area = gtk4::DrawingArea::new();
        orb_area.set_content_width(34);
        orb_area.set_content_height(34);
        orb_area.set_valign(gtk4::Align::Center);
        orb_area.set_can_target(false);
        {
            let st = Rc::clone(&anim_state);
            orb_area.set_draw_func(move |_area, cr, w, h| {
                let s = st.borrow();
                let t = s.start_instant.elapsed().as_secs_f64();
                draw_siri_orb(
                    cr,
                    w as f64,
                    h as f64,
                    t,
                    s.smoothed_audio as f64,
                    s.mode,
                    s.is_local,
                );
            });
        }

        // Clean borderless Apple-style input right inside the Siri pill
        let entry = gtk4::Entry::new();
        entry.add_css_class("siri-entry");
        entry.set_placeholder_text(Some("Demander à Aura…"));
        entry.set_hexpand(true);
        entry.set_valign(gtk4::Align::Center);

        let suppress_typing_event = Rc::new(Cell::new(false));
        {
            let tx = action_tx.clone();
            let sup = Rc::clone(&suppress_typing_event);
            entry.connect_changed(move |e| {
                if !sup.get() && !e.text().is_empty() {
                    let _ = tx.send(UserAction::TypingStarted);
                }
            });
        }
        {
            let tx = action_tx.clone();
            let sup = Rc::clone(&suppress_typing_event);
            entry.connect_activate(move |e| {
                let txt = e.text().trim().to_string();
                if !txt.is_empty() {
                    sup.set(true);
                    e.set_text("");
                    sup.set(false);
                    let _ = tx.send(UserAction::SubmitText(txt));
                }
            });
        }

        // Collapsible local quick-actions drawer (hidden by default for pure Siri aesthetic!)
        let panel_revealer = gtk4::Revealer::new();
        panel_revealer.set_transition_type(gtk4::RevealerTransitionType::SlideDown);
        panel_revealer.set_transition_duration(180);
        panel_revealer.set_reveal_child(false);
        panel_revealer.set_child(Some(&build_quick_actions_drawer(&action_tx)));

        // Minimal circular glass icon: ⚡ toggle local actions drawer
        let quick_toggle_btn = gtk4::Button::with_label("⚡");
        quick_toggle_btn.add_css_class("siri-icon-btn");
        quick_toggle_btn.set_valign(gtk4::Align::Center);
        quick_toggle_btn.set_tooltip_text(Some("Actions locales rapides (sans IA)"));
        {
            let rev = panel_revealer.clone();
            quick_toggle_btn.connect_clicked(move |_| {
                rev.set_reveal_child(!rev.reveals_child());
            });
        }

        // Minimal circular glass menu: ⋯ (Model tier, TTS, New conversation, active cwd)
        let menu_btn = gtk4::MenuButton::new();
        menu_btn.set_label("⋯");
        menu_btn.add_css_class("siri-icon-btn");
        menu_btn.set_valign(gtk4::Align::Center);
        menu_btn.set_tooltip_text(Some("Options Aura & Gemini 4 Hydrogen"));

        let popover = gtk4::Popover::new();
        popover.add_css_class("siri-popover");
        let pop_box = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        pop_box.set_margin_top(6);
        pop_box.set_margin_bottom(6);
        pop_box.set_margin_start(6);
        pop_box.set_margin_end(6);

        let cwd_popover_label = gtk4::Label::new(Some("📁 ~"));
        cwd_popover_label.add_css_class("siri-pop-meta");
        cwd_popover_label.set_xalign(0.0);
        cwd_popover_label.set_ellipsize(pango::EllipsizeMode::Middle);
        cwd_popover_label.set_max_width_chars(28);

        let model_popover_btn = gtk4::Button::with_label("✨ Modèle : H4 · Low");
        model_popover_btn.add_css_class("siri-pop-btn");
        {
            let tx = action_tx.clone();
            model_popover_btn.connect_clicked(move |_| {
                let _ = tx.send(UserAction::CycleModel);
            });
        }

        let tts_popover_btn = gtk4::Button::with_label("🔊 Réponse vocale : Activée");
        tts_popover_btn.add_css_class("siri-pop-btn");
        {
            let tx = action_tx.clone();
            tts_popover_btn.connect_clicked(move |_| {
                let _ = tx.send(UserAction::ToggleTts);
            });
        }

        let wake_popover_btn = gtk4::Button::with_label("👂 « Hey Aura » : Activé");
        wake_popover_btn.add_css_class("siri-pop-btn");
        {
            let tx = action_tx.clone();
            wake_popover_btn.connect_clicked(move |_| {
                let _ = tx.send(UserAction::ToggleWakeWord);
            });
        }

        let new_popover_btn = gtk4::Button::with_label("↺ Nouvelle conversation (Ctrl+N)");
        new_popover_btn.add_css_class("siri-pop-btn");
        {
            let tx = action_tx.clone();
            let pop = popover.clone();
            new_popover_btn.connect_clicked(move |_| {
                pop.popdown();
                let _ = tx.send(UserAction::NewConversation);
            });
        }

        pop_box.append(&cwd_popover_label);
        pop_box.append(&model_popover_btn);
        pop_box.append(&tts_popover_btn);
        pop_box.append(&wake_popover_btn);
        pop_box.append(&new_popover_btn);
        popover.set_child(Some(&pop_box));
        menu_btn.set_popover(Some(&popover));

        pill_inner.append(&orb_area);
        pill_inner.append(&entry);
        pill_inner.append(&quick_toggle_btn);
        pill_inner.append(&menu_btn);
        pill_overlay.add_overlay(&pill_inner);
        pill_overlay.set_measure_overlay(&pill_inner, true);

        root.append(&pill_overlay);

        // --- Optional subtle PipeWire mute warning pill ---
        let mute_btn = gtk4::Button::with_label("🎙️ Micro coupé");
        mute_btn.add_css_class("siri-mute-pill");
        mute_btn.set_visible(false);
        {
            let tx = action_tx.clone();
            mute_btn.connect_clicked(move |_| {
                let _ = tx.send(UserAction::UnmuteAudio);
            });
        }
        root.append(&mute_btn);

        // --- Collapsible Local Quick-Actions Drawer ---
        root.append(&panel_revealer);

        // ============================================================
        // 2. FLOATING FROSTED RESPONSE CARD (only shown when active!)
        // ============================================================
        let result_card = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        result_card.add_css_class("siri-response-card");
        result_card.set_visible(false);

        let status_chip = gtk4::Label::new(None);
        status_chip.add_css_class("siri-status-chip");
        status_chip.set_xalign(0.0);
        status_chip.set_ellipsize(pango::EllipsizeMode::End);
        result_card.append(&status_chip);

        let transcript_label = gtk4::Label::new(None);
        transcript_label.add_css_class("siri-transcript-line");
        transcript_label.set_wrap(true);
        transcript_label.set_wrap_mode(pango::WrapMode::WordChar);
        transcript_label.set_xalign(0.0);
        transcript_label.set_visible(false);
        result_card.append(&transcript_label);

        let tool_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        tool_box.add_css_class("siri-tool-pill");
        tool_box.set_visible(false);
        let tool_spinner = gtk4::Spinner::new();
        tool_spinner.set_spinning(true);
        let tool_label = gtk4::Label::new(None);
        tool_label.add_css_class("siri-tool-text");
        tool_label.set_xalign(0.0);
        tool_label.set_ellipsize(pango::EllipsizeMode::End);
        tool_label.set_hexpand(true);
        tool_box.append(&tool_spinner);
        tool_box.append(&tool_label);
        result_card.append(&tool_box);

        let response_scroll = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vscrollbar_policy(gtk4::PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(320)
            .visible(false)
            .build();

        let response_label = gtk4::Label::new(None);
        response_label.add_css_class("siri-response-text");
        response_label.set_wrap(true);
        response_label.set_wrap_mode(pango::WrapMode::WordChar);
        response_label.set_xalign(0.0);
        response_label.set_yalign(0.0);
        response_label.set_selectable(true);
        response_scroll.set_child(Some(&response_label));
        result_card.append(&response_scroll);

        root.append(&result_card);
        window.set_child(Some(&root));

        // Capture-phase key controller: instant Escape & Ctrl+N + auto-focus entry on typing
        let key_ctl = gtk4::EventControllerKey::new();
        key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        {
            let tx = action_tx;
            let entry_ref = entry.clone();
            key_ctl.connect_key_pressed(move |_, key, _code, state| {
                if key == gdk::Key::Escape {
                    let _ = tx.send(UserAction::EscapePressed);
                    return glib::Propagation::Stop;
                }
                if state.contains(gdk::ModifierType::CONTROL_MASK)
                    && (key == gdk::Key::n || key == gdk::Key::N)
                {
                    let _ = tx.send(UserAction::NewConversation);
                    return glib::Propagation::Stop;
                }
                if !entry_ref.has_focus()
                    && !state.contains(gdk::ModifierType::CONTROL_MASK)
                    && !state.contains(gdk::ModifierType::ALT_MASK)
                    && key.to_unicode().is_some_and(|c| !c.is_control())
                {
                    entry_ref.grab_focus();
                }
                glib::Propagation::Proceed
            });
        }
        window.add_controller(key_ctl);

        let ctrl = Self {
            window,
            css_provider,
            anim_state,
            pill_glow_area,
            orb_area,
            entry,
            cwd_popover_label,
            model_popover_btn,
            tts_popover_btn,
            wake_popover_btn,
            mute_btn,
            panel_revealer,
            result_card,
            status_chip,
            transcript_label,
            tool_box,
            tool_label,
            response_scroll,
            response_label,
            response_buffer: Rc::new(RefCell::new(String::new())),
            suppress_typing_event,
            overlay,
        };
        ctrl.refresh_theme(12.0);
        ctrl
    }

    fn start_hud_animation(&self) {
        let should_start = {
            let mut st = self.anim_state.borrow_mut();
            if !st.tick_running {
                st.tick_running = true;
                st.last_frame_us = None;
                true
            } else {
                false
            }
        };
        if !should_start {
            return;
        }

        let state = Rc::clone(&self.anim_state);
        let pill = self.pill_glow_area.clone();
        let orb = self.orb_area.clone();
        let win = self.window.clone();

        self.pill_glow_area.add_tick_callback(move |_area, clock| {
            if !win.is_visible() {
                let mut st = state.borrow_mut();
                st.tick_running = false;
                st.last_frame_us = None;
                return glib::ControlFlow::Break;
            }
            let now_us = clock.frame_time();
            let mut st = state.borrow_mut();
            let dt = match st.last_frame_us {
                Some(prev) => ((now_us - prev).max(1000) as f32 / 1_000_000.0).min(0.05),
                None => 1.0 / 60.0,
            };
            st.last_frame_us = Some(now_us);

            let rate = if st.target_audio > st.smoothed_audio {
                30.0
            } else {
                9.5
            };
            st.smoothed_audio += (st.target_audio - st.smoothed_audio) * (rate * dt).min(1.0);

            // Voice-driven phase integration: calm drift when silent, vivid surge as you speak!
            let base_speed = match st.mode {
                VisualMode::Listening => 0.35,
                VisualMode::Thinking => 1.85,
                VisualMode::ToolRunning => 2.40,
                VisualMode::Speaking => 0.70,
            };
            let audio_surge = (st.smoothed_audio as f64) * 5.8
                + ((st.target_audio - st.smoothed_audio).max(0.0) as f64) * 4.0;
            st.phase += (dt as f64) * (base_speed + audio_surge);
            drop(st);

            pill.queue_draw();
            orb.queue_draw();
            glib::ControlFlow::Continue
        });
    }

    fn refresh_theme(&self, _rounding: f32) {
        let theme = OmarchyTheme::load_current();

        let css = format!(
            r#"
            window.aura-overlay-win, window.aura-hud-win {{
                background: transparent;
                box-shadow: none;
                border: none;
            }}
            .siri-root {{
                background: transparent;
                padding: 2px 4px 6px 4px;
            }}
            .siri-pill-inner {{
                background-color: alpha({bg}, 0.86);
                border-radius: 26px;
                padding: 7px 10px 7px 10px;
                min-height: 40px;
            }}
            .siri-entry {{
                background: transparent;
                border: none;
                box-shadow: none;
                outline: none;
                color: {fg};
                font-size: 14.5px;
                font-weight: 500;
                padding: 0 4px;
                caret-color: #a855f7;
            }}
            .siri-entry:focus {{
                background: transparent;
                border: none;
                box-shadow: none;
                outline: none;
            }}
            .siri-entry placeholder {{
                color: alpha({fg}, 0.52);
                font-weight: 400;
            }}
            .siri-icon-btn, .siri-icon-btn > button {{
                min-width: 28px;
                min-height: 28px;
                padding: 0;
                border-radius: 99px;
                background: alpha({fg}, 0.08);
                border: 1px solid alpha({fg}, 0.11);
                color: alpha({fg}, 0.78);
                font-size: 12.5px;
                font-weight: 700;
                box-shadow: none;
            }}
            .siri-icon-btn:hover, .siri-icon-btn > button:hover {{
                background: alpha({fg}, 0.18);
                color: {fg};
            }}
            popover.siri-popover > contents {{
                background-color: alpha({bg}, 0.96);
                border: 1px solid alpha({fg}, 0.16);
                border-radius: 16px;
                padding: 6px;
                box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
            }}
            .siri-pop-meta {{
                font-size: 11.5px;
                color: alpha({fg}, 0.58);
                padding: 3px 8px;
            }}
            .siri-pop-btn {{
                padding: 6px 10px;
                border-radius: 10px;
                background: alpha({fg}, 0.06);
                border: 1px solid alpha({fg}, 0.08);
                color: {fg};
                font-size: 12.2px;
                font-weight: 500;
            }}
            .siri-pop-btn:hover {{
                background: alpha(#a855f7, 0.22);
                border-color: alpha(#a855f7, 0.45);
            }}
            .siri-mute-pill {{
                padding: 5px 12px;
                font-size: 11.8px;
                font-weight: 600;
                color: #ffd166;
                background: rgba(255, 183, 3, 0.15);
                border: 1px solid rgba(255, 209, 102, 0.35);
                border-radius: 99px;
                margin-left: 6px;
                margin-right: 6px;
            }}
            .siri-quick-drawer {{
                background-color: alpha({bg}, 0.90);
                border: 1px solid alpha({fg}, 0.14);
                border-radius: 20px;
                padding: 10px 11px;
                margin-left: 4px;
                margin-right: 4px;
                box-shadow: 0 12px 32px rgba(0, 0, 0, 0.50);
            }}
            .siri-quick-title {{
                font-size: 10.5px;
                font-weight: 700;
                color: alpha({fg}, 0.52);
                margin-bottom: 3px;
            }}
            .siri-quick-btn {{
                min-height: 27px;
                padding: 3px 7px;
                font-size: 11.2px;
                font-weight: 600;
                color: alpha({fg}, 0.90);
                background: alpha({fg}, 0.07);
                border: 1px solid alpha({fg}, 0.10);
                border-radius: 11px;
            }}
            .siri-quick-btn:hover {{
                background: rgba(16, 185, 129, 0.22);
                border-color: rgba(52, 211, 153, 0.45);
            }}
            .siri-response-card {{
                background-color: alpha({bg}, 0.90);
                color: {fg};
                border-radius: 22px;
                border: 1px solid alpha({fg}, 0.14);
                padding: 13px 16px 14px 16px;
                margin-left: 4px;
                margin-right: 4px;
                box-shadow: 0 16px 40px rgba(0, 0, 0, 0.55);
            }}
            .siri-status-chip {{
                font-size: 11.2px;
                font-weight: 700;
                color: alpha({fg}, 0.56);
                letter-spacing: 0.2px;
            }}
            .siri-transcript-line {{
                font-size: 13.5px;
                font-weight: 600;
                color: alpha({fg}, 0.95);
            }}
            .siri-tool-pill {{
                background-color: rgba(59, 130, 246, 0.14);
                border: 1px solid rgba(96, 165, 250, 0.30);
                border-radius: 12px;
                padding: 6px 10px;
            }}
            .siri-tool-text {{
                font-size: 12.2px;
                font-weight: 600;
                color: #93c5fd;
            }}
            .siri-response-text {{
                font-size: 13.8px;
                line-height: 1.46;
                color: alpha({fg}, 0.94);
                padding-top: 2px;
            }}
            "#,
            bg = theme.background,
            fg = theme.foreground,
        );
        self.css_provider.load_from_string(&css);
    }

    pub fn handle_event(&self, event: UiEvent) {
        match event {
            UiEvent::Show {
                voice_mode,
                cwd_display,
                rounding,
                mute_warning,
                model_label,
                tts_enabled,
                wake_word_enabled,
            } => {
                self.refresh_theme(rounding);
                self.cwd_popover_label
                    .set_text(&format!("📁 {cwd_display}"));
                self.model_popover_btn
                    .set_label(&format!("✨ Modèle : {model_label}"));
                self.tts_popover_btn.set_label(if tts_enabled {
                    "🔊 Réponse vocale : Activée"
                } else {
                    "🔇 Réponse vocale : Coupée"
                });
                self.wake_popover_btn.set_label(if wake_word_enabled {
                    "👂 « Hey Aura » : Activé"
                } else {
                    "👂 « Hey Aura » : Coupé"
                });

                if let Some(warn) = mute_warning {
                    self.mute_btn.set_label(&warn);
                    self.mute_btn.set_visible(true);
                } else {
                    self.mute_btn.set_visible(false);
                }

                let init_mode = if voice_mode {
                    VisualMode::Listening
                } else {
                    VisualMode::Thinking
                };
                {
                    let mut st = self.anim_state.borrow_mut();
                    st.mode = init_mode;
                    st.is_local = false;
                }
                self.overlay.show(rounding, init_mode);

                self.entry.set_placeholder_text(Some(if voice_mode {
                    "À l'écoute… parlez ou écrivez"
                } else {
                    "Demander à Aura…"
                }));

                // Start in pure iconic Siri pill mode (quick panel collapsed unless user clicks ⚡)
                self.panel_revealer.set_reveal_child(false);

                self.window.set_keyboard_mode(KeyboardMode::Exclusive);
                self.window.set_visible(true);
                self.start_hud_animation();

                self.suppress_typing_event.set(true);
                self.entry.set_text("");
                self.suppress_typing_event.set(false);
                self.entry.grab_focus();
            }
            UiEvent::Hide => {
                self.overlay.hide();
                self.tool_box.set_visible(false);
                self.panel_revealer.set_reveal_child(false);
                self.window.set_visible(false);
            }
            UiEvent::SetMode { mode, status_text } => {
                let is_local = status_text.contains("sans IA");
                {
                    let mut st = self.anim_state.borrow_mut();
                    st.mode = mode;
                    st.is_local = is_local;
                }
                self.overlay.set_mode(mode);
                self.status_chip.set_text(&status_text);
                if matches!(mode, VisualMode::Listening) {
                    self.entry.set_placeholder_text(Some(&status_text));
                }
            }
            UiEvent::AudioLevel(level) => {
                self.anim_state.borrow_mut().target_audio = level.clamp(0.0, 1.0);
                self.overlay.set_audio_level(level);
            }
            UiEvent::PartialTranscript(partial) => {
                self.status_chip.set_text("🎙️ Transcription en direct");
                self.transcript_label.set_text(&format!("« {partial}… »"));
                self.transcript_label.set_visible(true);
                self.result_card.set_visible(true);
            }
            UiEvent::TranscriptReady(text) => {
                self.transcript_label.set_text(&format!("« {text} »"));
                self.transcript_label.set_visible(true);
                self.result_card.set_visible(true);
            }
            UiEvent::ToolActivity { active, badge } => {
                if active {
                    self.tool_label.set_text(&badge);
                    self.tool_box.set_visible(true);
                    self.result_card.set_visible(true);
                } else {
                    self.tool_box.set_visible(false);
                }
            }
            UiEvent::LocalResult { text } => {
                self.tool_box.set_visible(false);
                {
                    let mut st = self.anim_state.borrow_mut();
                    st.mode = VisualMode::Speaking;
                    st.is_local = true;
                }
                self.status_chip.set_text("⚡ Exécuté localement · sans IA");
                let mut buf = self.response_buffer.borrow_mut();
                buf.clear();
                buf.push_str(&text);
                self.response_label.set_text(&text);
                self.response_scroll.set_visible(true);
                self.result_card.set_visible(true);
                self.window.set_keyboard_mode(KeyboardMode::OnDemand);
            }
            UiEvent::StreamClear => {
                self.response_buffer.borrow_mut().clear();
                self.response_label.set_text("");
                self.response_scroll.set_visible(false);
                self.transcript_label.set_visible(false);
                self.tool_box.set_visible(false);
                self.result_card.set_visible(false);
            }
            UiEvent::StreamDelta(delta) => {
                let mut buf = self.response_buffer.borrow_mut();
                buf.push_str(&delta);
                let trimmed = buf.trim_end();
                self.response_label.set_text(trimmed);
                if !trimmed.is_empty() {
                    self.status_chip.set_text("✨ Gemini 4 Hydrogen");
                    self.response_scroll.set_visible(true);
                    self.result_card.set_visible(true);
                    self.panel_revealer.set_reveal_child(false);
                    let adj = self.response_scroll.vadjustment();
                    glib::idle_add_local_once(move || {
                        adj.set_value(adj.upper() - adj.page_size());
                    });
                }
            }
            UiEvent::TurnFinished => {
                self.tool_box.set_visible(false);
                self.window.set_keyboard_mode(KeyboardMode::OnDemand);
            }
            UiEvent::ErrorBanner(err) => {
                self.tool_box.set_visible(false);
                self.status_chip.set_text("⚠️ Attention");
                let mut buf = self.response_buffer.borrow_mut();
                if !buf.is_empty() {
                    buf.push_str("\n\n");
                }
                buf.push_str(&format!("Erreur : {err}"));
                self.response_label.set_text(&buf);
                self.response_scroll.set_visible(true);
                self.result_card.set_visible(true);
            }
            UiEvent::ModelUpdated(label) => {
                self.model_popover_btn
                    .set_label(&format!("✨ Modèle : {label}"));
            }
            UiEvent::TtsToggled(enabled) => {
                self.tts_popover_btn.set_label(if enabled {
                    "🔊 Réponse vocale : Activée"
                } else {
                    "🔇 Réponse vocale : Coupée"
                });
            }
            UiEvent::WakeWordToggled(enabled) => {
                self.wake_popover_btn.set_label(if enabled {
                    "👂 « Hey Aura » : Activé"
                } else {
                    "👂 « Hey Aura » : Coupé"
                });
            }
            UiEvent::MuteWarning(warn) => match warn {
                Some(msg) => {
                    self.mute_btn.set_label(&msg);
                    self.mute_btn.set_visible(true);
                }
                None => {
                    self.mute_btn.set_visible(false);
                }
            },
        }
    }
}

/// Draws the voice-reactive macOS Sequoia Apple Intelligence prismatic RGB glow around the Siri pill.
/// Colors surge, orbit faster, and flare outward dynamically on every spoken syllable!
fn draw_siri_pill_rgb_frame(
    cr: &cairo::Context,
    w: f64,
    h: f64,
    phase: f64,
    audio: f64,
    _mode: VisualMode,
    is_local: bool,
) {
    if w < 16.0 || h < 16.0 {
        return;
    }

    let cx = w * 0.5;
    let cy = h * 0.5;
    let rx = w * 0.54;
    let ry = h * 0.90;

    let make_grad = |alpha_scale: f64, shift: f64| {
        let a = phase + shift;
        let g = cairo::LinearGradient::new(
            cx + a.cos() * rx,
            cy + a.sin() * ry,
            cx - a.cos() * rx,
            cy - a.sin() * ry,
        );
        if is_local {
            g.add_color_stop_rgba(0.0, 0.06, 0.78, 0.54, 0.94 * alpha_scale); // Emerald
            g.add_color_stop_rgba(0.5, 0.02, 0.88, 0.98, 0.96 * alpha_scale); // Cyan
            g.add_color_stop_rgba(1.0, 0.24, 0.54, 1.00, 0.94 * alpha_scale); // Siri Blue
        } else {
            g.add_color_stop_rgba(0.00, 0.04, 0.88, 1.00, 0.96 * alpha_scale); // Cyan
            g.add_color_stop_rgba(0.24, 0.24, 0.50, 1.00, 0.96 * alpha_scale); // Blue
            g.add_color_stop_rgba(0.50, 0.68, 0.30, 0.99, 0.96 * alpha_scale); // Violet
            g.add_color_stop_rgba(0.75, 0.98, 0.24, 0.58, 0.96 * alpha_scale); // Rose Magenta
            g.add_color_stop_rgba(1.00, 1.00, 0.58, 0.20, 0.96 * alpha_scale); // Warm Coral
        }
        g
    };

    // 1. Voice-reactive concentric bloom halo around the pill
    let aura_spread = 1.0 + audio * 1.45;
    let aura_alpha = 1.0 + audio * 0.85;
    let layers = [
        (3.0, 10.5 * aura_spread, (0.13 * aura_alpha).min(0.38)),
        (5.5, 6.2 * aura_spread, (0.26 * aura_alpha).min(0.62)),
        (8.0, 2.2 + audio * 1.6, 0.96),
    ];

    for (inset, line_w, alpha) in layers {
        let rw = (w - inset * 2.0).max(4.0);
        let rh = (h - inset * 2.0).max(4.0);
        let rad = (rh * 0.5).min(27.0);
        rounded_rect_path(cr, inset, inset, rw, rh, rad);
        let grad = make_grad(alpha, 0.0);
        let _ = cr.set_source(&grad);
        cr.set_line_width(line_w);
        let _ = cr.stroke();
    }

    // 2. Traveling voice-reactive luminous plasma hotspots orbiting the pill perimeter!
    let _ = cr.save();
    cr.set_operator(cairo::Operator::Screen);

    let pill_inset = 7.5;
    let rw = (w - pill_inset * 2.0).max(4.0);
    let rh = (h - pill_inset * 2.0).max(4.0);
    let rad = (rh * 0.5).min(27.0);

    let hotspots: [(f64, (f64, f64, f64)); 4] = if is_local {
        [
            (0.0, (0.06, 0.92, 0.65)),
            (PI * 0.5, (0.04, 0.90, 1.00)),
            (PI, (0.24, 0.62, 1.00)),
            (PI * 1.5, (0.18, 0.95, 0.78)),
        ]
    } else {
        [
            (0.0, (0.04, 0.92, 1.00)),       // Electric Cyan
            (PI * 0.5, (0.70, 0.32, 1.00)),  // Vivid Violet
            (PI, (1.00, 0.25, 0.60)),        // Rose Magenta
            (PI * 1.5, (1.00, 0.62, 0.22)),  // Warm Coral
        ]
    };

    for (offset, (r, g, b)) in hotspots {
        let theta = phase * 1.35 + offset;
        let hx = cx + theta.cos() * (rw * 0.48);
        let hy = cy + theta.sin() * (rh * 0.48);
        let spot_r = 52.0 + audio * 95.0;
        let spot_alpha = (0.28 + audio * 0.68).min(0.96);

        let grad = cairo::RadialGradient::new(hx, hy, 2.0, hx, hy, spot_r);
        grad.add_color_stop_rgba(0.0, r, g, b, spot_alpha);
        grad.add_color_stop_rgba(0.45, r, g, b, spot_alpha * 0.45);
        grad.add_color_stop_rgba(1.0, r, g, b, 0.0);

        rounded_rect_path(cr, pill_inset, pill_inset, rw, rh, rad);
        let _ = cr.set_source(&grad);
        cr.set_line_width(3.4 + audio * 6.5);
        let _ = cr.stroke();
    }

    // 3. Crisp voice-peak white-tinted energy crest along the rim when speaking
    if audio > 0.08 {
        let crest_angle = -phase * 1.9;
        let sx = cx + crest_angle.cos() * (rw * 0.46);
        let sy = cy + crest_angle.sin() * (rh * 0.46);
        let shimmer = cairo::RadialGradient::new(sx, sy, 1.0, sx, sy, 48.0 + audio * 64.0);
        shimmer.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, (audio * 0.72).min(0.80));
        shimmer.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);

        rounded_rect_path(cr, pill_inset + 0.5, pill_inset + 0.5, rw - 1.0, rh - 1.0, rad);
        let _ = cr.set_source(&shimmer);
        cr.set_line_width(2.0 + audio * 2.4);
        let _ = cr.stroke();
    }

    let _ = cr.restore();
}

/// Draws a 60 FPS liquid Apple Intelligence Siri Orb with orbiting luminous plasma lobes.
fn draw_siri_orb(
    cr: &cairo::Context,
    w: f64,
    h: f64,
    time: f64,
    audio: f64,
    mode: VisualMode,
    is_local: bool,
) {
    let cx = w * 0.5;
    let cy = h * 0.5;
    let base_r = (w.min(h) * 0.44) * (1.0 + audio * 0.08);

    let _ = cr.save();
    cr.arc(cx, cy, base_r, 0.0, 2.0 * PI);
    cr.clip();

    // Dark obsidian glass core
    let bg = cairo::RadialGradient::new(cx, cy, 1.0, cx, cy, base_r);
    bg.add_color_stop_rgba(0.0, 0.14, 0.14, 0.24, 0.98);
    bg.add_color_stop_rgba(1.0, 0.05, 0.05, 0.10, 0.98);
    let _ = cr.set_source(&bg);
    let _ = cr.paint();

    // Orbiting luminous lobes blended additively via Screen operator
    cr.set_operator(cairo::Operator::Screen);

    let speed = match mode {
        VisualMode::Listening => 1.6,
        VisualMode::Thinking => 3.2,
        VisualMode::ToolRunning => 3.8,
        VisualMode::Speaking => 2.2,
    };
    let orbit_r = base_r * (0.34 + audio * 0.18);

    let lobes: [(f64, (f64, f64, f64)); 4] = if is_local {
        [
            (0.0, (0.06, 0.85, 0.62)),
            (1.6, (0.04, 0.88, 1.00)),
            (3.2, (0.24, 0.58, 0.99)),
            (4.7, (0.20, 0.92, 0.72)),
        ]
    } else {
        [
            (0.0, (0.04, 0.88, 1.00)),  // Cyan
            (1.57, (0.67, 0.30, 0.98)), // Violet
            (3.14, (0.97, 0.24, 0.58)), // Magenta
            (4.71, (1.00, 0.58, 0.20)), // Coral
        ]
    };

    for (phase, (r, g, b)) in lobes {
        let a = time * speed + phase;
        let lx = cx + a.cos() * orbit_r;
        let ly = cy + (a * 1.15).sin() * orbit_r;
        let lobe_rad = base_r * (0.78 + audio * 0.24);
        let grad = cairo::RadialGradient::new(lx, ly, 0.5, lx, ly, lobe_rad);
        grad.add_color_stop_rgba(0.0, r, g, b, 0.92);
        grad.add_color_stop_rgba(0.55, r, g, b, 0.42);
        grad.add_color_stop_rgba(1.0, r, g, b, 0.0);
        let _ = cr.set_source(&grad);
        let _ = cr.paint();
    }

    // Subtle glass specular highlight
    cr.set_operator(cairo::Operator::Over);
    let spec = cairo::RadialGradient::new(
        cx - base_r * 0.30,
        cy - base_r * 0.34,
        0.5,
        cx - base_r * 0.22,
        cy - base_r * 0.24,
        base_r * 0.65,
    );
    spec.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.48);
    spec.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
    let _ = cr.set_source(&spec);
    let _ = cr.paint();

    let _ = cr.restore();
}

fn rounded_rect_path(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let rad = r.min(w * 0.5).min(h * 0.5);
    cr.new_sub_path();
    cr.arc(x + w - rad, y + rad, rad, -PI * 0.5, 0.0);
    cr.arc(x + w - rad, y + h - rad, rad, 0.0, PI * 0.5);
    cr.arc(x + rad, y + h - rad, rad, PI * 0.5, PI);
    cr.arc(x + rad, y + rad, rad, PI, PI * 1.5);
    cr.close_path();
}

fn build_quick_actions_drawer(action_tx: &mpsc::UnboundedSender<UserAction>) -> gtk4::Box {
    let container = gtk4::Box::new(gtk4::Orientation::Vertical, 5);
    container.add_css_class("siri-quick-drawer");

    let title = gtk4::Label::new(Some(
        "⚡ Actions locales instantanées (0 appel Gemini 4)",
    ));
    title.add_css_class("siri-quick-title");
    title.set_xalign(0.0);
    container.append(&title);

    let row1: &[(&str, &str, LocalAction)] = &[
        ("🔉 -15%", "Baisser le volume", LocalAction::VolumeDown),
        ("🔊 +15%", "Monter le volume", LocalAction::VolumeUp),
        ("🔇 Muet", "Couper / réactiver le son", LocalAction::MuteToggle),
        ("⏮", "Piste précédente", LocalAction::MediaPrev),
        ("⏯", "Lecture / Pause", LocalAction::MediaPlayPause),
        ("⏭", "Piste suivante", LocalAction::MediaNext),
        ("🕒 Heure", "Heure actuelle", LocalAction::TimeNow),
    ];

    let row2: &[(&str, &str, LocalAction)] = &[
        ("🔅 Écran -", "Baisser la luminosité", LocalAction::BrightnessDown),
        ("🔆 Écran +", "Monter la luminosité", LocalAction::BrightnessUp),
        ("🌙 Nuit", "Lumière nocturne", LocalAction::NightlightToggle),
        ("🔕 Silence", "Ne pas déranger", LocalAction::DoNotDisturbToggle),
        ("🖼️ Fond", "Fond d'écran suivant", LocalAction::WallpaperNext),
        ("🎨 Thèmes", "Sélecteur de thèmes", LocalAction::ThemeSwitcher),
    ];

    let row3: &[(&str, &str, LocalAction)] = &[
        ("🔋 Système", "Batterie, RAM & CPU", LocalAction::SystemSummary),
        ("📸 Capture", "Capture d'écran (zone)", LocalAction::ScreenshotRegion),
        ("🔎 OCR", "Extraire le texte", LocalAction::OcrScreen),
        ("🌐 Web", "Navigateur", LocalAction::LaunchBrowser),
        ("💻 Term", "Terminal", LocalAction::LaunchTerminal),
        ("📁 Fichiers", "Fichiers", LocalAction::LaunchFiles),
        ("🔒 Lock", "Verrouiller l'écran", LocalAction::LockScreen),
    ];

    for spec in [row1, row2, row3] {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 5);
        for (label, tip, act) in spec {
            let btn = gtk4::Button::with_label(label);
            btn.add_css_class("siri-quick-btn");
            btn.set_hexpand(true);
            btn.set_tooltip_text(Some(tip));
            let tx = action_tx.clone();
            let act_clone = act.clone();
            btn.connect_clicked(move |_| {
                let _ = tx.send(UserAction::TriggerLocalAction(act_clone.clone()));
            });
            row.append(&btn);
        }
        container.append(&row);
    }

    container
}
