mod view;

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
    time::Duration,
};

pub fn run(demo: bool) -> anyhow::Result<()> {
    let paths = Paths::new()?;
    let lock = if demo { None } else { Some(paths.lock()?) };
    let store = Store::open((!demo).then(|| paths.data.join("chats.sqlite3")).as_deref())?;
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
        if let Err(e) = cx.open_window(options, move |window, cx| {
            Theme::change(theme_mode(appearance.theme), Some(window), cx);
            let app =
                cx.new(|cx| Client::new(demo, paths, lock, store, appearance, warning, window, cx));
            cx.new(|cx| Root::new(app, window, cx))
        }) {
            eprintln!("Could not open Signal GPUI: {e}");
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
    store: Store,
    account: Option<Account>,
    session: Option<rpc::Session>,
    connection_task: Option<Task<()>>,
    pending: HashMap<u64, (Request, Task<()>)>,
    next_id: u64,
    link: Link,
    qr: Option<QrCode>,
    notice: Option<String>,
    page: Page,
    search: Entity<InputState>,
    compose: Entity<InputState>,
    recipient: Entity<InputState>,
    accent: Entity<InputState>,
    scroll: ScrollHandle,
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
        cx.subscribe_in(&compose, window, |this, _, ev, w, cx| {
            if let InputEvent::PressEnter { secondary: false } = ev {
                this.send(w, cx);
            }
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
            store,
            account: None,
            session: None,
            connection_task: None,
            pending: HashMap::new(),
            next_id: 0,
            link: Link::Connecting,
            qr: None,
            notice,
            page: Page::Chats,
            search,
            compose,
            recipient,
            accent,
            scroll: ScrollHandle::new(),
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
        self.connection_task = None;
        self.session = None;
        self.pending.clear();
        self.sending = false;
        self.qr = None;
        self.notice = None;
        self.link = Link::Connecting;
        self.groups.clear();
        let binary = std::env::var_os("SIGNAL_CLI").unwrap_or_else(|| OsString::from("signal-cli"));
        let (session, rx) = match rpc::Session::start(&binary, &self.paths.data.join("signal-cli"))
        {
            Ok(result) => result,
            Err(e) => {
                self.disconnected(&e.to_string());
                cx.notify();
                return;
            }
        };
        self.session = Some(session);
        self.connection_task = Some(spawn_events(w, cx, rx));
        self.call("listAccounts", json!({}), Request::Accounts, cx);
        cx.notify();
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
        self.session = None;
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

    fn accept_account(&mut self, account: Account, cx: &mut Context<Self>) {
        if self.account.as_ref().is_some_and(|a| a.key != account.key) {
            self.selected = None;
            self.contacts.clear();
            self.groups.clear();
            self.history.clear();
            self.ephemeral.clear();
            self.drafts.clear();
            self.unread.clear();
        }
        self.account = Some(account);
        self.link = Link::Linked;
        self.reload_threads();
        if !self.call("subscribeReceive", json!({}), Request::Subscribe, cx) {
            self.disconnected("Could not start receiving messages. Reconnect to try again.");
        }
        self.refresh_contacts(cx);
        self.refresh_groups(cx);
    }

    fn frame(&mut self, v: Value, w: &mut Window, cx: &mut Context<Self>) {
        if model::group_changed(&v, self.account.as_ref()) {
            self.refresh_groups(cx);
        }
        if let Some(delivery) = model::delivery(&v) {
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
            if self
                .store
                .change(&account.key, &delivery.peer, &delivery.change)
                .is_err()
            {
                self.notice = Some("Could not write the received message to local history.".into());
                cx.notify();
                return;
            }
            match &delivery.change {
                Change::Text(m) if !m.outgoing && (!selected || self.page != Page::Chats) => {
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
            if selected {
                let follow = self.scroll.offset().y + self.scroll.max_offset().height <= px(48.);
                self.reload_history(self.oldest.clone());
                if follow {
                    self.scroll.scroll_to_bottom();
                }
            }
            cx.notify();
            return;
        }
        let Some((request, _timer)) = v["id"].as_u64().and_then(|id| self.pending.remove(&id))
        else {
            return;
        };
        let result = &v["result"];
        if !v["error"].is_null() || v.get("result").is_none() {
            let problem = &v["error"]["message"];
            let identity = problem
                .as_str()
                .is_some_and(|s| s.to_lowercase().contains("untrusted"));
            match request {
                Request::StartLink | Request::FinishLink => {
                    self.link = Link::Unlinked; self.qr = None;
                    self.notice = Some("Linking was not completed. Generate a fresh QR code and try again.".into());
                }
                Request::Send { .. } => {
                    self.sending = false;
                    self.notice = Some(if identity { "Signal refused an untrusted identity. Verify it on your primary device before proceeding." } else { "Signal did not confirm the send. Check the recipient and your connection before retrying." }.into());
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
                    Some(a) => self.accept_account(a, cx),
                    None => self.disconnected("signal-cli returned an invalid account."),
                },
                _ => self.disconnected(
                    "Expected one account in the app’s dedicated signal-cli directory.",
                ),
            },
            Request::StartLink => {
                if let Some(uri) =
                    model::field(result, "deviceLinkUri").filter(|u| u.starts_with("sgnl://"))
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
                    self.accept_account(a, cx);
                } else {
                    self.connect(w, cx);
                }
            }
            Request::Subscribe => {}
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
                        self.notice = Some("Signal accepted the message, but sending failed for some group members. Check Signal before resending.".into());
                    }
                    self.record_outbound(peer, destination, Message::new(timestamp, true, text));
                } else {
                    self.notice = Some(
                        "Signal did not confirm the send. Check your phone before retrying.".into(),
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

    fn older(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(peer), Some(before)) =
            (&self.account, &self.selected, self.oldest.as_ref())
        else {
            return;
        };
        match self.store.history(&a.key, &peer.id, Some(before)) {
            Ok(page) => {
                self.more = page.len() == 80;
                if let Some(m) = page.first() {
                    self.reload_history(Some(m.cursor()));
                }
            }
            Err(_) => self.notice = Some("Could not read older messages.".into()),
        }
        cx.notify();
    }

    fn select(&mut self, peer: Peer, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = &self.selected {
            self.drafts.insert(
                previous.id.clone(),
                self.compose.read(cx).value().to_string(),
            );
        }
        let draft = self.drafts.get(&peer.id).cloned().unwrap_or_default();
        self.unread.remove(&peer.id);
        self.selected = Some(peer);
        self.page = Page::Chats;
        self.reload_history(None);
        self.scroll.scroll_to_bottom();
        self.compose.update(cx, |ed, cx| {
            ed.set_value(draft, w, cx);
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
        if self.sending || self.link != Link::Linked || self.page != Page::Chats {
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
            let _ = self.store.change(&a.key, &peer, &Change::Text(msg));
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

    fn record_outbound(&mut self, original: Peer, destination: Peer, m: Message) {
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
            self.reload_history(None);
            self.scroll.scroll_to_bottom();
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
            self.store.change(&account.key, &self.contacts[0], &Change::Text(m)).unwrap();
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
                .change(&account.key, &self.contacts[i + 1], &Change::Text(m))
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
                .change(&account.key, &group.peer, &Change::Text(m))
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

fn spawn_events(
    w: &Window,
    cx: &mut Context<Client>,
    rx: async_channel::Receiver<rpc::Event>,
) -> Task<()> {
    cx.spawn_in(w, async move |weak, cx| {
        while let Ok(event) = rx.recv().await {
            match event {
                rpc::Event::Frame(value) => {
                    let updated =
                        cx.update(|w, cx| weak.update(cx, |this, cx| this.frame(value, w, cx)));
                    if !matches!(updated, Ok(Ok(()))) {
                        break;
                    }
                }
                rpc::Event::Closed => {
                    let _ = weak.update(cx, |this, cx| {
                        if this.session.is_some() {
                            this.disconnected(
                                "signal-cli exited. Check its installation and reconnect.",
                            );
                            cx.notify();
                        }
                    });
                    break;
                }
            }
        }
    })
}
