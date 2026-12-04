use super::*;
use gpui::prelude::*;
use gpui_component::input::Input;
use std::borrow::Cow;

pub(super) struct Icons;
impl AssetSource for Icons {
    fn load(&self, name: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let body = match name {
            "chat" => "<path d='M20 11.5a8 8 0 0 1-8 8H5l1.5-3.1A8 8 0 1 1 20 11.5Z'/>",
            "compose" => {
                "<path d='M12 20H5a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1h8m2.5 0 3.5 3.5M11 13l-.8 3.8L14 16l6.4-6.4a1.4 1.4 0 0 0 0-2L18.4 5.6a1.4 1.4 0 0 0-2 0Z'/>"
            }
            "settings" => {
                "<path d='M4 7h16M4 17h16'/><circle cx='9' cy='7' r='2.5' fill='white' stroke='none'/><circle cx='15' cy='17' r='2.5' fill='white' stroke='none'/>"
            }
            "search" => "<circle cx='10.5' cy='10.5' r='5.5'/><path d='m15 15 4 4'/>",
            "send" => "<path d='m20 4-5.5 16-3.2-7.3L4 9.5 20 4ZM11.3 12.7 20 4'/>",
            "lock" => {
                "<rect x='6' y='10' width='12' height='10' rx='2'/><path d='M9 10V7a3 3 0 0 1 6 0v3m-3 4v2'/>"
            }
            "link" => {
                "<path d='M10 14a4 4 0 0 0 5.6 0l4-4A4 4 0 0 0 14 4.4l-2 2m2 3.6a4 4 0 0 0-5.6 0l-4 4A4 4 0 0 0 10 19.6l2-2'/>"
            }
            "arrow" => "<path d='M5 12h14m-5-5 5 5-5 5'/>",
            "refresh" => "<path d='M20 10a8 8 0 1 0-2.4 7.6M20 4v6h-6'/>",
            "back" => "<path d='M19 12H5m5 5-5-5 5-5'/>",
            _ => return Ok(None),
        };
        Ok(Some(Cow::Owned(format!("<svg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24' fill='none' stroke='white' stroke-width='1.8' stroke-linecap='round' stroke-linejoin='round'>{body}</svg>").into_bytes())))
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

#[derive(Clone, Copy)]
struct Palette {
    base: Rgba,
    sidebar: Rgba,
    rail: Rgba,
    surface: Rgba,
    hover: Rgba,
    selected: Rgba,
    line: Rgba,
    fg: Rgba,
    muted: Rgba,
    soft: Rgba,
    accent: Rgba,
    ink: Rgba,
    good: Rgba,
    outgoing: Rgba,
}
impl Palette {
    fn new(a: &Appearance) -> Self {
        let x = a.accent();
        let accent = rgb(x);
        let ch = |s: u32| ((x >> s) & 255) as f32 / 255.;
        let luma = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let luminance = 0.2126 * luma(ch(16)) + 0.7152 * luma(ch(8)) + 0.0722 * luma(ch(0));
        let ink = rgb(if luminance > 0.179 {
            0x000000
        } else {
            0xffffff
        });
        let blend = |base: u32, amount: f32| {
            let b = rgb(base);
            Rgba {
                r: b.r + (accent.r - b.r) * amount,
                g: b.g + (accent.g - b.g) * amount,
                b: b.b + (accent.b - b.b) * amount,
                a: 1.,
            }
        };
        match a.theme {
            Mode::Dark => Self {
                base: rgb(0x11141d),
                sidebar: rgb(0x171b26),
                rail: rgb(0x10131c),
                surface: rgb(0x1c2231),
                hover: rgb(0x22293a),
                selected: blend(0x202536, 0.13),
                line: rgb(0x2a3142),
                fg: rgb(0xedf0fa),
                muted: rgb(0xa3aec6),
                soft: rgb(0x8a97b4),
                accent,
                ink,
                good: rgb(0x78dcb5),
                outgoing: blend(0x242c44, 0.24),
            },
            Mode::Light => Self {
                base: rgb(0xfafaff),
                sidebar: rgb(0xf2f4fc),
                rail: rgb(0xe9edf8),
                surface: rgb(0xffffff),
                hover: rgb(0xe7ecf8),
                selected: blend(0xe5ebfb, 0.20),
                line: rgb(0xd9e0ee),
                fg: rgb(0x1a2032),
                muted: rgb(0x505c75),
                soft: rgb(0x596780),
                accent,
                ink,
                good: rgb(0x0d7754),
                outgoing: blend(0xe1e8fc, 0.24),
            },
        }
    }
}

fn icon(path: &'static str, color: Rgba, width: f32) -> Svg {
    svg()
        .path(path)
        .size(px(width))
        .text_color(color)
        .flex_shrink_0()
}
fn label(s: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.soft)
        .child(s.into())
}
fn title(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(25.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
fn button_base(id: &'static str, s: &'static str, p: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .h(px(36.))
        .px_3()
        .rounded_md()
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
        .text_sm()
        .text_color(p.fg)
        .cursor_pointer()
        .child(s)
}
fn button(id: &'static str, s: &'static str, p: Palette) -> Stateful<Div> {
    button_base(id, s, p).hover(move |d| d.bg(p.hover))
}
fn primary(id: &'static str, s: &'static str, p: Palette) -> Stateful<Div> {
    button_base(id, s, p)
        .bg(p.accent)
        .text_color(p.ink)
        .border_color(p.accent)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(move |d| d.bg(p.accent).opacity(0.87))
}
fn avatar(peer: &Peer, size: f32) -> Div {
    let hash = peer.id.bytes().fold(0usize, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(b as usize)
    });
    let (bg, fg) = [
        (0x3c3a65, 0xe2dcff),
        (0x253f62, 0xc8dfff),
        (0x463453, 0xf4d5ff),
        (0x244b48, 0xbcf9e6),
        (0x503b3b, 0xffd9c8),
        (0x4b401f, 0xffeaaa),
    ][hash % 6];
    let initials: String = peer
        .name
        .split_whitespace()
        .take(2)
        .filter_map(|part| part.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(size * 0.32))
        .font_weight(FontWeight::SEMIBOLD)
        .child(initials)
}
fn time(ms: i64, show_date: bool) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|date| {
            let date = date.with_timezone(&chrono::Local);
            if show_date && date.date_naive() != chrono::Local::now().date_naive() {
                date.format("%b %-d").to_string()
            } else {
                date.format("%H:%M").to_string()
            }
        })
        .unwrap_or_default()
}
fn date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|date| {
            let date = date.with_timezone(&chrono::Local);
            if date.date_naive() == chrono::Local::now().date_naive() {
                "Today".into()
            } else {
                date.format("%B %-d, %Y").to_string()
            }
        })
        .unwrap_or_default()
}

impl Render for Client {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(&self.appearance);
        div()
            .size_full()
            .flex()
            .bg(p.base)
            .text_color(p.fg)
            .child(self.rail(p, cx))
            .when(self.account.is_some(), |d| d.child(self.sidebar(p, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .when_some(self.notice.clone(), |d, notice| {
                        d.child(self.banner(notice, p, cx))
                    })
                    .child(match self.page {
                        Page::Settings => self.settings(p, cx).into_any_element(),
                        Page::New if self.account.is_some() => {
                            self.new_view(p, cx).into_any_element()
                        }
                        _ if self.account.is_none()
                            || self.link == Link::Unlinked
                            || self.link == Link::Waiting =>
                        {
                            self.linking(p, cx).into_any_element()
                        }
                        _ => self.chat(p, cx).into_any_element(),
                    }),
            )
    }
}

impl Client {
    fn rail(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let item = |id, glyph, active| {
            div()
                .id(id)
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_lg()
                .cursor_pointer()
                .when(active, |d| d.bg(p.selected))
                .hover(move |d| d.bg(p.hover))
                .child(icon(glyph, if active { p.fg } else { p.muted }, 20.))
        };
        div()
            .w(px(64.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .pt_4()
            .pb_4()
            .bg(p.rail)
            .border_r_1()
            .border_color(p.line)
            .child(
                div()
                    .size(px(38.))
                    .mb_4()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(13.))
                    .bg(p.accent)
                    .child(icon("chat", p.ink, 23.)),
            )
            .child(
                item("go-chats", "chat", self.page == Page::Chats).on_click(cx.listener(
                    |t, _, _, cx| {
                        t.page = Page::Chats;
                        cx.notify();
                    },
                )),
            )
            .when(self.account.is_some(), |d| {
                d.child(
                    item("go-new", "compose", self.page == Page::New)
                        .on_click(cx.listener(|t, _, w, cx| t.new_chat(w, cx))),
                )
            })
            .child(div().flex_1())
            .child(
                item("go-settings", "settings", self.page == Page::Settings).on_click(cx.listener(
                    |t, _, _, cx| {
                        t.page = Page::Settings;
                        cx.notify();
                    },
                )),
            )
    }

    fn banner(&self, notice: String, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_5()
            .py_2()
            .text_sm()
            .bg(p.surface)
            .border_b_1()
            .border_color(p.line)
            .child(notice)
            .child(
                button("dismiss", "Dismiss", p).on_click(cx.listener(|t, _, _, cx| {
                    t.notice = None;
                    cx.notify();
                })),
            )
    }

    fn sidebar(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let matches = |peer: &Peer, m: &Message| {
            query.is_empty()
                || peer.name.to_lowercase().contains(&query)
                || peer.number.as_ref().is_some_and(|n| n.contains(&query))
                || m.text.to_lowercase().contains(&query)
        };
        let mut visible = 0;
        let list = self
            .threads
            .iter()
            .filter(|(peer, m)| matches(peer, m))
            .map(|(peer, m)| {
                visible += 1;
                self.chat_row(peer, m, p, cx)
            })
            .collect::<Vec<_>>();
        div()
            .w(px(302.))
            .min_w(px(224.))
            .flex_shrink()
            .h_full()
            .flex()
            .flex_col()
            .bg(p.sidebar)
            .border_r_1()
            .border_color(p.line)
            .child(
                div()
                    .px_4()
                    .pt_5()
                    .pb_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().child(label("SIGNAL GPUI", p)).child(title("Chats")))
                            .child(
                                primary("new-chat", "New chat", p)
                                    .on_click(cx.listener(|t, _, w, cx| t.new_chat(w, cx))),
                            ),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_color(p.line)
                            .bg(p.base)
                            .child(
                                Input::new(&self.search)
                                    .appearance(false)
                                    .cleanable(true)
                                    .prefix(icon("search", p.soft, 16.)),
                            ),
                    ),
            )
            .child(
                div()
                    .px_4()
                    .pb_2()
                    .flex()
                    .justify_between()
                    .child(label(
                        if query.is_empty() {
                            "CONVERSATIONS"
                        } else {
                            "SEARCH RESULTS"
                        },
                        p,
                    ))
                    .child(label(format!("{visible:02}"), p)),
            )
            .child(
                div()
                    .id("chats-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(list)
                    .when(visible == 0, |d| {
                        d.child(div().p_3().text_sm().text_color(p.muted).child(
                            if query.is_empty() {
                                "Start a chat using a contact or a Signal address."
                            } else {
                                "No matching conversations."
                            },
                        ))
                    }),
            )
            .child(
                div()
                    .h(px(53.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .border_t_1()
                    .border_color(p.line)
                    .child(
                        div()
                            .size(px(7.))
                            .rounded_full()
                            .bg(if self.link == Link::Linked {
                                p.good
                            } else {
                                p.muted
                            }),
                    )
                    .child(div().text_xs().text_color(p.muted).child(if self.demo {
                        "Demo mode · nothing is sent"
                    } else if self.link == Link::Linked {
                        "Signal linked device"
                    } else {
                        "Signal connection paused"
                    }))
                    .when(self.link == Link::Offline, |d| {
                        d.child(
                            button("side-reconnect", "Retry", p)
                                .on_click(cx.listener(|t, _, w, cx| t.connect(w, cx))),
                        )
                    }),
            )
    }

    fn chat_row(
        &self,
        peer: &Peer,
        m: &Message,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active =
            self.page == Page::Chats && self.selected.as_ref().is_some_and(|x| x.id == peer.id);
        let unread = self.unread.contains(&peer.id);
        let body = m.text.lines().next().unwrap_or_default();
        let preview = if m.outgoing {
            format!("You: {body}")
        } else if let Some(sender) = &m.sender_name {
            format!("{sender}: {body}")
        } else {
            body.to_owned()
        };
        let peer = peer.clone();
        div()
            .id(SharedString::from(format!("chat-{}", peer.id)))
            .h(px(if self.appearance.compact { 55. } else { 69. }))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .rounded_lg()
            .border_1()
            .border_color(if active {
                Hsla::from(p.line)
            } else {
                transparent_black()
            })
            .cursor_pointer()
            .when(active, |d| d.bg(p.selected))
            .hover(move |d| d.bg(if active { p.selected } else { p.hover }))
            .child(avatar(
                &peer,
                if self.appearance.compact { 34. } else { 40. },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(peer.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .flex_shrink_0()
                                    .text_color(p.soft)
                                    .child(time(m.timestamp, true)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(p.muted)
                                    .child(preview),
                            )
                            .when(unread, |d| {
                                d.child(div().size(px(7.)).rounded_full().bg(p.accent))
                            }),
                    ),
            )
            .on_click(cx.listener(move |t, _, w, cx| t.select(peer.clone(), w, cx)))
    }

    fn chat(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let Some(peer) = &self.selected else {
            return div().flex_1().flex().items_center().justify_center().px_5().child(self.empty("Your conversations", "Choose a chat from the sidebar, or open a new conversation by Signal address.", "chat",p)
                .child(primary("first-chat", "Start a chat",p).on_click(cx.listener(|t,_,w,cx| t.new_chat(w,cx)))));
        };
        let compose_enabled = self.link == Link::Linked && self.group_can_send(peer);
        let can_send =
            compose_enabled && !self.sending && !self.compose.read(cx).value().trim().is_empty();
        let mut prev_date = String::new();
        let entries = self
            .history
            .iter()
            .map(|m| {
                let day = date(m.timestamp);
                let changed = prev_date != day;
                prev_date = day.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .when(changed, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .py_2()
                                .child(div().flex_1().h(px(1.)).bg(p.line))
                                .child(label(day, p))
                                .child(div().flex_1().h(px(1.)).bg(p.line)),
                        )
                    })
                    .child(self.message(m, p))
            })
            .collect::<Vec<_>>();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(73.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(p.line)
                    .px_5()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(avatar(peer, 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(peer.name.clone()),
                            )
                            .child(
                                div().text_xs().text_color(p.soft).truncate().child(
                                    peer.number
                                        .clone()
                                        .filter(|n| *n != peer.name)
                                        .unwrap_or_else(|| {
                                            if peer.group_id().is_some() {
                                                "Signal group".into()
                                            } else {
                                                "Direct conversation".into()
                                            }
                                        }),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .rounded_full()
                            .border_1()
                            .border_color(p.line)
                            .px_2()
                            .py_1()
                            .text_xs()
                            .text_color(p.muted)
                            .child(icon("lock", p.soft, 14.))
                            .child(if self.demo { "Preview" } else { "Via Signal" }),
                    ),
            )
            .child(
                div()
                    .id("transcript")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(830.))
                            .mx_auto()
                            .px_5()
                            .py_4()
                            .flex()
                            .flex_col()
                            .gap(if self.appearance.compact {
                                px(7.)
                            } else {
                                px(12.)
                            })
                            .when(self.more, |d| {
                                d.child(
                                    div().flex().justify_center().child(
                                        button("older", "Load older messages", p)
                                            .on_click(cx.listener(|t, _, _, cx| t.older(cx))),
                                    ),
                                )
                            })
                            .when(entries.is_empty(), |d| {
                                d.child(div().pt_10().flex().justify_center().child(self.empty(
                                    "No messages yet",
                                    "Write a message below to start this conversation.",
                                    "chat",
                                    p,
                                )))
                            })
                            .children(entries),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(p.line)
                    .px_5()
                    .py_3()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(830.))
                            .mx_auto()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .rounded_lg()
                                            .bg(p.surface)
                                            .border_1()
                                            .border_color(p.line)
                                            .child(
                                                Input::new(&self.compose)
                                                    .appearance(false)
                                                    .disabled(!compose_enabled),
                                            ),
                                    )
                                    .child(
                                        primary(
                                            "send",
                                            if self.sending { "Sending…" } else { "Send" },
                                            p,
                                        )
                                        .child(icon("send", p.ink, 15.))
                                        .when(!can_send, |d| d.opacity(0.48).cursor_default())
                                        .when(
                                            can_send,
                                            |d| {
                                                d.on_click(cx.listener(|t, _, w, cx| t.send(w, cx)))
                                            },
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .text_xs()
                                    .text_color(p.soft)
                                    .child(if self.demo {
                                        "Sample conversation"
                                    } else if self.link != Link::Linked {
                                        "Reconnect to send"
                                    } else if !compose_enabled {
                                        "Sending unavailable for this group"
                                    } else {
                                        "Text messages only"
                                    })
                                    .when(compose_enabled, |d| d.child("Enter to send")),
                            ),
                    ),
            )
    }

    fn message(&self, m: &Message, p: Palette) -> Div {
        div().flex().when(m.outgoing, |d| d.justify_end()).child(
            div()
                .max_w(relative(0.79))
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .when_some(m.sender_name.as_ref(), |d, name| {
                    d.child(label(name.clone(), p).px_1().truncate())
                })
                .child(
                    div()
                        .rounded_xl()
                        .px_3()
                        .py(if self.appearance.compact {
                            px(6.)
                        } else {
                            px(9.)
                        })
                        .bg(if m.outgoing { p.outgoing } else { p.surface })
                        .border_1()
                        .border_color(p.line)
                        .whitespace_normal()
                        .text_sm()
                        .child(m.text.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.soft)
                        .px_1()
                        .when(m.outgoing, |d| d.text_right())
                        .child(time(m.timestamp, false)),
                ),
        )
    }

    fn empty(
        &self,
        heading: &'static str,
        copy: &'static str,
        glyph: &'static str,
        p: Palette,
    ) -> Div {
        div()
            .w_full()
            .max_w(px(420.))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .gap_3()
            .child(
                div()
                    .size(px(51.))
                    .rounded_xl()
                    .bg(p.selected)
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(icon(glyph, p.fg, 25.)),
            )
            .child(title(heading))
            .child(div().text_sm().text_color(p.muted).child(copy))
    }

    fn linking(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        div().id("link-page").flex_1().min_h_0().overflow_y_scroll().child(div().min_h_full().flex().items_center().justify_center().p_5().child(
            div().w_full().max_w(px(470.)).rounded_xl().border_1().border_color(p.line).bg(p.sidebar).p_6().flex().flex_col().items_center().text_center().gap_3()
                .child(div().size(px(48.)).rounded_xl().flex().items_center().justify_center().bg(p.selected).child(icon("link",p.fg,25.)))
                .child(label("LINKED DEVICE",p)).child(title("Signal, on your desktop"))
                .child(div().text_sm().text_color(p.muted).child(match self.link {
                    Link::Connecting => "Checking for a linked Signal account…",
                    Link::Offline => "Signal GPUI needs a current version of signal-cli to connect.",
                    _ => "On your phone, open Signal → Settings → Linked devices → Link new device. Then scan the code below.",
                }))
                .when_some(self.qr.as_ref(), |d, qr| d.child(qr_element(qr)))
                .when(self.link == Link::Unlinked, |d| d.child(primary("link", "Generate QR code",p).on_click(cx.listener(|t,_,_,cx| t.begin_link(cx)))))
                .when(self.link == Link::Waiting, |d| d.child(button("cancel", "Cancel linking",p).on_click(cx.listener(|t,_,w,cx| t.connect(w,cx)))))
                .when(self.link == Link::Offline, |d| d.child(primary("reconnect", "Reconnect",p).on_click(cx.listener(|t,_,w,cx| t.connect(w,cx)))))
                .child(div().text_xs().text_color(p.soft).child("Unofficial Signal client · Linux"))))
    }

    fn new_view(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        div().id("new-page").flex_1().min_h_0().overflow_y_scroll().p_5().child(div().max_w(px(580.)).mx_auto().flex().flex_col().gap_4()
            .child(div().flex().child(button("back-new", "Back to chats",p).child(icon("back",p.soft,14.))
                .on_click(cx.listener(|t,_,_,cx| {t.page = Page::Chats; cx.notify();}))))
            .child(title("New conversation"))
            .child(div().text_sm().text_color(p.muted).child("Enter a phone number, Signal username, or account UUID, or choose a contact or joined group."))
            .child(div().flex().items_center().gap_2().child(div().flex_1().min_w_0().rounded_md().border_1().border_color(p.line).bg(p.surface)
                .child(Input::new(&self.recipient).appearance(false)))
                .child(primary("open-recipient", "Open chat",p).child(icon("arrow",p.ink,16.)).on_click(cx.listener(|t,_,w,cx| t.open_address(w,cx)))))
            .child(div().flex().items_center().justify_between().child(label("JOINED GROUPS",p))
                .when(!self.demo, |d| d.child(button("refresh-directory", "Refresh",p).child(icon("refresh",p.soft,14.))
                    .on_click(cx.listener(|t,_,_,cx| {t.refresh_contacts(cx); t.refresh_groups(cx); cx.notify();})))))
            .when(self.groups.is_empty(), |d| d.child(div().text_sm().text_color(p.muted).child("No joined groups found.")))
            .child(div().flex().flex_col().gap_1().children(self.groups.iter().map(|g| {
                let peer = g.peer.clone();
                div().id(SharedString::from(peer.id.clone())).flex().items_center().gap_3().p_2()
                    .rounded_lg().cursor_pointer().hover(move |d| d.bg(p.hover)).child(avatar(&peer,34.)).child(peer.name.clone())
                    .when(!g.can_send, |d| d.child(label("Read only",p)))
                    .on_click(cx.listener(move |t,_,w,cx| t.select(peer.clone(),w,cx)))
            })))
            .child(label("SIGNAL CONTACTS",p))
            .when(self.contacts.is_empty(), |d| d.child(div().text_sm().text_color(p.muted).child("No contacts available yet. You can still start a chat by address.")))
            .child(div().flex().flex_col().gap_1().children(self.contacts.iter().cloned().map(|peer| {
                div().id(SharedString::from(format!("contact-{}",peer.id))).flex().items_center().gap_3().p_2()
                    .rounded_lg().cursor_pointer().hover(move |d| d.bg(p.hover)).child(avatar(&peer,34.)).child(peer.name.clone())
                    .on_click(cx.listener(move |t,_,w,cx| t.select(peer.clone(),w,cx)))
            }))))
    }

    fn settings(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let options = [Mode::Dark, Mode::Light].into_iter().map(|mode| {
            let text = if mode == Mode::Dark { "Dark" } else { "Light" };
            button(text, text, p)
                .when(mode == self.appearance.theme, |d| {
                    d.border_color(p.accent).bg(p.selected)
                })
                .on_click(cx.listener(move |t, _, w, cx| {
                    t.appearance.theme = mode;
                    Theme::change(theme_mode(mode), Some(w), cx);
                    t.save_appearance(cx);
                }))
        });
        let densities =
            [(false, "Comfortable"), (true, "Compact")]
                .into_iter()
                .map(|(compact, text)| {
                    button(text, text, p)
                        .when(compact == self.appearance.compact, |d| {
                            d.border_color(p.accent).bg(p.selected)
                        })
                        .on_click(cx.listener(move |t, _, _, cx| {
                            t.appearance.compact = compact;
                            t.save_appearance(cx);
                        }))
                });
        let swatches = ["#84aaff", "#79d9b9", "#c7a6f6", "#ffae9b", "#f2cc79"]
            .into_iter()
            .map(|color| {
                let rgb_value = u32::from_str_radix(&color[1..], 16).unwrap();
                div()
                    .id(color)
                    .size(px(28.))
                    .rounded_full()
                    .cursor_pointer()
                    .border_2()
                    .border_color(if self.appearance.accent() == rgb_value {
                        p.fg
                    } else {
                        p.line
                    })
                    .bg(rgb(rgb_value))
                    .on_click(cx.listener(move |t, _, w, cx| {
                        t.appearance.accent = color.into();
                        t.accent
                            .update(cx, |input, cx| input.set_value(color, w, cx));
                        t.save_appearance(cx);
                    }))
            });
        div()
            .id("settings-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .child(
                div()
                    .max_w(px(565.))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(label("PREFERENCES", p))
                    .child(title("Appearance"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted)
                            .child("Choose how Signal GPUI looks on this desktop."),
                    )
                    .child(
                        div()
                            .rounded_xl()
                            .border_1()
                            .border_color(p.line)
                            .bg(p.sidebar)
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .child(label("THEME", p))
                            .child(div().flex().gap_2().children(options))
                            .child(label("CHAT DENSITY", p))
                            .child(div().flex().gap_2().children(densities))
                            .child(label("ACCENT COLOR", p))
                            .child(div().flex().gap_3().children(swatches))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(137.))
                                            .rounded_md()
                                            .border_1()
                                            .border_color(p.line)
                                            .bg(p.base)
                                            .child(Input::new(&self.accent).appearance(false)),
                                    )
                                    .child(
                                        button("apply-accent", "Apply color", p).on_click(
                                            cx.listener(|t, _, _, cx| t.apply_accent(cx)),
                                        ),
                                    ),
                            ),
                    )
                    .child(div().text_xs().text_color(p.soft).child(if self.demo {
                        "Demo changes are not saved."
                    } else {
                        "Changes are saved locally in settings.toml."
                    })),
            )
    }
}

fn qr_element(qr: &QrCode) -> impl IntoElement {
    let width = qr.width();
    let cells = qr.to_colors();
    let module = (224 / (width + 8)).max(1) as f32;
    let side = module * (width + 8) as f32;
    canvas(
        |_, _, _| (),
        move |bounds, (), w, _| {
            w.paint_quad(fill(bounds, rgb(0xffffff)));
            for (i, cell) in cells.iter().enumerate() {
                if *cell == qrcode::Color::Dark {
                    let x = (i % width + 4) as f32;
                    let y = (i / width + 4) as f32;
                    w.paint_quad(fill(
                        Bounds::new(
                            bounds.origin + point(px(x * module), px(y * module)),
                            size(px(module), px(module)),
                        ),
                        rgb(0x000000),
                    ));
                }
            }
        },
    )
    .size(px(side))
    .flex_shrink_0()
}
