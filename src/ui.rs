mod images;
mod lightbox;
mod view;

use self::images::{ImageKey, ImagePreviews};
use crate::{
    model::{self, Account, Change, Cursor, Group, Message, Peer},
    rpc,
    settings::{Appearance, Mode, Paths},
    store::Store,
};
use gpui::*;
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState},
};
use qrcode::QrCode;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs::File,
    future::{Future, poll_fn},
    task::Poll,
    time::Duration,
};

pub fn run(demo: bool, images: bool) -> anyhow::Result<()> {
    let paths = Paths::new()?;
    let lock = if demo {
        None
    } else {
        Some(paths.lock().map_err(|_| {
            anyhow::anyhow!("Could not lock local app data. Check its permissions and close any other running instance.")
        })?)
    };
    let store = Store::open((!demo).then(|| paths.data.join("chats.sqlite3")).as_deref())
        .map_err(|_| anyhow::anyhow!("Could not open local chat history."))?;
    let (appearance, warning) = match if demo {
        Ok(Appearance::default())
    } else {
        Appearance::load(&paths.settings)
    } {
        Ok(a) => (a, None),
        Err(_) => (
            Appearance::default(),
            Some("Could not read settings.toml. Using default appearance.".into()),
        ),
    };
    Application::new().with_assets(view::Icons).run(move |cx| {
        gpui_component::init(cx);
        lightbox::init(cx);
        let options = WindowOptions {
            app_id: Some("signal-gpui".into()),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1120.), px(760.)),
                cx,
            ))),
            window_min_size: Some(size(px(740.), px(530.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Signal GPUI".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if cx
            .open_window(options, move |window, cx| {
                Theme::change(theme_mode(appearance.theme), Some(window), cx);
                let app = cx.new(|cx| {
                    Client::new(
                        demo, images, paths, lock, store, appearance, warning, window, cx,
                    )
                });
                cx.new(|cx| Root::new(app, window, cx))
            })
            .is_err()
        {
            eprintln!("Could not open Signal GPUI.");
            cx.quit();
        }
        cx.activate(true);
    });
    Ok(())
}

fn theme_mode(mode: Mode) -> ThemeMode {
    match mode {
        Mode::Dark => ThemeMode::Dark,
        Mode::Light => ThemeMode::Light,
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Link {
    Connecting,
    Subscribing,
    Unlinked,
    Waiting,
    Linked,
    Offline,
}
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Chats,
    New,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChatLayout {
    Wide,
    Compact,
    Single,
}

impl ChatLayout {
    fn for_width(width: Pixels) -> Self {
        if width >= px(960.) {
            Self::Wide
        } else if width >= px(820.) {
            Self::Compact
        } else {
            Self::Single
        }
    }

    fn list_in_content(self, pane: ChatPane, has_selection: bool) -> bool {
        self == Self::Single && (pane == ChatPane::List || !has_selection)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChatPane {
    List,
    Conversation,
}

#[derive(Clone)]
enum TranscriptPosition {
    Top,
    Bottom,
    /// The pagination row is the top child; the pixel offset is where that
    /// row starts relative to the viewport top.
    Older(Pixels),
    Message(Cursor, Pixels),
}

/// Maps the scroll handle's top child to a loaded message. Child zero is the
/// pagination row whenever another page is available.
fn top_message_index(child: usize, more: bool) -> Option<usize> {
    child.checked_sub(usize::from(more))
}

fn transcript_anchor_index(history: &[Message], cursor: &Cursor) -> Option<usize> {
    let key = |m: &Message| (m.timestamp, m.outgoing);
    let index = history.partition_point(|m| {
        (key(m), m.sender.as_str()) < ((cursor.0, cursor.1), cursor.2.as_str())
    });
    // If the anchor was removed, prefer the next surviving message.
    Some(index.min(history.len().checked_sub(1)?))
}

fn anchor_ready(
    view: &WeakEntity<Client>,
    cx: &App,
    scroll: &ScrollHandle,
    peer: Option<&str>,
) -> bool {
    view.read_with(cx, |this, _| {
        this.selected.as_ref().map(|p| p.id.as_str()) == peer
            && scroll.children_count() == this.transcript_rows()
    })
    .unwrap_or(false)
}

fn nudge_anchor(scroll: &ScrollHandle, child: usize, intra: Pixels) {
    if let Some(row) = scroll.bounds_for_item(child) {
        let top = scroll.bounds().top();
        scroll.set_offset(point(scroll.offset().x, top + intra - row.top()));
    }
}

enum Request {
    Accounts,
    StartLink,
    FinishLink,
    Subscribe,
    Contacts,
    Groups,
    Send { peer: Peer, text: String },
}

struct Client {
    _lock: Option<File>,
    paths: Paths,
    appearance: Appearance,
    demo: bool,
    images: ImagePreviews,
    image_purge_running: bool,
    store: Store,
    account: Option<Account>,
    session: Option<rpc::Session>,
    stopping: Option<async_channel::Receiver<()>>,
    connection_generation: u64,
    receive: rpc::Receive,
    connection_task: Option<Task<()>>,
    pending: HashMap<u64, (Request, Task<()>)>,
    next_id: u64,
    link: Link,
    qr: Option<QrCode>,
    notice: Option<String>,
    page: Page,
    chat_pane: ChatPane,
    search: Entity<InputState>,
    compose: Entity<InputState>,
    recipient: Entity<InputState>,
    accent: Entity<InputState>,
    scroll: ScrollHandle,
    chat_list_scroll: ScrollHandle,
    transcript_viewport: Option<Size<Pixels>>,
    hidden_transcript_position: Option<TranscriptPosition>,
    contacts: Vec<Peer>,
    groups: Vec<Group>,
    threads: Vec<(Peer, Message)>,
    unread: HashSet<String>,
    selected: Option<Peer>,
    history: Vec<Message>,
    oldest: Option<Cursor>,
    more: bool,
    ephemeral: HashMap<String, Vec<Message>>,
    drafts: HashMap<String, String>,
    sending: bool,
}

impl Client {
    #[allow(clippy::too_many_arguments)]
    fn new(
        demo: bool,
        images: bool,
        paths: Paths,
        lock: Option<File>,
        store: Store,
        appearance: Appearance,
        notice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search chats"));
        let compose = cx.new(|cx| InputState::new(window, cx).placeholder("Write a message…"));
        let recipient =
            cx.new(|cx| InputState::new(window, cx).placeholder("+1 202 555 0177 or username.01"));
        let accent = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(appearance.accent.clone())
                .placeholder("#84aaff")
        });
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        cx.observe(&compose, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&compose, window, |this, _, ev, w, cx| match ev {
            InputEvent::PressEnter { secondary: false } => this.send(w, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
            _ => {}
        })
        .detach();
        cx.subscribe_in(&recipient, window, |this, _, ev, w, cx| {
            if let InputEvent::PressEnter { secondary: false } = ev {
                this.open_address(w, cx);
            }
        })
        .detach();
        cx.subscribe_in(&accent, window, |this, _, ev, _, cx| {
            if let InputEvent::PressEnter { secondary: false } = ev {
                this.apply_accent(cx);
            }
        })
        .detach();
        let mut this = Self {
            _lock: lock,
            paths,
            appearance,
            demo,
            images: ImagePreviews::new(images),
            image_purge_running: false,
            store,
            account: None,
            session: None,
            stopping: None,
            connection_generation: 0,
            receive: rpc::Receive::Inactive,
            connection_task: None,
            pending: HashMap::new(),
            next_id: 0,
            link: Link::Connecting,
            qr: None,
            notice,
            page: Page::Chats,
            chat_pane: ChatPane::List,
            search,
            compose,
            recipient,
            accent,
            scroll: ScrollHandle::new(),
            chat_list_scroll: ScrollHandle::new(),
            transcript_viewport: None,
            hidden_transcript_position: None,
            contacts: vec![],
            groups: vec![],
            threads: vec![],
            unread: HashSet::new(),
            selected: None,
            history: vec![],
            oldest: None,
            more: false,
            ephemeral: HashMap::new(),
            drafts: HashMap::new(),
            sending: false,
        };
        if demo {
            this.seed(window, cx);
        } else {
            let settings_warning = this.notice.take();
            this.connect(window, cx);
            if this.notice.is_none() {
                this.notice = settings_warning;
            }
        }
        this
    }

    fn connect(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.connection_generation += 1;
        self.connection_task = None;
        self.stop_session();
        self.pending.clear();
        self.sending = false;
        self.qr = None;
        self.notice = None;
        self.link = Link::Connecting;
        self.groups.clear();
        if let Some(stopped) = self.stopping.clone() {
            let timer = cx.background_executor().timer(Duration::from_secs(2));
            self.connection_task = Some(cx.spawn_in(w, async move |weak, cx| {
                let mut timer = std::pin::pin!(timer);
                let mut stopped = std::pin::pin!(stopped.recv());
                let clean = poll_fn(|cx| {
                    if let Poll::Ready(result) = stopped.as_mut().poll(cx) {
                        Poll::Ready(result.is_ok())
                    } else if timer.as_mut().poll(cx).is_ready() {
                        Poll::Ready(false)
                    } else {
                        Poll::Pending
                    }
                })
                .await;
                let _ = cx.update(|w, cx| {
                    weak.update(cx, |this, cx| {
                        if clean {
                            this.stopping = None;
                            this.start_session(w, cx);
                        } else {
                            this.disconnected("The previous signal-cli process has not stopped. Reconnect to check again.");
                            cx.notify();
                        }
                    })
                });
            }));
            cx.notify();
        } else {
            self.start_session(w, cx);
        }
    }

    fn start_session(&mut self, w: &Window, cx: &mut Context<Self>) {
        let binary = std::env::var_os("SIGNAL_CLI").unwrap_or_else(|| OsString::from("signal-cli"));
        let (session, rx) = match rpc::Session::start(
            &binary,
            &self.paths.data.join("signal-cli"),
            self.images.enabled,
        ) {
            Ok(result) => result,
            Err(e) => {
                self.disconnected(&e.to_string());
                cx.notify();
                return;
            }
        };
        self.session = Some(session);
        self.connection_task = Some(spawn_events(w, cx, rx, self.connection_generation));
        if !self.call("listAccounts", json!({}), Request::Accounts, cx) {
            self.disconnected("Could not check for a linked account. Reconnect to try again.");
        }
        cx.notify();
    }

    fn stop_session(&mut self) {
        if let Some(mut session) = self.session.take() {
            self.stopping = Some(session.stop());
        }
        self.receive = rpc::Receive::Inactive;
    }

    fn disconnected(&mut self, reason: &str) {
        self.notice = Some(if self.sending {
            format!("{reason} The last send could not be confirmed; check Signal before retrying.")
        } else {
            reason.into()
        });
        self.sending = false;
        self.link = Link::Offline;
        self.qr = None;
        self.stop_session();
        self.pending.clear();
    }

    fn call(&mut self, method: &str, params: Value, req: Request, cx: &mut Context<Self>) -> bool {
        self.next_id += 1;
        let id = self.next_id;
        if !self
            .session
            .as_ref()
            .is_some_and(|s| s.call(id, method, params))
        {
            self.notice = Some("Could not queue the request. Reconnect and try again.".into());
            cx.notify();
            return false;
        }
        let seconds = match req {
            Request::FinishLink => 180,
            Request::Send { .. } => 60,
            _ => 30,
        };
        let timer = cx.background_executor().timer(Duration::from_secs(seconds));
        let task = cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| {
                if this.pending.remove(&id).is_some() {
                    this.disconnected(
                        "signal-cli did not reply in time. Reconnect to check the device state.",
                    );
                    cx.notify();
                }
            });
        });
        self.pending.insert(id, (req, task));
        true
    }

    fn begin_link(&mut self, cx: &mut Context<Self>) {
        if self.link != Link::Unlinked {
            return;
        }
        self.notice = None;
        if self.call("startLink", json!({}), Request::StartLink, cx) {
            self.link = Link::Waiting;
        }
        cx.notify();
    }

    fn refresh_contacts(&mut self, cx: &mut Context<Self>) {
        if let Some(a) = &self.account
            && self.link == Link::Linked
            && !self
                .pending
                .values()
                .any(|(r, _)| matches!(r, Request::Contacts))
        {
            self.call(
                "listContacts",
                json!({"account":a.address}),
                Request::Contacts,
                cx,
            );
        }
    }

    fn refresh_groups(&mut self, cx: &mut Context<Self>) {
        if !self.demo
            && let Some(a) = &self.account
            && self.link == Link::Linked
            && !self
                .pending
                .values()
                .any(|(r, _)| matches!(r, Request::Groups))
        {
            self.call(
                "listGroups",
                json!({"account": a.address}),
                Request::Groups,
                cx,
            );
        }
    }

    fn group_can_send(&self, peer: &Peer) -> bool {
        peer.group_id().is_none()
            || self
                .groups
                .iter()
                .any(|g| g.peer.id == peer.id && g.can_send)
    }

    fn chats_visible(&self) -> bool {
        self.page == Page::Chats
            && self.account.is_some()
            && !matches!(self.link, Link::Unlinked | Link::Waiting)
    }

    fn conversation_visible(&self, layout: ChatLayout) -> bool {
        self.chats_visible()
            && self.selected.is_some()
            && !layout.list_in_content(self.chat_pane, true)
    }

    fn transcript_near_bottom(&self) -> bool {
        self.scroll.offset().y + self.scroll.max_offset().height <= px(48.)
    }

    fn transcript_position(&self) -> Option<TranscriptPosition> {
        if self.transcript_near_bottom() {
            return Some(TranscriptPosition::Bottom);
        }
        if self.scroll.offset().y == px(0.) {
            return Some(TranscriptPosition::Top);
        }
        let (child, intra) = self.scroll.logical_scroll_top();
        if self.more && child == 0 {
            return Some(TranscriptPosition::Older(intra));
        }
        self.history
            .get(top_message_index(child, self.more)?)
            .map(|message| TranscriptPosition::Message(message.cursor(), intra))
    }

    fn transcript_rows(&self) -> usize {
        self.history.len()
            + usize::from(self.more)
            + usize::from(self.history.is_empty() && !self.more)
    }

    fn transcript_child(&self, position: &TranscriptPosition) -> Option<usize> {
        match position {
            TranscriptPosition::Older(_) => self.more.then_some(0),
            TranscriptPosition::Message(cursor, _) => {
                transcript_anchor_index(&self.history, cursor)
                    .map(|index| index + usize::from(self.more))
            }
            _ => None,
        }
    }

    fn apply_transcript_position(
        &self,
        position: TranscriptPosition,
        w: &Window,
        cx: &Context<Self>,
    ) {
        match position {
            TranscriptPosition::Top => self.scroll.set_offset(point(px(0.), px(0.))),
            TranscriptPosition::Bottom => self.scroll.scroll_to_bottom(),
            TranscriptPosition::Older(intra) => self.anchor_child(0, intra, w, cx),
            TranscriptPosition::Message(cursor, intra) => {
                if let Some(index) = transcript_anchor_index(&self.history, &cursor) {
                    self.anchor_child(index + usize::from(self.more), intra, w, cx);
                }
            }
        }
    }

    /// Puts the child's top at the viewport top, then keeps the part of the
    /// row that was already scrolled past. The pixel correction has to wait
    /// until the new row heights are laid out; one frame is enough when this
    /// runs during render, two when it follows an event that changed history.
    fn anchor_child(&self, child: usize, intra: Pixels, w: &Window, cx: &Context<Self>) {
        self.scroll.scroll_to_top_of_item(child);
        if intra == px(0.) {
            return;
        }
        let scroll = self.scroll.clone();
        let view = cx.weak_entity();
        let peer = self.selected.as_ref().map(|p| p.id.clone());
        w.on_next_frame(move |window, cx| {
            if anchor_ready(&view, cx, &scroll, peer.as_deref()) {
                nudge_anchor(&scroll, child, intra);
            } else {
                let scroll = scroll.clone();
                let view = view.clone();
                let peer = peer.clone();
                window.on_next_frame(move |_, cx| {
                    if anchor_ready(&view, cx, &scroll, peer.as_deref()) {
                        nudge_anchor(&scroll, child, intra);
                    }
                });
            }
        });
    }

    fn update_transcript_layout(
        &mut self,
        visible: bool,
        viewport: Size<Pixels>,
        w: &Window,
        cx: &Context<Self>,
    ) {
        if !visible {
            if self.transcript_viewport.take().is_some() {
                self.hidden_transcript_position = self.transcript_position();
            }
            return;
        }

        let previous = self.transcript_viewport.replace(viewport);
        if previous.is_none()
            && let Some(peer) = &self.selected
        {
            self.unread.remove(&peer.id);
        }
        let position = self.hidden_transcript_position.take().or_else(|| {
            let previous = previous?;
            if previous.width != viewport.width {
                self.transcript_position()
            } else if previous.height != viewport.height && self.transcript_near_bottom() {
                Some(TranscriptPosition::Bottom)
            } else {
                None
            }
        });
        if let Some(position) = position {
            self.apply_transcript_position(position, w, cx);
        }
    }

    fn show_chats(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Chats;
        let layout = ChatLayout::for_width(w.viewport_size().width);
        if self.chats_visible() && layout.list_in_content(self.chat_pane, self.selected.is_some()) {
            self.search.update(cx, |field, cx| field.focus(w, cx));
        }
        cx.notify();
    }

    fn show_chat_list(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.chat_pane = ChatPane::List;
        self.show_chats(w, cx);
    }

    fn accept_account(&mut self, account: Account, w: &mut Window, cx: &mut Context<Self>) {
        if self.account.as_ref().is_some_and(|a| a.key != account.key) {
            self.images.clear(w);
            self.selected = None;
            self.chat_pane = ChatPane::List;
            self.transcript_viewport = None;
            self.hidden_transcript_position = None;
            self.contacts.clear();
            self.groups.clear();
            self.history.clear();
            self.ephemeral.clear();
            self.drafts.clear();
            self.unread.clear();
        }
        self.account = Some(account);
        self.link = Link::Subscribing;
        self.receive = rpc::Receive::Starting(Vec::new());
        self.reload_threads();
        if !self.call("subscribeReceive", json!({}), Request::Subscribe, cx) {
            self.disconnected("Could not start receiving messages. Reconnect to try again.");
        }
    }

    fn pump_image_purge(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.images.enabled || self.image_purge_running {
            return;
        }
        let Some(account) = self.account.as_ref().map(|account| account.key.clone()) else {
            return;
        };
        let Ok(handles) = self.store.pending_image_purge(&account) else {
            return;
        };
        if handles.is_empty() {
            return;
        }
        self.image_purge_running = true;
        let path = self.paths.data.clone();
        let worker_account = account.clone();
        let worker = cx.background_executor().spawn(async move {
            handles
                .into_iter()
                .filter(|handle| crate::media::purge_image(&path, &worker_account, handle).is_ok())
                .collect::<Vec<_>>()
        });
        cx.spawn_in(w, async move |weak, cx| {
            let removed = worker.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.image_purge_running = false;
                if !removed.is_empty() && this.store.finish_image_purge(&account, &removed).is_ok()
                {
                    this.pump_image_purge(w, cx);
                }
            });
        })
        .detach();
    }

    fn apply_receive(&mut self, v: &Value, w: &mut Window, cx: &mut Context<Self>) {
        if model::group_changed(v, self.account.as_ref()) {
            self.refresh_groups(cx);
        }
        if let Some(delivery) = model::delivery(v) {
            let Some(account) = &self.account else {
                return;
            };
            if delivery
                .account
                .as_ref()
                .is_some_and(|id| id != &account.address && id != &account.key)
            {
                return;
            }
            let selected = self
                .selected
                .as_ref()
                .is_some_and(|p| p.id == delivery.peer.id);
            let viewing = selected
                && self.conversation_visible(ChatLayout::for_width(w.viewport_size().width));
            let written = match self.store.change_with_image(
                &account.key,
                &delivery.peer,
                &delivery.change,
                delivery.image.as_ref().filter(|_| self.images.enabled),
            ) {
                Ok(written) => written,
                Err(_) => {
                    self.notice =
                        Some("Could not write the received message to local history.".into());
                    cx.notify();
                    return;
                }
            };
            match &delivery.change {
                Change::Message(m) => {
                    if self.images.enabled
                        && let Some(image) = delivery.image
                        && (written
                            || self
                                .store
                                .has_image(&account.key, &delivery.peer.id, &m.cursor())
                                .unwrap_or(false))
                    {
                        let evicted = self.images.remember(
                            ImageKey::new(&delivery.peer.id, m.cursor()),
                            image,
                            w,
                        );
                        if let Some(key) = evicted {
                            self.invalidate_image(&key, w, cx);
                        }
                    }
                }
                Change::Delete {
                    timestamp,
                    outgoing,
                    sender,
                } => {
                    let key =
                        ImageKey::new(&delivery.peer.id, (*timestamp, *outgoing, sender.clone()));
                    self.images.forget(&key, w);
                    self.invalidate_image(&key, w, cx);
                }
            }
            self.pump_image_purge(w, cx);
            match &delivery.change {
                Change::Message(m) if written && !m.outgoing && !viewing => {
                    self.unread.insert(delivery.peer.id.clone());
                }
                Change::Delete {
                    timestamp,
                    outgoing: true,
                    ..
                } => {
                    if let Some(rows) = self.ephemeral.get_mut(&delivery.peer.id) {
                        rows.retain(|m| m.timestamp != *timestamp);
                    }
                }
                _ => {}
            }
            if delivery.peer.group_id().is_some()
                && !self.groups.iter().any(|g| g.peer.id == delivery.peer.id)
            {
                self.refresh_groups(cx);
            }
            self.reload_threads();
            if selected && written {
                let position = viewing.then(|| self.transcript_position()).flatten();
                let old_child = self.scroll.top_item();
                self.reload_history(self.oldest.clone());
                match position {
                    Some(TranscriptPosition::Bottom) => self.scroll.scroll_to_bottom(),
                    Some(position) => {
                        if let Some(child) = self.transcript_child(&position) {
                            let same = match &position {
                                TranscriptPosition::Message(cursor, _) => self
                                    .history
                                    .get(child.saturating_sub(usize::from(self.more)))
                                    .is_some_and(|message| message.cursor() == *cursor),
                                _ => true,
                            };
                            if child != old_child || !same {
                                self.apply_transcript_position(position, w, cx);
                            }
                        }
                    }
                    None => {}
                }
            }
            cx.notify();
        }
    }

    fn frame(&mut self, v: Value, w: &mut Window, cx: &mut Context<Self>) {
        if v["method"].as_str() == Some("receive") {
            if let Some(account) = &self.account {
                match self.receive.route(v, &account.address) {
                    Ok(Some(frame)) => self.apply_receive(&frame, w, cx),
                    Ok(None) => {}
                    Err(()) => {
                        self.disconnected("Too many receive events before signal-cli was ready. Reconnect to try again.");
                        cx.notify();
                    }
                }
            }
            return;
        }
        let Some((request, _timer)) = v["id"].as_u64().and_then(|id| self.pending.remove(&id))
        else {
            return;
        };
        let result = &v["result"];
        if !v["error"].is_null() || v.get("result").is_none() {
            match request {
                Request::StartLink | Request::FinishLink => {
                    self.link = Link::Unlinked; self.qr = None;
                    self.notice = Some("Linking was not completed. Generate a fresh QR code and try again.".into());
                }
                Request::Send { .. } => {
                    self.sending = false;
                    self.notice = Some(if model::untrusted_send_error(&v["error"]) { "Signal refused an untrusted identity. Verify it on your primary device before proceeding." } else { "Signal did not confirm the send. Check the recipient and your connection before retrying." }.into());
                }
                Request::Accounts | Request::Subscribe => self.disconnected("Could not connect to signal-cli. Check that a current version is installed and reconnect."),
                Request::Contacts => self.notice = Some("Could not refresh contacts. You can still open a chat by address.".into()),
                Request::Groups => self.notice = Some("Could not refresh groups. Try Refresh from New chat.".into()),
            }
            cx.notify();
            return;
        }
        match request {
            Request::Accounts => match result.as_array().map(Vec::as_slice) {
                Some([]) => {
                    self.link = Link::Unlinked;
                }
                Some([value]) => match Account::parse(value) {
                    Some(a) => self.accept_account(a, w, cx),
                    None => self.disconnected("signal-cli returned an invalid account."),
                },
                _ => self.disconnected(
                    "Expected one account in the app’s dedicated signal-cli directory.",
                ),
            },
            Request::StartLink => {
                if let Some(uri) = model::link_uri(result)
                    && let Ok(qr) = QrCode::new(uri)
                {
                    self.qr = Some(qr);
                    if !self.call(
                        "finishLink",
                        json!({"deviceLinkUri": uri, "deviceName":"Signal GPUI"}),
                        Request::FinishLink,
                        cx,
                    ) {
                        self.disconnected(
                            "Could not finish provisioning. Reconnect and try again.",
                        );
                    }
                } else {
                    self.qr = None;
                    self.link = Link::Unlinked;
                    self.notice = Some("Signal did not return a usable link code.".into());
                }
            }
            Request::FinishLink => {
                self.qr = None;
                self.notice = None;
                if let Some(a) = Account::parse(result) {
                    self.accept_account(a, w, cx);
                } else {
                    self.connect(w, cx);
                }
            }
            Request::Subscribe => {
                if let Some(early) = self.receive.acknowledge(result) {
                    self.link = Link::Linked;
                    self.pump_image_purge(w, cx);
                    for frame in early {
                        self.apply_receive(&frame, w, cx);
                    }
                    self.refresh_contacts(cx);
                    self.refresh_groups(cx);
                } else {
                    self.disconnected("signal-cli returned an invalid receive subscription.");
                }
            }
            Request::Contacts => {
                if let Some(values) = result.as_array() {
                    self.contacts = values.iter().filter_map(Peer::contact).collect();
                    self.contacts.sort_by_key(|p| p.name.to_lowercase());
                    if let Some(p) = &mut self.selected
                        && let Some(c) = self.contacts.iter().find(|c| c.id == p.id)
                    {
                        *p = c.clone();
                    }
                    self.reload_threads();
                }
            }
            Request::Groups => {
                if let Some((rows, account)) = result.as_array().zip(self.account.as_ref()) {
                    self.groups = rows
                        .iter()
                        .filter_map(|g| Group::parse(g, account))
                        .collect();
                    self.groups.sort_by_key(|g| g.peer.name.to_lowercase());
                    if let Some(peer) = &mut self.selected
                        && let Some(g) = self.groups.iter().find(|g| g.peer.id == peer.id)
                    {
                        *peer = g.peer.clone();
                    }
                    self.reload_threads();
                }
            }
            Request::Send { peer, text } => {
                self.sending = false;
                if let Some(timestamp) = model::send_timestamp(result) {
                    let destination = model::send_peer(result, &peer);
                    if self
                        .drafts
                        .get(&peer.id)
                        .is_some_and(|draft| draft.trim() == text)
                    {
                        self.drafts.remove(&peer.id);
                    }
                    if self.selected.as_ref().is_some_and(|p| p.id == peer.id) {
                        let draft = self.compose.read(cx).value();
                        if draft.trim() == text {
                            self.compose.update(cx, |ed, cx| ed.set_value("", w, cx));
                        } else if destination.id != peer.id {
                            self.drafts
                                .insert(destination.id.clone(), draft.to_string());
                        }
                    }
                    if peer.group_id().is_some() && model::partial_send(result) {
                        self.notice = Some(if model::send_identity_failure(result) {
                            "Signal accepted the message for some group members but rejected an untrusted identity. Verify it on your primary device before proceeding."
                        } else {
                            "Signal accepted the message, but sending failed for some group members. Check Signal before resending."
                        }.into());
                    }
                    self.record_outbound(
                        peer,
                        destination,
                        Message::new(timestamp, true, text),
                        ChatLayout::for_width(w.viewport_size().width),
                    );
                } else {
                    self.notice = Some(
                        if model::send_identity_failure(result) {
                            "Signal refused an untrusted identity. Verify it on your primary device before proceeding."
                        } else {
                            "Signal did not confirm the send. Check your phone before retrying."
                        }.into(),
                    );
                }
            }
        }
        cx.notify();
    }

    fn reload_threads(&mut self) {
        let Some(a) = &self.account else {
            return;
        };
        let Ok(mut threads) = self.store.threads(&a.key) else {
            self.notice = Some("Could not read local chats.".into());
            return;
        };
        for (id, messages) in &self.ephemeral {
            let Some(last) = messages.last() else {
                continue;
            };
            if let Some((_, previous)) = threads.iter_mut().find(|(p, _)| p.id == *id) {
                if previous.timestamp < last.timestamp {
                    *previous = last.clone();
                }
            } else {
                let peer = self
                    .contacts
                    .iter()
                    .chain(self.selected.iter())
                    .chain(self.threads.iter().map(|(p, _)| p))
                    .find(|p| p.id == *id)
                    .cloned()
                    .unwrap_or_else(|| Peer::new(id, None, None));
                threads.push((peer, last.clone()));
            }
        }
        for (p, _) in &mut threads {
            if let Some(known) = self
                .contacts
                .iter()
                .chain(self.groups.iter().map(|g| &g.peer))
                .find(|c| c.id == p.id)
            {
                *p = known.clone();
            }
        }
        threads.sort_by(|a, b| b.1.timestamp.cmp(&a.1.timestamp));
        self.threads = threads;
    }

    fn reload_history(&mut self, keep_from: Option<Cursor>) {
        let (Some(a), Some(peer)) = (&self.account, &self.selected) else {
            self.history.clear();
            return;
        };
        let Ok(mut history) = self.store.history(&a.key, &peer.id, None) else {
            self.notice = Some("Could not read this conversation.".into());
            return;
        };
        self.more = history.len() == 80;
        while let Some(before) = history.first().map(Message::cursor) {
            if !keep_from.as_ref().is_some_and(|old| old < &before) || !self.more {
                break;
            }
            let Ok(mut older) = self.store.history(&a.key, &peer.id, Some(&before)) else {
                break;
            };
            self.more = older.len() == 80;
            older.append(&mut history);
            history = older;
        }
        self.oldest = history.first().map(Message::cursor);
        if let Some(ephemeral) = self.ephemeral.get(&peer.id) {
            for m in ephemeral {
                if !history
                    .iter()
                    .any(|stored| stored.timestamp == m.timestamp && stored.outgoing)
                {
                    history.push(m.clone());
                }
            }
        }
        history.sort_by(|a, b| {
            (a.timestamp, a.outgoing, &a.sender).cmp(&(b.timestamp, b.outgoing, &b.sender))
        });
        self.history = history;
    }

    fn older(&mut self, w: &Window, cx: &mut Context<Self>) {
        let (Some(a), Some(peer), Some(before)) =
            (&self.account, &self.selected, self.oldest.as_ref())
        else {
            return;
        };
        // Keep the reader on the top message; if the pagination row itself is
        // visible, the click should reveal the page where that row was.
        let anchor = match self.transcript_position() {
            Some(TranscriptPosition::Message(cursor, intra)) => {
                TranscriptPosition::Message(cursor, intra)
            }
            _ => TranscriptPosition::Message(before.clone(), px(0.)),
        };
        match self.store.history(&a.key, &peer.id, Some(before)) {
            Ok(page) => {
                self.more = page.len() == 80;
                if let Some(m) = page.first() {
                    self.reload_history(Some(m.cursor()));
                    self.apply_transcript_position(anchor, w, cx);
                }
            }
            Err(_) => self.notice = Some("Could not read older messages.".into()),
        }
        cx.notify();
    }

    fn select(&mut self, peer: Peer, w: &mut Window, cx: &mut Context<Self>) {
        let same_conversation = self.selected.as_ref().is_some_and(|p| p.id == peer.id);
        if !same_conversation && let Some(previous) = &self.selected {
            self.drafts.insert(
                previous.id.clone(),
                self.compose.read(cx).value().to_string(),
            );
        }
        let draft =
            (!same_conversation).then(|| self.drafts.get(&peer.id).cloned().unwrap_or_default());
        self.unread.remove(&peer.id);
        self.selected = Some(peer);
        self.page = Page::Chats;
        self.chat_pane = ChatPane::Conversation;
        if !same_conversation {
            self.transcript_viewport = None;
            self.hidden_transcript_position = None;
            self.reload_history(None);
            self.restore_recent_images(w, cx);
            self.scroll.scroll_to_bottom();
        }
        self.compose.update(cx, |ed, cx| {
            if let Some(draft) = draft {
                ed.set_value(draft, w, cx);
            }
            ed.focus(w, cx);
        });
        cx.notify();
    }

    fn open_address(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut peer) = model::address(self.recipient.read(cx).value().as_ref()) {
            if let Some(known) = self
                .contacts
                .iter()
                .chain(self.threads.iter().map(|(p, _)| p))
                .find(|p| p.id == peer.id)
            // Resolve typed numbers through Signal, not cached UUIDs.
            {
                peer = known.clone();
            }
            self.notice = None;
            self.select(peer, w, cx);
        } else {
            self.notice = Some(
                "Enter an international phone number, Signal username, or account UUID.".into(),
            );
            cx.notify();
        }
    }

    fn send(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.sending
            || self.link != Link::Linked
            || !self.conversation_visible(ChatLayout::for_width(w.viewport_size().width))
        {
            return;
        }
        let (Some(a), Some(peer)) = (&self.account, self.selected.clone()) else {
            return;
        };
        if !self.group_can_send(&peer) {
            return;
        }
        let text = self.compose.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if text.len() > 4096 {
            self.notice = Some("This version supports messages up to 4,096 bytes.".into());
            cx.notify();
            return;
        }
        self.notice = None;
        if self.demo {
            let msg = Message::new(chrono::Utc::now().timestamp_millis(), true, text);
            let _ = self.store.change(&a.key, &peer, &Change::Message(msg));
            self.reload_threads();
            self.reload_history(None);
            self.scroll.scroll_to_bottom();
            self.compose.update(cx, |ed, cx| ed.set_value("", w, cx));
        } else {
            self.sending = self.call(
                "send",
                model::send_params(a, &peer, &text),
                Request::Send { peer, text },
                cx,
            );
        }
        cx.notify();
    }

    fn record_outbound(
        &mut self,
        original: Peer,
        destination: Peer,
        m: Message,
        layout: ChatLayout,
    ) {
        let id = destination.id.clone();
        // The send acknowledgement has no expiry timer. Don't write this copy to disk.
        let rows = self.ephemeral.entry(id.clone()).or_default();
        rows.push(m);
        rows.sort_by_key(|v| v.timestamp);
        if rows.len() > 100 {
            rows.remove(0);
        }
        if !self.threads.iter().any(|(p, _)| p.id == id) {
            self.threads
                .push((destination.clone(), rows.last().unwrap().clone()));
        }
        if self.selected.as_ref().is_some_and(|p| p.id == original.id) {
            self.selected = Some(destination);
            let visible = self.conversation_visible(layout);
            self.reload_history(if visible { None } else { self.oldest.clone() });
            if visible {
                self.scroll.scroll_to_bottom();
            }
        }
        self.reload_threads();
    }

    fn new_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::New;
        self.recipient.update(cx, |field, cx| {
            field.set_value("", w, cx);
            field.focus(w, cx);
        });
        self.refresh_contacts(cx);
        self.refresh_groups(cx);
        cx.notify();
    }

    fn save_appearance(&mut self, cx: &mut Context<Self>) {
        if !self.demo && self.appearance.save(&self.paths.settings).is_err() {
            self.notice = Some("Appearance changed, but settings could not be saved.".into());
        }
        cx.notify();
    }

    fn apply_accent(&mut self, cx: &mut Context<Self>) {
        let value = self.accent.read(cx).value().trim().to_owned();
        if value.len() != 7
            || !value.starts_with('#')
            || !value[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            self.notice = Some("Use a hexadecimal color in #RRGGBB format.".into());
            cx.notify();
            return;
        }
        self.notice = None;
        self.appearance.accent = value;
        self.save_appearance(cx);
    }

    fn seed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let account = Account {
            key: "demo".into(),
            address: "demo".into(),
        };
        let now = chrono::Utc::now().timestamp_millis();
        self.contacts = [
            "Maya Chen",
            "Elliot Park",
            "Nina Patel",
            "Theo Bennett",
            "Sofia Reyes",
            "Amir Saleh",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, n)| Peer::new(&format!("demo-{i}"), Some(n), None))
        .collect();
        for (i, (outgoing, minutes, text)) in [
            (false, 42, "Hey! I took a look at the new interface this morning."),
            (false, 41, "The quieter colors make such a difference. It feels much easier to focus."),
            (true, 34, "That's exactly what I was going for. I wanted the conversation to feel like the whole point."),
            (true, 34, "Did you get a chance to try the compact layout?"),
            (false, 28, "I did! I think I'm keeping the comfortable one for now."),
            (false, 27, "Let's ship it this week ✨"),
        ].into_iter().enumerate() {
            let m = Message::new(now - minutes * 60_000 + i as i64, outgoing, text.into());
            self.store.change(&account.key, &self.contacts[0], &Change::Message(m)).unwrap();
        }
        for (i, text) in [
            "That works for me. See you there!",
            "I sent over the notes from yesterday.",
            "You: Thanks for the heads-up!",
            "The photos turned out so well.",
            "Coffee next Tuesday?",
        ]
        .into_iter()
        .enumerate()
        {
            let m = Message::new(
                now - (62 + i as i64 * 240) * 60_000,
                i == 2,
                text.trim_start_matches("You: ").into(),
            );
            self.store
                .change(&account.key, &self.contacts[i + 1], &Change::Message(m))
                .unwrap();
        }
        let group = Group::parse(
            &json!({"id":"ZGVtbw==", "name":"Weekend Plans", "isMember":true}),
            &account,
        )
        .unwrap();
        for (i, (contact, text)) in [
            (0, "Anyone up for coffee on Saturday?"),
            (3, "I am! How about 10?"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut m = Message::new(now - (85 - i as i64) * 60_000, false, text.into());
            m.sender = self.contacts[contact].id.clone();
            m.sender_name = Some(self.contacts[contact].name.clone());
            self.store
                .change(&account.key, &group.peer, &Change::Message(m))
                .unwrap();
        }
        self.groups.push(group);
        self.unread.insert(self.contacts[1].id.clone());
        self.unread.insert(self.contacts[3].id.clone());
        self.link = Link::Linked;
        self.account = Some(account);
        self.reload_threads();
        self.select(self.contacts[0].clone(), w, cx);
    }
}

#[cfg(test)]
mod layout_tests {
    use super::{ChatLayout, ChatPane, Message, px, top_message_index, transcript_anchor_index};

    #[test]
    fn transcript_anchor_survives_insertions_and_deletions() {
        let message = |time| Message::new(time, false, String::new());
        let anchor = message(20).cursor();
        assert_eq!(
            transcript_anchor_index(
                &[message(10), message(15), message(20), message(30)],
                &anchor
            ),
            Some(2)
        );
        assert_eq!(
            transcript_anchor_index(&[message(20), message(30)], &anchor),
            Some(0)
        );
        assert_eq!(
            transcript_anchor_index(&[message(10), message(30)], &anchor),
            Some(1)
        );
        assert_eq!(transcript_anchor_index(&[message(10)], &anchor), Some(0));
        assert_eq!(transcript_anchor_index(&[], &anchor), None);
    }

    #[test]
    fn pagination_row_is_not_the_first_message() {
        assert_eq!(top_message_index(0, true), None);
        assert_eq!(top_message_index(1, true), Some(0));
        assert_eq!(top_message_index(2, true), Some(1));
        assert_eq!(top_message_index(0, false), Some(0));
        assert_eq!(top_message_index(7, false), Some(7));
    }

    #[test]
    fn logical_width_selects_the_layout_at_both_breakpoints() {
        for (width, expected) in [
            (740., ChatLayout::Single),
            (819.5, ChatLayout::Single),
            (820., ChatLayout::Compact),
            (959.5, ChatLayout::Compact),
            (960., ChatLayout::Wide),
            (1120., ChatLayout::Wide),
        ] {
            assert_eq!(ChatLayout::for_width(px(width)), expected, "width {width}");
        }
    }

    #[test]
    fn narrow_view_remembers_list_intent_and_handles_no_selection() {
        let list = ChatPane::List;
        let conversation = ChatPane::Conversation;
        assert!(ChatLayout::Single.list_in_content(list, true));
        assert!(ChatLayout::Single.list_in_content(conversation, false));
        assert!(!ChatLayout::Single.list_in_content(conversation, true));
        for layout in [ChatLayout::Wide, ChatLayout::Compact] {
            assert!(!layout.list_in_content(list, true));
            assert!(!layout.list_in_content(conversation, false));
        }
    }
}

fn spawn_events(
    w: &Window,
    cx: &mut Context<Client>,
    rx: async_channel::Receiver<rpc::Event>,
    generation: u64,
) -> Task<()> {
    cx.spawn_in(w, async move |weak, cx| {
        while let Ok(event) = rx.recv().await {
            let updated = cx.update(|w, cx| {
                weak.update(cx, |this, cx| {
                    let active = this.session.as_ref().map(|_| this.connection_generation);
                    match event.for_connection(generation, active) {
                        Some(rpc::Event::Frame(value)) => {
                            this.frame(value, w, cx);
                            this.session.is_some() && this.connection_generation == generation
                        }
                        Some(rpc::Event::ProtocolError) => {
                            this.disconnected("signal-cli returned malformed JSON-RPC output.");
                            cx.notify();
                            false
                        }
                        Some(rpc::Event::Closed) => {
                            let reason = if this.images.enabled && this.link == Link::Connecting {
                                "signal-cli exited during startup. Check that SIGNAL_CLI points to a compatible patched backend, or restart without experimental images."
                            } else {
                                "signal-cli exited. Check its installation and reconnect."
                            };
                            this.disconnected(reason);
                            cx.notify();
                            false
                        }
                        None => false,
                    }
                })
            });
            if !matches!(updated, Ok(Ok(true))) {
                break;
            }
        }
    })
}
