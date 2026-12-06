//! notes: Google Keep–style sticky notes and interactive checklists for the CMF Watch Pro 2.
//!
//! - Colored sticky-note cards (Amber, Coral, Mint, Sky, Lavender, Slate) with pinning, filters
//!   (`All` / `Pinned` / `Lists`), quick templates, and Note <-> Checklist conversion.
//! - Page next to the watch face (`app_features!(WIDGET | PAGE)`): shows a compact notes list with
//!   an "Open App" button; stays alive across `PAUSE`/`RESUME` and reloads fresh notes on return.
//! - Interactive checklists: tap to toggle items in-place, long-press to edit an item, add/remove items,
//!   or clear checked items.
//! - Built-in flicker-free QWERTY + `123`/symbols keyboard (borrowed from `metrolist`) with manual Shift
//!   only (no auto-capitalization) and `keep_screen_on(true)` while typing.
//! - Multi-column widget card (stub 10+) with custom 40x40 icons, falling back to a text widget on older stubs.
#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod screen;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::model::{
        pack_time, trim_ascii, Filter, Model, NoteColor, NoteKind, StrBuf, BLOB_MAX, BODY_MAX,
        ITEM_MAX, TITLE_MAX,
    };
    use crate::screen::{
        self, ColorView, ConfirmAction, ConfirmView, EditField, EditMode, ExperimentalView,
        HomeView, KeyAction, KeyboardView, LabelsView, NoteView, PageView, SettingsView,
        TemplateView, CLICKED, LONG_PRESSED,
    };
    use cmf_wp2_app::lv::{Batch, Lv, Obj, ROOT};
    use cmf_wp2_app::{Api, Column, BUTTON, LV, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::WIDGET | cmf_wp2_app::PAGE);

    const HZ: u16 = 31;
    const TICK_DUTY: u16 = 400;
    const TICK_MS: u32 = 25;
    /// Debounce back swipes so one right-swipe never exits two screens.
    const BACK_GAP_MS: u32 = 250;

    // Keep large structures off the watch's 8 KiB app thread stack.
    static mut MODEL: Model = Model::new();
    static mut STORE: [u8; BLOB_MAX] = [0; BLOB_MAX];
    static mut DRAFT: Draft = Draft::empty();

    struct Draft {
        title: [u8; TITLE_MAX],
        title_len: usize,
        body: [u8; BODY_MAX],
        body_len: usize,
        item: [u8; ITEM_MAX],
        item_len: usize,
    }

    impl Draft {
        const fn empty() -> Self {
            Self {
                title: [0; TITLE_MAX],
                title_len: 0,
                body: [0; BODY_MAX],
                body_len: 0,
                item: [0; ITEM_MAX],
                item_len: 0,
            }
        }

        fn clear(&mut self) {
            self.title_len = 0;
            self.body_len = 0;
            self.item_len = 0;
        }

        fn set_title(&mut self, s: &str) {
            let n = crate::model::floor_char_boundary(s, TITLE_MAX);
            self.title[..n].copy_from_slice(&s.as_bytes()[..n]);
            self.title_len = n;
        }

        fn set_body(&mut self, s: &str) {
            let n = crate::model::floor_char_boundary(s, BODY_MAX);
            self.body[..n].copy_from_slice(&s.as_bytes()[..n]);
            self.body_len = n;
        }

        fn set_item(&mut self, s: &str) {
            let n = crate::model::floor_char_boundary(s, ITEM_MAX);
            self.item[..n].copy_from_slice(&s.as_bytes()[..n]);
            self.item_len = n;
        }

        fn title(&self) -> &str {
            core::str::from_utf8(&self.title[..self.title_len]).unwrap_or("")
        }

        fn body(&self) -> &str {
            core::str::from_utf8(&self.body[..self.body_len]).unwrap_or("")
        }

        fn item(&self) -> &str {
            core::str::from_utf8(&self.item[..self.item_len]).unwrap_or("")
        }

        fn active_str(&self, mode: EditMode) -> &str {
            match mode {
                EditMode::TextNote(EditField::Title) | EditMode::ChecklistTitle => self.title(),
                EditMode::TextNote(EditField::Body) => self.body(),
                EditMode::ChecklistItem
                | EditMode::EditChecklistItem
                | EditMode::SearchQuery
                | EditMode::NewLabel => self.item(),
            }
        }

        fn push_byte(&mut self, mode: EditMode, b: u8) -> bool {
            match mode {
                EditMode::TextNote(EditField::Title) | EditMode::ChecklistTitle => {
                    if self.title_len < TITLE_MAX {
                        self.title[self.title_len] = b;
                        self.title_len += 1;
                        return true;
                    }
                }
                EditMode::TextNote(EditField::Body) => {
                    if self.body_len < BODY_MAX {
                        self.body[self.body_len] = b;
                        self.body_len += 1;
                        return true;
                    }
                }
                EditMode::ChecklistItem
                | EditMode::EditChecklistItem
                | EditMode::SearchQuery
                | EditMode::NewLabel => {
                    if self.item_len < ITEM_MAX {
                        self.item[self.item_len] = b;
                        self.item_len += 1;
                        return true;
                    }
                }
            }
            false
        }

        fn pop_char(&mut self, mode: EditMode) -> bool {
            let (buf, len): (&[u8], &mut usize) = match mode {
                EditMode::TextNote(EditField::Title) | EditMode::ChecklistTitle => {
                    (&self.title, &mut self.title_len)
                }
                EditMode::TextNote(EditField::Body) => (&self.body, &mut self.body_len),
                EditMode::ChecklistItem
                | EditMode::EditChecklistItem
                | EditMode::SearchQuery
                | EditMode::NewLabel => (&self.item, &mut self.item_len),
            };
            if *len == 0 {
                return false;
            }
            let mut n = *len - 1;
            while n > 0 && (buf[n] & 0xC0) == 0x80 {
                n -= 1;
            }
            *len = n;
            true
        }
    }

    #[derive(Clone, Copy)]
    enum EditTarget {
        NewTextNote,
        NewTemplate,
        EditTextNote(u16),
        NewChecklist,
        EditChecklistTitle(u16),
        AddChecklistItem(u16),
        EditChecklistItem(u16, usize),
        Search,
        NewLabel,
    }

    #[derive(Clone, Copy)]
    enum View {
        Page(PageView),
        Home(HomeView),
        Templates(TemplateView),
        Settings(SettingsView),
        Experimental(ExperimentalView),
        Labels(LabelsView),
        Note(NoteView),
        Color(ColorView),
        Confirm(ConfirmView),
        Keyboard {
            view: KeyboardView,
            target: EditTarget,
            mode: EditMode,
            shift: bool,
            symbols: bool,
        },
    }

    struct App {
        api: &'static Api,
        lv: Lv,
        b: Batch,
        model: &'static mut Model,
        draft: &'static mut Draft,
        view: View,
        on_page: bool,
        /// When `true` on a watch-face page, leaving NoteView returns to compact `PageView` instead of `HomeView`.
        return_to_page: bool,
        filter: Filter,
        label_filter: u8,
        search_query: StrBuf<40>,
        exp_taps: u8,
        screen_awake: bool,
        last_widget: Option<(usize, usize, usize, usize)>,
        buzz_off: Option<u32>,
        last_back: u32,
    }

    impl App {
        fn root(&self) -> Obj {
            match self.view {
                View::Page(v) => v.root,
                View::Home(v) => v.root,
                View::Templates(v) => v.root,
                View::Settings(v) => v.root,
                View::Experimental(v) => v.root,
                View::Labels(v) => v.root,
                View::Note(v) => v.root,
                View::Color(v) => v.root,
                View::Confirm(v) => v.root,
                View::Keyboard { view, .. } => view.root,
            }
        }

        fn set_screen_awake(&mut self, on: bool) {
            if self.screen_awake != on {
                self.api.keep_screen_on(on);
                self.screen_awake = on;
            }
        }

        fn buzz(&mut self) {
            if !self.model.settings.haptics {
                return;
            }
            if self.api.vibrate(TICK_DUTY, HZ) == 0 {
                self.buzz_off = Some(self.api.now().wrapping_add(TICK_MS));
            } else {
                self.api.vibrate(0, HZ);
            }
        }

        fn stop_buzz(&mut self) {
            if self.buzz_off.take().is_some() {
                self.api.vibrate(0, HZ);
            }
        }

        fn reload_from_flash(&mut self) -> bool {
            let blob = unsafe { &mut *core::ptr::addr_of_mut!(STORE) };
            let loaded = self.api.load(blob);
            if loaded > 0 && self.model.load(&blob[..loaded as usize]) && self.model.initialized {
                true
            } else {
                false
            }
        }

        #[inline(never)]
        fn save(&mut self) {
            let blob = unsafe { &mut *core::ptr::addr_of_mut!(STORE) };
            let n = self.model.save(blob);
            if n > 0 {
                self.api.save(&blob[..n]);
            }
            self.update_widget();
        }

        #[inline(never)]
        fn buzz_save(&mut self) {
            self.buzz();
            self.save();
        }

        fn update_widget(&mut self) {
            let stats = self.model.widget_stats();
            if self.last_widget == Some(stats) {
                return;
            }
            let (total, pinned, done, tasks) = stats;
            let mut v_notes = StrBuf::<10>::new();
            v_notes.push_usize(total);
            let mut v_pin = StrBuf::<10>::new();
            v_pin.push_usize(pinned);
            let mut v_tasks = StrBuf::<10>::new();
            if tasks == 0 {
                v_tasks.push_byte(b'0');
            } else {
                v_tasks.push_usize(done);
                v_tasks.push_byte(b'/');
                v_tasks.push_usize(tasks);
            }
            let cols = [
                Column { caption: "Notes", icon: Some(0), value: v_notes.as_str() },
                Column { caption: "Pinned", icon: Some(1), value: v_pin.as_str() },
                Column { caption: "Tasks", icon: Some(2), value: v_tasks.as_str() },
            ];
            if self.api.widget_columns(&cols) != 0 {
                let summary = self.model.widget_summary();
                self.api.widget("Notes", summary.as_str());
            }
            self.last_widget = Some(stats);
        }

        fn show_page(&mut self) {
            self.set_screen_awake(false);
            self.return_to_page = true;
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| screen::page_view(&mut self.b, &mut flush, self.model))
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            if let Ok(v) = res {
                self.view = View::Page(v);
            }
        }

        fn show_home(&mut self) {
            self.set_screen_awake(false);
            self.return_to_page = false;
            self.exp_taps = 0;
            let lv = self.lv;
            let filter = self.filter;
            let label_filter = self.label_filter;
            let search = self.search_query;
            let on_page = self.on_page;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| {
                    screen::home_view(
                        &mut self.b,
                        &mut flush,
                        self.model,
                        filter,
                        label_filter,
                        search.as_str(),
                        on_page,
                    )
                })
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            if let Ok(v) = res {
                self.view = View::Home(v);
            }
        }

        fn show_templates(&mut self) {
            self.set_screen_awake(false);
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| screen::template_view(&mut self.b, &mut flush, self.model))
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            match res {
                Ok(v) => self.view = View::Templates(v),
                Err(_) => self.show_home(),
            }
        }

        fn show_settings(&mut self) {
            self.set_screen_awake(false);
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| screen::settings_view(&mut self.b, &mut flush, self.model))
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            match res {
                Ok(v) => self.view = View::Settings(v),
                Err(_) => self.show_home(),
            }
        }

        fn show_experimental(&mut self) {
            self.set_screen_awake(false);
            self.exp_taps = 0;
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| screen::experimental_view(&mut self.b, &mut flush, self.model))
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            match res {
                Ok(v) => self.view = View::Experimental(v),
                Err(_) => self.show_settings(),
            }
        }

        fn now_packed(&self) -> u32 {
            self.api
                .time()
                .map_or(0, |t| pack_time(t.month, t.day, t.hour, t.minute))
        }

        fn show_labels(&mut self) {
            self.set_screen_awake(false);
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| screen::labels_view(&mut self.b, &mut flush, self.model))
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            match res {
                Ok(v) => self.view = View::Labels(v),
                Err(_) => self.show_experimental(),
            }
        }

        fn show_note(&mut self, id: u16) {
            self.set_screen_awake(self.model.settings.keep_screen_on);
            let Some(idx) = self.model.find(id) else {
                if self.on_page && self.return_to_page {
                    self.show_page();
                } else {
                    self.show_home();
                }
                return;
            };
            let note = self.model.notes[idx];
            let mut lname = StrBuf::<20>::new();
            lname.push_str(self.model.label_name(note.label));
            let settings = self.model.settings;
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| {
                    screen::note_view(&mut self.b, &mut flush, &note, lname.as_str(), settings)
                })
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            match res {
                Ok(v) => self.view = View::Note(v),
                Err(_) => self.show_home(),
            }
        }

        fn show_color(&mut self, id: u16) {
            self.set_screen_awake(false);
            let Some(idx) = self.model.find(id) else {
                self.show_home();
                return;
            };
            let note = self.model.notes[idx];
            let pal = self.model.settings.palette();
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| screen::color_view(&mut self.b, &mut flush, &note, pal))
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            match res {
                Ok(v) => self.view = View::Color(v),
                Err(_) => self.show_note(id),
            }
        }

        fn show_confirm(&mut self, action: ConfirmAction, detail: &str) {
            self.set_screen_awake(false);
            let pal = self.model.settings.palette();
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| screen::confirm_view(&mut self.b, &mut flush, action, detail, pal))
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            match res {
                Ok(v) => self.view = View::Confirm(v),
                Err(_) => match action {
                    ConfirmAction::DeleteNote(id) => self.show_note(id),
                    ConfirmAction::ClearAllNotes | ConfirmAction::ResetTemplates => {
                        self.show_settings()
                    }
                },
            }
        }

        fn show_confirm_delete(&mut self, id: u16) {
            let Some(idx) = self.model.find(id) else {
                self.show_home();
                return;
            };
            let note = self.model.notes[idx];
            self.show_confirm(ConfirmAction::DeleteNote(id), note.display_title());
        }

        fn show_keyboard(&mut self, target: EditTarget, mode: EditMode, accent: i32) {
            let lv = self.lv;
            let mut flush = |b: &mut Batch| b.submit(&lv);
            let old = self.root();
            let pal = self.model.settings.palette();
            let text = self.draft.active_str(mode);
            let initial_shift = self.model.settings.auto_caps && text.is_empty();
            let res = screen::leave(&mut self.b, old)
                .and_then(|_| {
                    screen::keyboard_view(
                        &mut self.b,
                        &mut flush,
                        mode,
                        text,
                        accent,
                        pal,
                        initial_shift,
                        false,
                    )
                })
                .and_then(|v| self.b.submit(&lv).map(|_| v));
            match res {
                Ok(view) => {
                    self.set_screen_awake(true);
                    self.view =
                        View::Keyboard { view, target, mode, shift: initial_shift, symbols: false };
                }
                Err(_) => self.show_home(),
            }
        }

        fn start_new_note(&mut self) {
            self.draft.clear();
            let accent = self.model.settings.palette().accent;
            self.show_keyboard(
                EditTarget::NewTextNote,
                EditMode::TextNote(EditField::Title),
                accent,
            );
        }

        fn start_new_checklist(&mut self) {
            self.draft.clear();
            let accent = self.model.settings.palette().accent;
            self.show_keyboard(EditTarget::NewChecklist, EditMode::ChecklistTitle, accent);
        }

        fn start_edit_note(&mut self, id: u16) {
            let Some(idx) = self.model.find(id) else {
                self.show_home();
                return;
            };
            let note = self.model.notes[idx];
            let pal = self.model.settings.palette();
            let accent = pal.card_accent(note.color);
            self.draft.clear();
            self.draft.set_title(note.title());
            match note.kind {
                NoteKind::Text => {
                    self.draft.set_body(note.text_body());
                    let field = if trim_ascii(note.title()).is_empty() {
                        EditField::Title
                    } else {
                        EditField::Body
                    };
                    self.show_keyboard(
                        EditTarget::EditTextNote(id),
                        EditMode::TextNote(field),
                        accent,
                    );
                }
                NoteKind::Checklist => {
                    self.show_keyboard(
                        EditTarget::EditChecklistTitle(id),
                        EditMode::ChecklistTitle,
                        accent,
                    );
                }
            }
        }

        fn start_add_item(&mut self, id: u16) {
            let Some(idx) = self.model.find(id) else {
                self.show_home();
                return;
            };
            let pal = self.model.settings.palette();
            let accent = pal.card_accent(self.model.notes[idx].color);
            self.draft.clear();
            self.show_keyboard(EditTarget::AddChecklistItem(id), EditMode::ChecklistItem, accent);
        }

        fn start_edit_item(&mut self, id: u16, item_idx: usize) {
            let Some(idx) = self.model.find(id) else {
                self.show_home();
                return;
            };
            let note = self.model.notes[idx];
            let Some(it) = note.item(item_idx) else { return };
            let pal = self.model.settings.palette();
            let accent = pal.card_accent(note.color);
            self.draft.clear();
            self.draft.set_item(it.text);
            self.buzz();
            self.show_keyboard(
                EditTarget::EditChecklistItem(id, item_idx),
                EditMode::EditChecklistItem,
                accent,
            );
        }

        fn cancel_keyboard(&mut self, target: EditTarget) {
            match target {
                EditTarget::NewTextNote | EditTarget::NewChecklist | EditTarget::Search => {
                    self.show_home()
                }
                EditTarget::NewTemplate => self.show_templates(),
                EditTarget::NewLabel => self.show_labels(),
                EditTarget::EditTextNote(id)
                | EditTarget::EditChecklistTitle(id)
                | EditTarget::AddChecklistItem(id)
                | EditTarget::EditChecklistItem(id, _) => self.show_note(id),
            }
        }

        #[inline(never)]
        fn commit_keyboard(&mut self, target: EditTarget) {
            let ts = self.now_packed();
            match target {
                EditTarget::Search => {
                    let mut q = StrBuf::<40>::new();
                    q.push_str(trim_ascii(self.draft.item()));
                    self.search_query = q;
                    self.buzz();
                    self.show_home();
                }
                EditTarget::NewLabel => {
                    let name = trim_ascii(self.draft.item());
                    if !name.is_empty() && self.model.add_label(name) {
                        self.buzz_save();
                    }
                    self.show_labels();
                }
                EditTarget::NewTemplate => {
                    let title = trim_ascii(self.draft.title());
                    let body = trim_ascii(self.draft.body());
                    if !title.is_empty() || !body.is_empty() {
                        let color = self.model.settings.default_color;
                        if self.model.add_custom_template(NoteKind::Text, color, title, body) {
                            self.buzz_save();
                        }
                    }
                    self.show_templates();
                }
                EditTarget::NewTextNote => {
                    let title = trim_ascii(self.draft.title());
                    let body = trim_ascii(self.draft.body());
                    if title.is_empty() && body.is_empty() {
                        self.show_home();
                        return;
                    }
                    let color = self.model.settings.default_color;
                    if let Some(idx) = self.model.create_note(NoteKind::Text, color, title) {
                        let id = self.model.notes[idx].id;
                        if !self.model.update_text_note(id, title, body) {
                            self.model.delete_note(id);
                            self.show_home();
                            return;
                        }
                        self.model.set_note_timestamp(id, ts);
                        self.buzz_save();
                        self.show_note(id);
                    } else {
                        self.show_home();
                    }
                }
                EditTarget::EditTextNote(id) => {
                    let title = trim_ascii(self.draft.title());
                    let body = self.draft.body();
                    if self.model.update_text_note(id, title, body) {
                        self.model.set_note_timestamp(id, ts);
                        self.buzz_save();
                    }
                    self.show_note(id);
                }
                EditTarget::NewChecklist => {
                    let color = self.model.settings.default_color;
                    let raw = trim_ascii(self.draft.title());
                    let title = if raw.is_empty() { "Checklist" } else { raw };
                    if let Some(idx) = self.model.create_note(NoteKind::Checklist, color, title) {
                        let id = self.model.notes[idx].id;
                        self.model.set_note_timestamp(id, ts);
                        self.buzz_save();
                        self.show_note(id);
                    } else {
                        self.show_home();
                    }
                }
                EditTarget::EditChecklistTitle(id) => {
                    let title = trim_ascii(self.draft.title());
                    if self.model.update_title(id, title) {
                        self.model.set_note_timestamp(id, ts);
                        self.buzz_save();
                    }
                    self.show_note(id);
                }
                EditTarget::AddChecklistItem(id) => {
                    let item = trim_ascii(self.draft.item());
                    if !item.is_empty() && self.model.add_check_item(id, item) {
                        self.model.set_note_timestamp(id, ts);
                        self.buzz_save();
                    }
                    self.show_note(id);
                }
                EditTarget::EditChecklistItem(id, item_idx) => {
                    let item = trim_ascii(self.draft.item());
                    if !item.is_empty() && self.model.update_check_item(id, item_idx, item) {
                        self.model.set_note_timestamp(id, ts);
                        self.buzz_save();
                    }
                    self.show_note(id);
                }
            }
        }

        fn leave_note_view(&mut self) {
            if self.on_page && self.return_to_page {
                self.show_page();
            } else {
                self.show_home();
            }
        }

        fn handle_long_press(&mut self, h: u16) {
            if let View::Note(v) = self.view {
                if let Some(k) = v.item_rows[..v.item_count].iter().position(|o| o.0 == h) {
                    self.start_edit_item(v.note_id, k);
                }
            }
        }

        #[inline(never)]
        fn handle_tap(&mut self, h: u16) {
            match self.view {
                View::Page(v) => {
                    if h == v.open_app_btn.0 {
                        self.show_home();
                    } else if let Some(k) = v.cards[..v.count].iter().position(|o| o.0 == h) {
                        self.return_to_page = true;
                        self.show_note(v.note_ids[k]);
                    }
                }
                View::Home(v) => {
                    if h == v.new_note_btn.0 {
                        self.start_new_note();
                    } else if h == v.new_list_btn.0 {
                        self.start_new_checklist();
                    } else if h == v.tmpl_btn.0 {
                        self.show_templates();
                    } else if h == v.filter_all.0 && self.filter != Filter::All {
                        self.filter = Filter::All;
                        self.show_home();
                    } else if h == v.filter_pinned.0 && self.filter != Filter::Pinned {
                        self.filter = Filter::Pinned;
                        self.show_home();
                    } else if h == v.filter_lists.0 && self.filter != Filter::Lists {
                        self.filter = Filter::Lists;
                        self.show_home();
                    } else if h == v.settings_btn.0 {
                        self.show_settings();
                    } else if v.search_btn != ROOT && h == v.search_btn.0 {
                        self.draft.clear();
                        self.draft.set_item(self.search_query.as_str());
                        let accent = self.model.settings.palette().accent;
                        self.show_keyboard(EditTarget::Search, EditMode::SearchQuery, accent);
                    } else if v.clear_search_btn != ROOT && h == v.clear_search_btn.0 {
                        self.search_query = StrBuf::new();
                        self.buzz();
                        self.show_home();
                    } else if v.label_filter_btn != ROOT && h == v.label_filter_btn.0 {
                        self.label_filter = self.model.next_label_filter(self.label_filter);
                        self.buzz();
                        self.show_home();
                    } else if v.filter_archived != ROOT && h == v.filter_archived.0
                        && self.filter != Filter::Archived
                    {
                        self.filter = Filter::Archived;
                        self.show_home();
                    } else if v.back_page_btn != ROOT && h == v.back_page_btn.0 {
                        self.show_page();
                    } else if let Some(k) = v.cards[..v.count].iter().position(|o| o.0 == h) {
                        self.return_to_page = false;
                        self.show_note(v.note_ids[k]);
                    }
                }
                View::Templates(v) => {
                    if h == v.back_btn.0 {
                        self.show_home();
                    } else if h == v.new_tmpl_btn.0 {
                        self.draft.clear();
                        let accent = self.model.settings.palette().accent;
                        self.show_keyboard(EditTarget::NewTemplate, EditMode::TextNote(EditField::Title), accent);
                    } else if let Some(i) = v.remove_btns[..v.count].iter().position(|o| o.0 == h) {
                        if self.model.remove_template(i) {
                            self.buzz();
                            self.save();
                            self.show_templates();
                        }
                    } else if let Some(i) = v.cards[..v.count].iter().position(|o| o.0 == h) {
                        if let Some(idx) = self.model.create_from_user_template(i) {
                            let id = self.model.notes[idx].id;
                            self.buzz();
                            self.save();
                            self.show_note(id);
                        } else {
                            self.show_home();
                        }
                    }
                }
                View::Settings(v) => {
                    let mut changed = true;
                    if h == v.back_btn.0 {
                        self.show_home();
                        return;
                    } else if h == v.templates_btn.0 {
                        self.show_templates();
                        return;
                    } else if h == v.reset_tmpl_btn.0 {
                        self.exp_taps = 0;
                        self.show_confirm(ConfirmAction::ResetTemplates, "Restore default templates?");
                        return;
                    } else if h == v.clear_notes_btn.0 {
                        self.exp_taps = 0;
                        self.show_confirm(ConfirmAction::ClearAllNotes, "Delete all saved notes?");
                        return;
                    } else if h == v.version_card.0 {
                        self.exp_taps = self.exp_taps.saturating_add(1);
                        self.buzz();
                        if self.exp_taps >= 5 {
                            self.exp_taps = 0;
                            self.show_experimental();
                        }
                        return;
                    } else if h == v.haptics_btn.0 {
                        self.model.settings.haptics = !self.model.settings.haptics;
                        self.save();
                        self.show_settings();
                        return;
                    } else if h == v.theme_btn.0 {
                        self.model.settings.light_mode = !self.model.settings.light_mode;
                    } else if let Some(i) = v.accents.iter().position(|o| o.0 == h) {
                        self.model.settings.accent_color = NoteColor::ALL[i];
                    } else if h == v.color_btn.0 {
                        let cur = self.model.settings.default_color as usize;
                        self.model.settings.default_color = NoteColor::ALL[(cur + 1) % NoteColor::ALL.len()];
                    } else if h == v.text_size_btn.0 {
                        self.model.settings.large_text = !self.model.settings.large_text;
                    } else if h == v.sort_btn.0 {
                        self.model.settings.sort_order = self.model.settings.sort_order.next();
                    } else if h == v.auto_caps_btn.0 {
                        self.model.settings.auto_caps = !self.model.settings.auto_caps;
                    } else if h == v.screen_on_btn.0 {
                        self.model.settings.keep_screen_on = !self.model.settings.keep_screen_on;
                    } else if h == v.time_fmt_btn.0 {
                        self.model.settings.time_12h = !self.model.settings.time_12h;
                    } else if h == v.confirm_del_btn.0 {
                        self.model.settings.confirm_delete = !self.model.settings.confirm_delete;
                    } else if h == v.previews_btn.0 {
                        self.model.settings.show_previews = !self.model.settings.show_previews;
                    } else {
                        changed = false;
                    }
                    if changed {
                        self.buzz_save();
                        self.show_settings();
                    }
                }
                View::Experimental(v) => {
                    let mut changed = true;
                    if h == v.back_btn.0 {
                        self.show_settings();
                        return;
                    } else if h == v.manage_labels_btn.0 {
                        self.show_labels();
                        return;
                    } else if h == v.search_btn.0 {
                        self.model.settings.exp_search = !self.model.settings.exp_search;
                        if !self.model.settings.exp_search {
                            self.search_query = StrBuf::new();
                        }
                    } else if h == v.labels_btn.0 {
                        self.model.settings.exp_labels = !self.model.settings.exp_labels;
                        if !self.model.settings.exp_labels {
                            self.label_filter = 0;
                        }
                    } else if h == v.archive_btn.0 {
                        self.model.settings.exp_archive = !self.model.settings.exp_archive;
                        if !self.model.settings.exp_archive && self.filter == Filter::Archived {
                            self.filter = Filter::All;
                        }
                    } else if h == v.timestamps_btn.0 {
                        self.model.settings.exp_timestamps = !self.model.settings.exp_timestamps;
                    } else if h == v.duplicate_btn.0 {
                        self.model.settings.exp_duplicate = !self.model.settings.exp_duplicate;
                    } else if h == v.check_reset_btn.0 {
                        self.model.settings.exp_check_reset = !self.model.settings.exp_check_reset;
                    } else if h == v.word_count_btn.0 {
                        self.model.settings.exp_word_count = !self.model.settings.exp_word_count;
                    } else {
                        changed = false;
                    }
                    if changed {
                        self.buzz_save();
                        self.show_experimental();
                    }
                }
                View::Labels(v) => {
                    if h == v.back_btn.0 {
                        self.show_experimental();
                    } else if h == v.new_label_btn.0 {
                        self.draft.clear();
                        let accent = self.model.settings.palette().accent;
                        self.show_keyboard(EditTarget::NewLabel, EditMode::NewLabel, accent);
                    } else if h == v.reset_btn.0 {
                        self.model.init_default_labels();
                        self.label_filter = 0;
                        self.buzz();
                        self.save();
                        self.show_labels();
                    } else if let Some(i) = v.remove_btns[..v.count].iter().position(|o| o.0 == h) {
                        if self.model.remove_label(i) {
                            if (self.label_filter as usize) > self.model.label_count {
                                self.label_filter = 0;
                            }
                            self.buzz();
                            self.save();
                            self.show_labels();
                        }
                    }
                }
                View::Note(v) => {
                    if h == v.edit_btn.0 || (v.title_btn != ROOT && h == v.title_btn.0) {
                        self.start_edit_note(v.note_id);
                    } else if h == v.color_btn.0 {
                        self.show_color(v.note_id);
                    } else if h == v.pin_btn.0 {
                        if self.model.toggle_pin(v.note_id).is_some() {
                            self.buzz();
                            self.save();
                            self.show_note(v.note_id);
                        }
                    } else if h == v.convert_btn.0 {
                        if self.model.toggle_kind(v.note_id) {
                            self.buzz();
                            self.save();
                            self.show_note(v.note_id);
                        }
                    } else if v.label_btn != ROOT && h == v.label_btn.0 {
                        if self.model.cycle_label(v.note_id).is_some() {
                            self.buzz();
                            self.save();
                            self.show_note(v.note_id);
                        }
                    } else if v.archive_btn != ROOT && h == v.archive_btn.0 {
                        if self.model.toggle_archive(v.note_id).is_some() {
                            self.buzz();
                            self.save();
                            self.leave_note_view();
                        }
                    } else if v.duplicate_btn != ROOT && h == v.duplicate_btn.0 {
                        let ts = self.now_packed();
                        if let Some(idx) = self.model.duplicate_note(v.note_id, ts) {
                            let new_id = self.model.notes[idx].id;
                            self.buzz();
                            self.save();
                            self.show_note(new_id);
                        }
                    } else if v.check_reset_btn != ROOT && h == v.check_reset_btn.0 {
                        if let Some(idx) = self.model.find(v.note_id) {
                            let (done, total) = self.model.notes[idx].checklist_progress();
                            let target_done = done < total;
                            if self.model.notes[idx].set_all_items_done(target_done) {
                                let ts = self.now_packed();
                                self.model.set_note_timestamp(v.note_id, ts);
                                self.buzz();
                                self.save();
                                self.show_note(v.note_id);
                            }
                        }
                    } else if v.save_tmpl_btn != ROOT && h == v.save_tmpl_btn.0 {
                        if self.model.save_note_as_template(v.note_id) {
                            self.buzz();
                            self.save();
                        }
                    } else if h == v.back_btn.0 {
                        self.leave_note_view();
                    } else if h == v.delete_btn.0 {
                        if self.model.settings.confirm_delete {
                            self.show_confirm_delete(v.note_id);
                        } else {
                            if self.model.delete_note(v.note_id) {
                                self.buzz();
                                self.save();
                            }
                            self.leave_note_view();
                        }
                    } else if v.add_item_btn != ROOT && h == v.add_item_btn.0 {
                        self.start_add_item(v.note_id);
                    } else if v.clear_done_btn != ROOT && h == v.clear_done_btn.0 {
                        if let Some(idx) = self.model.find(v.note_id) {
                            if self.model.notes[idx].clear_done_items() > 0 {
                                self.buzz();
                                self.save();
                                self.show_note(v.note_id);
                            }
                        }
                    } else if let Some(k) = v.item_dels[..v.item_count].iter().position(|o| o.0 == h)
                    {
                        if let Some(idx) = self.model.find(v.note_id) {
                            if self.model.notes[idx].remove_item(k) {
                                self.buzz();
                                self.save();
                                self.show_note(v.note_id);
                            }
                        }
                    } else if let Some(k) = v.item_rows[..v.item_count].iter().position(|o| o.0 == h)
                    {
                        if let Some(idx) = self.model.find(v.note_id) {
                            let had_done = self.model.notes[idx].checklist_progress().0 > 0;
                            if self.model.notes[idx].toggle_item(k).is_some() {
                                let has_done = self.model.notes[idx].checklist_progress().0 > 0;
                                self.buzz();
                                self.save();
                                if had_done != has_done {
                                    self.show_note(v.note_id);
                                } else {
                                    let note = self.model.notes[idx];
                                    let pal = self.model.settings.palette();
                                    let _ = screen::refresh_check_item(&mut self.b, &v, &note, k, pal);
                                    let _ = self.b.submit(&self.lv);
                                }
                            }
                        }
                    }
                }
                View::Color(v) => {
                    if h == v.cancel_btn.0 {
                        self.show_note(v.note_id);
                    } else if let Some(i) = v.swatches.iter().position(|o| o.0 == h) {
                        if self.model.set_color(v.note_id, NoteColor::ALL[i]) {
                            self.buzz();
                            self.save();
                        }
                        self.show_note(v.note_id);
                    }
                }
                View::Confirm(v) => {
                    if h == v.cancel_btn.0 {
                        match v.action {
                            ConfirmAction::DeleteNote(id) => self.show_note(id),
                            ConfirmAction::ClearAllNotes | ConfirmAction::ResetTemplates => {
                                self.show_settings()
                            }
                        }
                    } else if h == v.confirm_btn.0 {
                        match v.action {
                            ConfirmAction::DeleteNote(id) => {
                                if self.model.delete_note(id) {
                                    self.buzz();
                                    self.save();
                                }
                                self.leave_note_view();
                            }
                            ConfirmAction::ClearAllNotes => {
                                self.model.clear_all_notes();
                                self.buzz();
                                self.save();
                                self.show_settings();
                            }
                            ConfirmAction::ResetTemplates => {
                                self.model.init_default_templates();
                                self.buzz();
                                self.save();
                                self.show_settings();
                            }
                        }
                    }
                }
                View::Keyboard { view, target, mut mode, mut shift, mut symbols } => {
                    if view.cancel_btn != ROOT && h == view.cancel_btn.0 {
                        self.cancel_keyboard(target);
                        return;
                    }
                    if view.tab_title != ROOT && h == view.tab_title.0 {
                        if mode != EditMode::TextNote(EditField::Title) {
                            mode = EditMode::TextNote(EditField::Title);
                            let _ = screen::update_tabs(&mut self.b, &view, EditField::Title);
                            let text = self.draft.active_str(mode);
                            let _ = screen::update_preview(&mut self.b, &view, mode, text);
                            if self.model.settings.auto_caps && !symbols {
                                let want_shift = text.is_empty();
                                if want_shift != shift {
                                    shift = want_shift;
                                    let lv = self.lv;
                                    let mut flush = |b: &mut Batch| b.submit(&lv);
                                    let _ = screen::update_key_labels(&mut self.b, &mut flush, &view, shift, symbols);
                                }
                            }
                            let _ = self.b.submit(&self.lv);
                            self.view = View::Keyboard { view, target, mode, shift, symbols };
                        }
                        return;
                    }
                    if view.tab_body != ROOT && h == view.tab_body.0 {
                        if mode != EditMode::TextNote(EditField::Body) {
                            mode = EditMode::TextNote(EditField::Body);
                            let _ = screen::update_tabs(&mut self.b, &view, EditField::Body);
                            let text = self.draft.active_str(mode);
                            let _ = screen::update_preview(&mut self.b, &view, mode, text);
                            if self.model.settings.auto_caps && !symbols {
                                let want_shift = text.is_empty();
                                if want_shift != shift {
                                    shift = want_shift;
                                    let lv = self.lv;
                                    let mut flush = |b: &mut Batch| b.submit(&lv);
                                    let _ = screen::update_key_labels(&mut self.b, &mut flush, &view, shift, symbols);
                                }
                            }
                            let _ = self.b.submit(&self.lv);
                            self.view = View::Keyboard { view, target, mode, shift, symbols };
                        }
                        return;
                    }

                    let Some(idx) = view.keys.iter().position(|o| o.0 == h) else { return };
                    let Some(action) = screen::key_action(idx, shift, symbols) else { return };
                    match action {
                        KeyAction::Char(ch) => {
                            if self.draft.push_byte(mode, ch) {
                                let text = self.draft.active_str(mode);
                                let _ = screen::update_preview(&mut self.b, &view, mode, text);
                                if self.model.settings.auto_caps && shift && !symbols {
                                    shift = false;
                                    let lv = self.lv;
                                    let mut flush = |b: &mut Batch| b.submit(&lv);
                                    let _ = screen::update_key_labels(&mut self.b, &mut flush, &view, shift, symbols);
                                    self.view = View::Keyboard { view, target, mode, shift, symbols };
                                }
                                let _ = self.b.submit(&self.lv);
                            }
                        }
                        KeyAction::Space => {
                            if self.draft.push_byte(mode, b' ') {
                                let text = self.draft.active_str(mode);
                                let _ = screen::update_preview(&mut self.b, &view, mode, text);
                                let _ = self.b.submit(&self.lv);
                            }
                        }
                        KeyAction::Backspace => {
                            if self.draft.pop_char(mode) {
                                let text = self.draft.active_str(mode);
                                let _ = screen::update_preview(&mut self.b, &view, mode, text);
                                let _ = self.b.submit(&self.lv);
                            }
                        }
                        KeyAction::ToggleShift => {
                            shift = !shift;
                            let lv = self.lv;
                            let mut flush = |b: &mut Batch| b.submit(&lv);
                            let _ =
                                screen::update_key_labels(&mut self.b, &mut flush, &view, shift, symbols);
                            let _ = self.b.submit(&lv);
                            self.view = View::Keyboard { view, target, mode, shift, symbols };
                        }
                        KeyAction::ToggleSymbols => {
                            symbols = !symbols;
                            let lv = self.lv;
                            let mut flush = |b: &mut Batch| b.submit(&lv);
                            let _ =
                                screen::update_key_labels(&mut self.b, &mut flush, &view, shift, symbols);
                            let _ = self.b.submit(&lv);
                            self.view = View::Keyboard { view, target, mode, shift, symbols };
                        }
                        KeyAction::Save => {
                            self.commit_keyboard(target);
                        }
                    }
                }
            }
        }

        /// Handles back button / right swipe. Returns `true` when a menu app should exit.
        /// Never returns `true` when running as a watch-face page (`on_page == true`).
        fn handle_back(&mut self) -> bool {
            let now = self.api.now();
            if now.wrapping_sub(self.last_back) < BACK_GAP_MS {
                return false;
            }
            self.last_back = now;
            match self.view {
                View::Page(_) => false,
                View::Home(_) => {
                    if self.on_page {
                        self.show_page();
                        false
                    } else {
                        true
                    }
                }
                View::Templates(_) | View::Settings(_) => {
                    self.show_home();
                    false
                }
                View::Experimental(_) => {
                    self.show_settings();
                    false
                }
                View::Labels(_) => {
                    self.show_experimental();
                    false
                }
                View::Note(_) => {
                    self.leave_note_view();
                    false
                }
                View::Color(v) => {
                    self.show_note(v.note_id);
                    false
                }
                View::Confirm(v) => {
                    match v.action {
                        ConfirmAction::DeleteNote(id) => self.show_note(id),
                        ConfirmAction::ClearAllNotes | ConfirmAction::ResetTemplates => {
                            self.show_settings()
                        }
                    }
                    false
                }
                View::Keyboard { target, .. } => {
                    self.cancel_keyboard(target);
                    false
                }
            }
        }
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if screen::fonts(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        if screen::theme(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 2;
        }

        let on_page = api.on_page();
        let model = unsafe { &mut *core::ptr::addr_of_mut!(MODEL) };
        model.init_default_templates();
        model.init_default_labels();
        let draft = unsafe { &mut *core::ptr::addr_of_mut!(DRAFT) };
        let mut app = App {
            api,
            lv,
            b,
            model,
            draft,
            view: View::Home(HomeView::empty()),
            on_page,
            return_to_page: on_page,
            filter: Filter::All,
            label_filter: 0,
            search_query: StrBuf::new(),
            exp_taps: 0,
            screen_awake: false,
            last_widget: None,
            buzz_off: None,
            last_back: api.now().wrapping_sub(BACK_GAP_MS),
        };

        if !app.reload_from_flash() {
            app.model.seed_demo();
            app.save();
        } else {
            app.update_widget();
        }

        if !on_page {
            api.own_back(true);
            app.show_home();
        } else {
            app.show_page();
        }

        let mut paused = false;
        loop {
            let now = api.now();
            let wait = if paused {
                u32::MAX
            } else {
                app.buzz_off
                    .map_or(u32::MAX, |t| (t.wrapping_sub(now) as i32).max(0) as u32)
            };
            let e = api.event(wait);
            if let Some(t) = app.buzz_off {
                if (api.now().wrapping_sub(t) as i32) >= 0 {
                    app.stop_buzz();
                }
            }
            let Some(e) = e else { continue };
            match e.kind {
                BUTTON => {
                    if !app.on_page && (paused || app.handle_back()) {
                        break;
                    }
                }
                PAUSE => {
                    app.stop_buzz();
                    app.set_screen_awake(false);
                    paused = true;
                }
                RESUME => {
                    paused = false;
                    if app.on_page {
                        let _ = app.reload_from_flash();
                        app.show_page();
                    }
                }
                LV if e.y == CLICKED && !paused => {
                    app.handle_tap(e.x as u16);
                }
                LV if e.y == LONG_PRESSED && !paused => {
                    app.handle_long_press(e.x as u16);
                }
                _ => {}
            }
        }
        app.stop_buzz();
        app.set_screen_awake(false);
        0
    }
}
