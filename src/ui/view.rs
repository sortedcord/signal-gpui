use super::images::Preview;
use super::*;
use crate::model::AttachmentKind;
use gpui::prelude::*;
use gpui_component::input::Input;
use std::borrow::Cow;

fn attachment_label(kind: AttachmentKind) -> &'static str {
    match kind {
        AttachmentKind::Image => "Image unavailable",
        AttachmentKind::Video => "Video unavailable",
        AttachmentKind::Audio => "Audio unavailable",
        AttachmentKind::VoiceNote => "Voice message unavailable",
        AttachmentKind::File => "Attachment unavailable",
        AttachmentKind::Multiple => "Attachments unavailable",
    }
}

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
    workspace: Rgba,
    navigation: Rgba,
    navigation_line: Rgba,
    navigation_selected: Rgba,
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
    incoming: Rgba,
    unread: Rgba,
}

fn relative_luminance(color: u32) -> f32 {
    let channel = |shift| {
        let value = ((color >> shift) & 255u32) as f32 / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

fn accent_ink(accent: u32) -> u32 {
    if relative_luminance(accent) > 0.179 {
        0x000000
    } else {
        0xffffff
    }
}

impl Palette {
    fn new(a: &Appearance) -> Self {
        let x = a.accent();
        let accent = rgb(x);
        let ink = rgb(accent_ink(x));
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
                workspace: rgb(0x151618),
                navigation: rgb(0x1d1e21),
                navigation_line: rgb(0x313237),
                navigation_selected: rgb(0x36373d),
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
                incoming: rgb(0x28292d),
                unread: rgb(0x9bbaff),
            },
            Mode::Light => Self {
                base: rgb(0xfafaff),
                sidebar: rgb(0xf2f4fc),
                workspace: rgb(0xfcfcfc),
                navigation: rgb(0xf4f4f5),
                navigation_line: rgb(0xe1e1e4),
                navigation_selected: rgb(0xdedee2),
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
                incoming: rgb(0xececee),
                unread: rgb(0x2458cf),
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
pub(super) fn time(ms: i64, show_date: bool) -> String {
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
pub(super) fn date(ms: i64) -> String {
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
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(&self.appearance);
        let viewport = w.viewport_size();
        let layout = ChatLayout::for_width(viewport.width);
        let list_in_content =
            self.chats_visible() && layout.list_in_content(self.chat_pane, self.selected.is_some());
        let split = layout != ChatLayout::Single;
        let retry_in_banner =
            !split && !list_in_content && self.account.is_some() && self.link == Link::Offline;
        self.update_transcript_layout(self.conversation_visible(layout), viewport, w, cx);
        div()
            .size_full()
            .relative()
            .flex()
            .tab_group()
            .bg(p.workspace)
            .text_color(p.fg)
            .child(self.rail(layout, p, cx))
            .when(split && self.account.is_some(), |d| {
                d.child(self.sidebar(layout, p, cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .when(self.notice.is_some() || retry_in_banner, |d| {
                        d.child(self.banner(retry_in_banner, p, cx))
                    })
                    .child(match self.page {
                        Page::Settings => self.settings(p, cx).into_any_element(),
                        Page::New if self.account.is_some() => {
                            self.new_view(p, cx).into_any_element()
                        }
                        _ if list_in_content => self.sidebar(layout, p, cx).into_any_element(),
                        _ if self.chats_visible() => self.chat(layout, p, w, cx).into_any_element(),
                        _ => self.linking(p, cx).into_any_element(),
                    }),
            )
            .children(self.lightbox_view(viewport, w.scale_factor(), cx))
    }
}

impl Client {
    fn rail(&self, layout: ChatLayout, p: Palette, cx: &mut Context<Self>) -> Div {
        let item = |id, glyph, active| {
            let hover = if active {
                p.navigation_selected
            } else {
                p.hover
            };
            div()
                .id(id)
                .tab_index(0)
                .w(px(42.))
                .h(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_lg()
                .cursor_pointer()
                .when(active, |d| d.bg(p.navigation_selected))
                .hover(move |d| d.bg(hover))
                .focus(|d| d.border_1().border_color(p.accent))
                .child(icon(glyph, if active { p.fg } else { p.muted }, 20.))
        };
        div()
            .w(px(56.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py_3()
            .bg(p.navigation)
            .border_r_1()
            .border_color(p.navigation_line)
            .child(
                item("go-chats", "chat", self.page == Page::Chats).on_click(cx.listener(
                    move |t, _, w, cx| {
                        if layout == ChatLayout::Single {
                            t.show_chat_list(w, cx);
                        } else {
                            t.show_chats(w, cx);
                        }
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

    fn banner(&self, retry: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_3()
            .px_5()
            .py_2()
            .text_sm()
            .bg(p.surface)
            .border_b_1()
            .border_color(p.line)
            .child(
                div().flex_1().min_w_0().child(
                    self.notice
                        .clone()
                        .unwrap_or_else(|| "Signal connection paused".into()),
                ),
            )
            .when(retry, |d| {
                d.child(self.retry_button("banner-reconnect", p, cx))
            })
            .when(self.notice.is_some(), |d| {
                d.child(
                    button("dismiss", "Dismiss", p)
                        .flex_shrink_0()
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.notice = None;
                            cx.notify();
                        })),
                )
            })
    }

    fn retry_button(&self, id: &'static str, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        button(id, "Retry", p)
            .flex_shrink_0()
            .tab_index(0)
            .focus(|d| d.border_color(p.accent))
            .on_click(cx.listener(|t, _, w, cx| t.connect(w, cx)))
    }

    fn sidebar(&self, layout: ChatLayout, p: Palette, cx: &mut Context<Self>) -> Div {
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
            .min_h_0()
            .when(layout == ChatLayout::Single, |d| d.flex_1().w_full())
            .when(layout != ChatLayout::Single, |d| {
                d.w(px(if layout == ChatLayout::Wide {
                    312.
                } else {
                    224.
                }))
                .flex_shrink_0()
                .border_r_1()
                .border_color(p.navigation_line)
            })
            .flex()
            .flex_col()
            .bg(p.navigation)
            .child(
                div()
                    .px_4()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Chats"),
                            )
                            .child(
                                button("new-chat", "New chat", p)
                                    .h(px(32.))
                                    .tab_index(0)
                                    .focus(|d| d.border_color(p.accent))
                                    .on_click(cx.listener(|t, _, w, cx| t.new_chat(w, cx))),
                            ),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_color(p.navigation_line)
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
                    .track_scroll(&self.chat_list_scroll)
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
                    .border_color(p.navigation_line)
                    .child(div().size(px(7.)).flex_shrink_0().rounded_full().bg(
                        if self.link == Link::Linked {
                            p.good
                        } else {
                            p.muted
                        },
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .text_color(p.muted)
                            .child(if self.demo {
                                "Demo mode · nothing is sent"
                            } else if self.link == Link::Linked {
                                "Signal linked device"
                            } else if self.link == Link::Subscribing {
                                "Starting message reception"
                            } else {
                                "Signal connection paused"
                            }),
                    )
                    .when(self.link == Link::Offline, |d| {
                        d.child(self.retry_button("side-reconnect", p, cx))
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
        let body = if m.text.is_empty() {
            match m.attachment {
                Some(AttachmentKind::Image) => "Image",
                Some(kind) => attachment_label(kind),
                None => "",
            }
        } else {
            m.text.lines().next().unwrap_or_default()
        };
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
            .tab_index(0)
            .h(px(if self.appearance.compact { 52. } else { 62. }))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .rounded_lg()
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .when(active, |d| d.bg(p.navigation_selected))
            .hover(move |d| {
                d.bg(if active {
                    p.navigation_selected
                } else {
                    p.hover
                })
            })
            .focus(|d| d.border_color(p.unread))
            .child(avatar(
                &peer,
                if self.appearance.compact { 34. } else { 38. },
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
                                div().flex_1().min_w_0().child(
                                    div()
                                        .w_full()
                                        .whitespace_normal()
                                        .text_ellipsis()
                                        .line_clamp(1)
                                        .text_sm()
                                        .when(active || unread, |d| {
                                            d.font_weight(FontWeight::SEMIBOLD)
                                        })
                                        .child(peer.name.clone()),
                                ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .flex_shrink_0()
                                    .text_color(p.muted)
                                    .child(time(m.timestamp, true)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().min_w_0().child(
                                    div()
                                        .w_full()
                                        .whitespace_normal()
                                        .text_ellipsis()
                                        .line_clamp(1)
                                        .text_xs()
                                        .text_color(p.muted)
                                        .child(preview),
                                ),
                            )
                            .when(unread, |d| {
                                d.child(
                                    div()
                                        .size(px(8.))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .bg(p.unread),
                                )
                            }),
                    ),
            )
            .on_click(cx.listener(move |t, _, w, cx| t.select(peer.clone(), w, cx)))
    }

    fn chat(&self, layout: ChatLayout, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let Some(peer) = &self.selected else {
            return div().flex_1().flex().items_center().justify_center().px_5().child(self.empty("Your conversations", "Choose a chat from the sidebar, or open a new conversation by Signal address.", "chat",p)
                .child(primary("first-chat", "Start a chat",p).on_click(cx.listener(|t,_,w,cx| t.new_chat(w,cx)))));
        };
        let transcript_row = || {
            div()
                .w_full()
                .max_w(px(830.))
                .mx_auto()
                .px_5()
                .flex_shrink_0()
        };
        let mut prev_date = String::new();
        let entries = self
            .history
            .iter()
            .map(|m| {
                let day = date(m.timestamp);
                let changed = prev_date != day;
                prev_date = day.clone();
                transcript_row()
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
                    .child(self.message(peer, m, p, cx))
            })
            .collect::<Vec<_>>();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.conversation_header(peer, layout, p, cx))
            .child(
                self.track_inline_images(div(), &peer.id, cx)
                    .id("transcript")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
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
                            transcript_row().flex().justify_center().child(
                                button("older", "Load older messages", p)
                                    .on_click(cx.listener(|t, _, w, cx| t.older(w, cx))),
                            ),
                        )
                    })
                    .when(entries.is_empty(), |d| {
                        d.child(
                            transcript_row()
                                .pt_10()
                                .flex()
                                .justify_center()
                                .child(self.empty(
                                    "No messages yet",
                                    "Write a message below to start this conversation.",
                                    "chat",
                                    p,
                                )),
                        )
                    })
                    .children(entries),
            )
            .child(self.composer(peer, p, w, cx))
    }

    fn conversation_header(
        &self,
        peer: &Peer,
        layout: ChatLayout,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let subtitle = peer
            .number
            .as_deref()
            .filter(|number| *number != peer.name)
            .unwrap_or(if peer.group_id().is_some() {
                "Group conversation"
            } else {
                "Direct conversation"
            });
        let identity_line = || {
            div()
                .w_full()
                .whitespace_normal()
                .text_ellipsis()
                .line_clamp(1)
        };
        div()
            .h(px(60.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.navigation_line)
            .px_5()
            .flex()
            .items_center()
            .gap_3()
            .when(layout == ChatLayout::Single, |d| {
                d.child(
                    button("back-to-chat-list", "Back to chats", p)
                        .h(px(32.))
                        .flex_row_reverse()
                        .flex_shrink_0()
                        .tab_index(0)
                        .focus(|d| d.border_color(p.unread))
                        .child(icon("back", p.fg, 14.))
                        .on_click(cx.listener(|t, _, w, cx| t.show_chat_list(w, cx))),
                )
            })
            .child(avatar(peer, 36.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        identity_line()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(peer.name.clone()),
                    )
                    .child(
                        identity_line()
                            .text_xs()
                            .text_color(p.muted)
                            .child(subtitle.to_owned()),
                    ),
            )
    }

    fn composer(&self, peer: &Peer, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let connected = self.link == Link::Linked;
        let editable = connected && self.group_can_send(peer);
        let input = self.compose.read(cx);
        let focused = editable && input.focus_handle(cx).is_focused(w);
        let can_send = editable && !self.sending && !input.value().trim().is_empty();
        let status = if !connected {
            "Reconnect to send"
        } else if !editable {
            "Sending unavailable for this group"
        } else if self.demo {
            "Demo mode: nothing is sent"
        } else {
            "Text messages only"
        };
        div()
            .flex_shrink_0()
            .border_t_1()
            .border_color(p.navigation_line)
            .px_5()
            .py_3()
            .child(
                div()
                    .w_full()
                    .max_w(px(830.))
                    .mx_auto()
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
                                    .rounded_full()
                                    .bg(p.incoming)
                                    .border_1()
                                    .border_color(if focused {
                                        p.unread
                                    } else {
                                        p.navigation_line
                                    })
                                    .px_2()
                                    .child(
                                        Input::new(&self.compose)
                                            .appearance(false)
                                            .disabled(!editable),
                                    ),
                            )
                            .child(
                                button_base(
                                    "send",
                                    if self.sending { "Sending…" } else { "Send" },
                                    p,
                                )
                                .w(px(104.))
                                .flex_shrink_0()
                                .rounded_full()
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(!can_send, |d| {
                                    d.bg(p.incoming)
                                        .border_color(p.navigation_line)
                                        .text_color(p.muted)
                                        .cursor_default()
                                })
                                .when(can_send, |d| {
                                    d.bg(p.accent)
                                        .text_color(p.ink)
                                        .border_color(p.accent)
                                        .tab_index(0)
                                        .focus(|d| d.border_color(p.ink))
                                        .on_click(cx.listener(|t, _, w, cx| {
                                            t.compose.update(cx, |input, cx| input.focus(w, cx));
                                            t.send(w, cx);
                                        }))
                                })
                                .when(!self.sending, |d| {
                                    d.child(icon(
                                        "send",
                                        if can_send { p.ink } else { p.muted },
                                        15.,
                                    ))
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .px_2()
                            .text_xs()
                            .text_color(p.muted)
                            .child(status)
                            .when(editable && !self.sending, |d| d.child("Enter to send")),
                    ),
            )
    }

    fn image_message(&self, peer: &Peer, m: &Message, p: Palette, cx: &mut Context<Self>) -> Div {
        const WIDTH: f32 = 240.;
        const HEIGHT: f32 = 124.;
        const FOCUS_BORDER: f32 = 4.; // Two pixels per side.
        let key = ImageKey::new(&peer.id, m.cursor());
        let preview = match self.images.state(&key) {
            Preview::Ready(image) => {
                let dimensions = image.size(0);
                let width = dimensions.width.0 as f32;
                let height = dimensions.height.0 as f32;
                let scale = ((WIDTH - FOCUS_BORDER) / width)
                    .min((HEIGHT - FOCUS_BORDER) / height)
                    .min(1.);
                div()
                    .id(SharedString::from(format!(
                        "image-{}-{}-{}",
                        m.timestamp, m.outgoing, m.sender
                    )))
                    .w(px(width * scale + FOCUS_BORDER))
                    .max_w_full()
                    .h(px(height * scale + FOCUS_BORDER))
                    .rounded_md()
                    .overflow_hidden()
                    .border_2()
                    .border_color(transparent_black())
                    .tab_index(0)
                    .cursor_pointer()
                    .child(
                        img(image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Fill)
                            .rounded_md(),
                    )
                    .focus(|d| d.border_color(p.unread))
                    .on_click(cx.listener(move |t, _, w, cx| t.show_lightbox(key.clone(), w, cx)))
                    .into_any_element()
            }
            status => div()
                .size_full()
                .rounded_md()
                .bg(p.incoming)
                .text_color(p.muted)
                .text_sm()
                .flex()
                .items_center()
                .justify_center()
                .child(if matches!(status, Preview::Loading) {
                    "Loading image…"
                } else {
                    attachment_label(AttachmentKind::Image)
                })
                .into_any_element(),
        };

        div().flex().when(m.outgoing, |d| d.justify_end()).child(
            div()
                .w(px(WIDTH))
                .max_w(relative(0.79))
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .when_some(m.sender_name.as_ref(), |d, name| {
                    d.child(
                        div()
                            .truncate()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                })
                .child(
                    div()
                        .h(px(HEIGHT))
                        .flex_shrink_0()
                        .flex()
                        .items_end()
                        .when(m.outgoing, |d| d.justify_end())
                        .child(preview),
                )
                .when(!m.text.is_empty(), |d| {
                    d.child(div().whitespace_normal().text_sm().child(m.text.clone()))
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(p.muted)
                        .when(m.outgoing, |d| d.text_right())
                        .child(time(m.timestamp, false)),
                ),
        )
    }

    fn message(&self, peer: &Peer, m: &Message, p: Palette, cx: &mut Context<Self>) -> Div {
        if m.attachment == Some(AttachmentKind::Image) && self.images.enabled {
            return self.image_message(peer, m, p, cx);
        }
        div().flex().when(m.outgoing, |d| d.justify_end()).child(
            div()
                .max_w(relative(0.79))
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .rounded_xl()
                .px_3()
                .py(if self.appearance.compact {
                    px(6.)
                } else {
                    px(8.)
                })
                .bg(if m.outgoing { p.accent } else { p.incoming })
                .border_1()
                .border_color(p.navigation_line)
                .text_color(if m.outgoing { p.ink } else { p.fg })
                .when_some(m.sender_name.as_ref(), |d, name| {
                    d.child(
                        div()
                            .truncate()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                })
                .when(!m.text.is_empty(), |d| {
                    d.child(div().whitespace_normal().text_sm().child(m.text.clone()))
                })
                .when_some(m.attachment, |d, kind| {
                    d.child(
                        div()
                            .whitespace_normal()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(attachment_label(kind)),
                    )
                })
                .child(
                    div()
                        .text_xs()
                        .text_color(if m.outgoing { p.ink } else { p.muted })
                        .text_right()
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
                    Link::Unlinked => "No active Signal link. Generate a QR code to link this device from your phone.",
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
                .on_click(cx.listener(|t,_,w,cx| t.show_chats(w,cx)))))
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

#[cfg(test)]
mod tests {
    use super::{accent_ink, relative_luminance};

    #[test]
    fn accent_bubbles_keep_readable_ink_with_light_and_dark_custom_colors() {
        let contrast = |accent| {
            let fill = relative_luminance(accent);
            let ink = relative_luminance(accent_ink(accent));
            (fill.max(ink) + 0.05) / (fill.min(ink) + 0.05)
        };
        for level in 0..=255 {
            let accent = level * 0x010101;
            assert!(contrast(accent) >= 4.5, "{accent:06x}");
        }
        for accent in [0x84aaff, 0x2458cf, 0x00ff00, 0xff0000, 0xbb0877] {
            assert!(contrast(accent) >= 4.5, "{accent:06x}");
        }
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
