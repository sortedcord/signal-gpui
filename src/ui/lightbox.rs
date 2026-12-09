use super::{
    ChatLayout, Client,
    images::{ImageKey, Preview, render_image, retire_image},
    view,
};
use crate::media;
use gpui::{prelude::*, *};

mod geometry;
use geometry::{FILM_CELL, FILM_GAP, MAX_SCALE, Zoom, film_left, film_window, fit_scale};

actions!(image_lightbox, [NextControl, PreviousControl]);

const CONTEXT: &str = "ImageLightbox";
const HEADER: f32 = 56.;
const CAPTION: f32 = 28.;
const STRIP: f32 = 72.;
const SIDE: f32 = 58.;
const STEP: f32 = 1.35;
const WHEEL_STEP: f32 = 1.05;
const WHEEL_DETENT_PIXELS: f32 = 45.;

fn wheel_zoom_factor(delta_pixels: f32) -> f32 {
    WHEEL_STEP.powf((delta_pixels / WHEEL_DETENT_PIXELS).clamp(-8., 8.))
}

fn canvas_size(view: Size<Pixels>) -> [f32; 2] {
    [
        (f32::from(view.width) - SIDE * 2.).max(1.),
        (f32::from(view.height) - HEADER - CAPTION - STRIP).max(1.),
    ]
}

fn canvas_point(point: Point<Pixels>) -> [f32; 2] {
    [f32::from(point.x) - SIDE, f32::from(point.y) - HEADER]
}

fn logical_image_size(size: [f32; 2], display_scale: f32) -> [f32; 2] {
    size.map(|pixels| pixels / display_scale)
}

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", NextControl, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PreviousControl, Some(CONTEXT)),
    ]);
}

#[derive(Clone, Copy)]
enum Control {
    ZoomOut,
    ZoomIn,
    Close,
    Previous,
    Next,
}

impl Control {
    const ALL: [Self; 5] = [
        Self::ZoomOut,
        Self::ZoomIn,
        Self::Close,
        Self::Previous,
        Self::Next,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::ZoomOut => "−",
            Self::ZoomIn => "+",
            Self::Close => "×",
            Self::Previous => "‹",
            Self::Next => "›",
        }
    }
}

struct Gesture {
    last: [f32; 2],
    on_image: bool,
    moved: bool,
}

pub(super) struct Lightbox {
    pub(super) key: ImageKey,
    origin: ImageKey,
    restore: Option<FocusHandle>,
    controls: [FocusHandle; Control::ALL.len()],
    image: Preview,
    original_size: [f32; 2],
    zoom: Zoom,
    gesture: Option<Gesture>,
}

impl Lightbox {
    pub(super) fn drop_image(&mut self, w: &mut Window) {
        if let Preview::Ready(image) = std::mem::replace(&mut self.image, Preview::Loading) {
            retire_image(w, image);
        }
    }

    fn focus(&self, control: Control) -> &FocusHandle {
        &self.controls[control as usize]
    }

    pub(super) fn loading(&self) -> bool {
        matches!(self.image, Preview::Loading)
    }

    fn can_navigate(&self) -> bool {
        !self.loading()
    }
}

impl Client {
    pub(super) fn show_lightbox(&mut self, key: ImageKey, w: &mut Window, cx: &mut Context<Self>) {
        if self.images.lightbox.is_some()
            || !matches!(self.images.state(&key), Preview::Ready(_))
            || !self.conversation_visible(ChatLayout::for_width(w.viewport_size().width))
            || self
                .selected
                .as_ref()
                .is_none_or(|peer| peer.id != key.peer)
        {
            return;
        }
        let lightbox = Lightbox {
            origin: key.clone(),
            key: key.clone(),
            restore: w.focused(cx),
            controls: std::array::from_fn(|_| cx.focus_handle()),
            image: Preview::Loading,
            original_size: [0.; 2],
            zoom: Zoom::Fit,
            gesture: None,
        };
        lightbox.focus(Control::Close).focus(w);
        self.images.lightbox = Some(lightbox);
        self.load_lightbox_image(key, w, cx);
    }

    pub(super) fn invalidate_image(
        &mut self,
        key: &ImageKey,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(lightbox) = &mut self.images.lightbox {
            if lightbox.origin == *key {
                lightbox.restore = None;
            }
            if lightbox.key == *key {
                self.close_lightbox(w, cx);
            }
        }
    }

    fn close_lightbox(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut lightbox) = self.images.lightbox.take() {
            lightbox.drop_image(w);
            self.images.clear_demand();
            if let Some(handle) = lightbox.restore {
                handle.focus(w);
            } else if self.conversation_visible(ChatLayout::for_width(w.viewport_size().width)) {
                self.compose.update(cx, |input, cx| input.focus(w, cx));
            } else {
                w.blur();
            }
            cx.notify();
        }
    }

    fn load_lightbox_image(&mut self, key: ImageKey, w: &mut Window, cx: &mut Context<Self>) {
        let Some(lightbox) = &mut self.images.lightbox else {
            return;
        };
        lightbox.drop_image(w);
        lightbox.key = key;
        lightbox.zoom = Zoom::Fit;
        lightbox.gesture = None;
        self.pump_images(w, cx);
        cx.notify();
    }

    pub(super) fn start_lightbox_decode(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(account), Some(lightbox)) = (&self.account, &self.images.lightbox) else {
            return;
        };
        if !lightbox.loading() {
            return;
        }
        let key = lightbox.key.clone();
        let lifetime = lightbox.focus(Control::Close).clone();
        let Some(reference) = self.images.get(&key).cloned() else {
            return;
        };
        let account = account.key.clone();
        let path = self.paths.data.clone();
        self.images.busy = true;
        let worker = cx.background_executor().spawn(async move {
            media::load_viewer_image(&path, &account, &reference)
                .ok()
                .map(|image| {
                    (
                        render_image(image.pixels),
                        image.original_size.map(|axis| axis as f32),
                    )
                })
        });
        cx.spawn_in(w, async move |weak, cx| {
            let loaded = worker.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.images.busy = false;
                // A viewer reopened on the same message owns a different
                // focus handle and must not receive the closed viewer's result.
                if let Some(lightbox) = &mut this.images.lightbox
                    && lightbox.key == key
                    && *lightbox.focus(Control::Close) == lifetime
                {
                    lightbox.image = if let Some((image, size)) = loaded {
                        lightbox.original_size = size;
                        Preview::Ready(image)
                    } else {
                        Preview::Unavailable
                    };
                }
                cx.notify();
                this.pump_images(w, cx);
            });
        })
        .detach();
    }

    fn lightbox_navigate(&mut self, next: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(lightbox) = &self.images.lightbox
            && lightbox.can_navigate()
            && let Some(key) = self.images.neighbor(&lightbox.key, next)
        {
            self.load_lightbox_image(key, w, cx);
        }
    }

    fn lightbox_control_enabled(&self, lightbox: &Lightbox, control: Control) -> bool {
        match control {
            Control::Close => true,
            Control::ZoomOut | Control::ZoomIn => {
                matches!(lightbox.image, Preview::Ready(_))
            }
            Control::Previous | Control::Next => {
                lightbox.can_navigate()
                    && self
                        .images
                        .neighbor(&lightbox.key, matches!(control, Control::Next))
                        .is_some()
            }
        }
    }

    fn lightbox_control(&mut self, control: Control, w: &mut Window, cx: &mut Context<Self>) {
        if !self
            .images
            .lightbox
            .as_ref()
            .is_some_and(|lightbox| self.lightbox_control_enabled(lightbox, control))
        {
            return;
        }
        match control {
            Control::Close => self.close_lightbox(w, cx),
            Control::Previous | Control::Next => {
                self.lightbox_navigate(matches!(control, Control::Next), w, cx)
            }
            Control::ZoomOut | Control::ZoomIn => {
                let Some(lightbox) = &mut self.images.lightbox else {
                    return;
                };
                if !matches!(lightbox.image, Preview::Ready(_)) {
                    return;
                }
                let area = canvas_size(w.viewport_size());
                let image = logical_image_size(lightbox.original_size, w.scale_factor());
                let scale = lightbox.zoom.frame(image, area).scale;
                let target = if matches!(control, Control::ZoomIn) {
                    scale * STEP
                } else {
                    scale / STEP
                };
                lightbox.zoom =
                    lightbox
                        .zoom
                        .scale_at(image, area, area.map(|axis| axis / 2.), target);
                lightbox.gesture = None;
                cx.notify();
            }
        }
    }

    fn lightbox_focus_next(&self, reverse: bool, w: &mut Window) {
        let Some(lightbox) = &self.images.lightbox else {
            return;
        };
        let index = Control::ALL
            .iter()
            .position(|c| lightbox.focus(*c).is_focused(w));
        let len = Control::ALL.len();
        let index = index.unwrap_or(if reverse { 0 } else { len - 1 });
        for step in 1..=len {
            let control = Control::ALL[(index + if reverse { len - step } else { step }) % len];
            if self.lightbox_control_enabled(lightbox, control) {
                lightbox.focus(control).focus(w);
                break;
            }
        }
    }

    fn lightbox_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(lightbox) = &mut self.images.lightbox else {
            return;
        };
        let stroke = &event.keystroke;
        if stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform {
            return;
        }
        let area = canvas_size(w.viewport_size());
        let image = logical_image_size(lightbox.original_size, w.scale_factor());
        let is_zoomed = matches!(lightbox.image, Preview::Ready(_))
            && lightbox.zoom.frame(image, area).scale > fit_scale(image, area);
        match stroke.key.as_str() {
            "escape" => self.close_lightbox(w, cx),
            "+" | "=" => self.lightbox_control(Control::ZoomIn, w, cx),
            "-" => self.lightbox_control(Control::ZoomOut, w, cx),
            "0" | "1" if matches!(lightbox.image, Preview::Ready(_)) => {
                lightbox.zoom = if stroke.key == "0" {
                    Zoom::Fit
                } else {
                    Zoom::Fit.scale_at(image, area, area.map(|axis| axis / 2.), 1.)
                };
                lightbox.gesture = None;
                cx.notify();
            }
            "left" | "right" if !is_zoomed => self.lightbox_navigate(stroke.key == "right", w, cx),
            "left" | "right" | "up" | "down" if is_zoomed => {
                let delta = match stroke.key.as_str() {
                    "left" => [-48., 0.],
                    "right" => [48., 0.],
                    "up" => [0., -48.],
                    _ => [0., 48.],
                };
                lightbox.zoom = lightbox.zoom.pan(image, area, delta);
                cx.notify();
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn lightbox_press(&mut self, event: &MouseDownEvent, w: &mut Window, _: &mut Context<Self>) {
        let Some(lightbox) = &mut self.images.lightbox else {
            return;
        };
        let last = canvas_point(event.position);
        let area = canvas_size(w.viewport_size());
        let image = logical_image_size(lightbox.original_size, w.scale_factor());
        let on_image = matches!(lightbox.image, Preview::Ready(_)) && {
            let (origin, size) = lightbox.zoom.frame(image, area).rect(image, area);
            (0..2).all(|i| last[i] >= origin[i] && last[i] < origin[i] + size[i])
        };
        lightbox.gesture = Some(Gesture {
            last,
            on_image,
            moved: false,
        });
    }

    fn lightbox_drag(&mut self, event: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !event.dragging() {
            return;
        }
        let Some(lightbox) = &mut self.images.lightbox else {
            return;
        };
        let Some(gesture) = &mut lightbox.gesture else {
            return;
        };
        let next = canvas_point(event.position);
        let delta: [f32; 2] = std::array::from_fn(|i| next[i] - gesture.last[i]);
        if !gesture.moved && delta[0].hypot(delta[1]) < 4. {
            return;
        }
        gesture.moved = true;
        gesture.last = next;
        if gesture.on_image && matches!(lightbox.image, Preview::Ready(_)) {
            let area = canvas_size(w.viewport_size());
            let image = logical_image_size(lightbox.original_size, w.scale_factor());
            let updated = lightbox.zoom.pan(image, area, delta);
            if lightbox.zoom != updated {
                lightbox.zoom = updated;
                cx.notify();
            }
        }
    }

    fn lightbox_release(&mut self, event: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(lightbox) = &mut self.images.lightbox else {
            return;
        };
        let Some(gesture) = lightbox.gesture.take() else {
            return;
        };
        let anchor = canvas_point(event.position);
        if gesture.moved || (anchor[0] - gesture.last[0]).hypot(anchor[1] - gesture.last[1]) >= 4. {
            return;
        }
        if !gesture.on_image {
            self.close_lightbox(w, cx);
            return;
        }
        if matches!(lightbox.image, Preview::Ready(_)) {
            let area = canvas_size(w.viewport_size());
            let image = logical_image_size(lightbox.original_size, w.scale_factor());
            let fit = fit_scale(image, area);
            lightbox.zoom = if lightbox.zoom.frame(image, area).scale > fit {
                Zoom::Fit
            } else {
                let target = if fit < 0.9 { 1. } else { fit * 2. };
                lightbox.zoom.scale_at(image, area, anchor, target)
            };
            cx.notify();
        }
    }

    fn lightbox_wheel(&mut self, event: &ScrollWheelEvent, w: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(lightbox) = &mut self.images.lightbox else {
            return;
        };
        if !matches!(lightbox.image, Preview::Ready(_)) {
            return;
        }
        let delta = f32::from(event.delta.pixel_delta(px(45.)).y);
        if !delta.is_finite() || delta == 0. {
            return;
        }
        let area = canvas_size(w.viewport_size());
        let image = logical_image_size(lightbox.original_size, w.scale_factor());
        let scale = lightbox.zoom.frame(image, area).scale;
        let factor = wheel_zoom_factor(delta);
        lightbox.zoom = lightbox.zoom.scale_at(
            image,
            area,
            canvas_point(event.position),
            (scale * factor).min(MAX_SCALE),
        );
        lightbox.gesture = None;
        cx.notify();
    }

    fn current_gallery(&self, lightbox: &Lightbox) -> Option<(Vec<ImageKey>, usize)> {
        let keys = self.images.gallery(&lightbox.key.peer);
        let current = keys
            .binary_search_by(|key| key.cursor.cmp(&lightbox.key.cursor))
            .ok()?;
        Some((keys, current))
    }

    pub(super) fn film_demand(&self) -> Vec<ImageKey> {
        let Some((keys, current)) = self
            .images
            .lightbox
            .as_ref()
            .and_then(|lightbox| self.current_gallery(lightbox))
        else {
            return Vec::new();
        };
        let mut indexes: Vec<_> = film_window(current, keys.len()).collect();
        indexes.sort_unstable_by_key(|index| (index.abs_diff(current), *index));
        indexes
            .into_iter()
            .map(|index| keys[index].clone())
            .collect()
    }

    fn filmstrip(
        &self,
        lightbox: &Lightbox,
        keys: &[ImageKey],
        current: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let window = film_window(current, keys.len());
        div()
            .h(px(STRIP))
            .flex_shrink_0()
            .relative()
            .overflow_hidden()
            .border_t_1()
            .border_color(rgb(0x2b2e38))
            .bg(rgb(0x101115))
            .child(
                div()
                    .absolute()
                    .left(px(film_left(width, current, window.start)))
                    .top(px((STRIP - FILM_CELL) / 2.))
                    .flex()
                    .gap(px(FILM_GAP))
                    .children(window.map(|index| {
                        let key = &keys[index];
                        let active = index == current;
                        let content = match self.images.state(key) {
                            Preview::Ready(image) => img(image.clone())
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .into_any_element(),
                            Preview::Loading => div().text_xs().child("…").into_any_element(),
                            Preview::Unavailable => div().text_xs().child("—").into_any_element(),
                        };
                        div()
                            .id(SharedString::from(format!(
                                "film-{}-{}-{}",
                                key.cursor.0, key.cursor.1, key.cursor.2
                            )))
                            .size(px(FILM_CELL))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .rounded_md()
                            .border_2()
                            .border_color(rgb(if active { 0xadc5ff } else { 0x353944 }))
                            .bg(rgb(0x22242c))
                            .text_color(rgb(0xd0d1d8))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(content)
                            .when(!active && lightbox.can_navigate(), |tile| {
                                let key = key.clone();
                                tile.cursor_pointer()
                                    .hover(|tile| tile.border_color(rgb(0x7789af)))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        if this
                                            .images
                                            .lightbox
                                            .as_ref()
                                            .is_some_and(Lightbox::can_navigate)
                                            && this.images.get(&key).is_some()
                                        {
                                            this.load_lightbox_image(key.clone(), w, cx);
                                        }
                                    }))
                            })
                    })),
            )
    }

    fn lightbox_button(
        &self,
        lightbox: &Lightbox,
        control: Control,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = match control {
            Control::ZoomOut => "lightbox-zoom-out",
            Control::ZoomIn => "lightbox-zoom-in",
            Control::Close => "lightbox-close",
            Control::Previous => "lightbox-previous",
            Control::Next => "lightbox-next",
        };
        let enabled = self.lightbox_control_enabled(lightbox, control);
        let toolbar = matches!(control, Control::ZoomOut | Control::ZoomIn | Control::Close);
        div()
            .id(id)
            .track_focus(lightbox.focus(control))
            .flex()
            .items_center()
            .justify_center()
            .h(px(34.))
            .min_w(px(34.))
            .px_3()
            .rounded_full()
            .border_1()
            .when(toolbar, |d| {
                d.border_color(transparent_black())
                    .text_color(rgb(0xb8bac3))
            })
            .when(!toolbar, |d| {
                d.border_color(rgb(0x45474f)).bg(rgb(0x292a30))
            })
            .text_sm()
            .when(toolbar, |d| d.text_lg())
            .child(control.label())
            .when(!enabled, |d| d.opacity(0.4))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(rgb(0x43454d)))
                    .focus(|d| d.border_color(rgb(0xb5c7ff)))
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.lightbox_control(control, w, cx)),
                    )
            })
    }

    pub(super) fn lightbox_view(
        &self,
        viewport: Size<Pixels>,
        display_scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let lightbox = self.images.lightbox.as_ref()?;
        let peer = self
            .selected
            .as_ref()
            .filter(|p| p.id == lightbox.key.peer)?;
        let message = self
            .history
            .iter()
            .find(|m| m.cursor() == lightbox.key.cursor);
        let caption = message.map(|m| m.text.as_str()).filter(|s| !s.is_empty());
        let timestamp = lightbox.key.cursor.0;
        let (keys, current) = self.current_gallery(lightbox)?;
        let position = format!("{} / {}", current + 1, keys.len());
        let canvas = canvas_size(viewport);
        let size = logical_image_size(lightbox.original_size, display_scale);
        let mut scale = "—".to_owned();
        let body = match &lightbox.image {
            Preview::Ready(image) => {
                let frame = lightbox.zoom.frame(size, canvas);
                scale = if frame.scale <= fit_scale(size, canvas) {
                    "Fit".to_owned()
                } else {
                    format!("{:.0}%", 100. * frame.scale)
                };
                let (origin, draw) = frame.rect(size, canvas);
                div()
                    .id("lightbox-image")
                    .absolute()
                    .left(px(origin[0]))
                    .top(px(origin[1]))
                    .w(px(draw[0]))
                    .h(px(draw[1]))
                    .cursor(if frame.can_pan(size, canvas) {
                        CursorStyle::OpenHand
                    } else {
                        CursorStyle::PointingHand
                    })
                    .child(
                        img(image.clone())
                            .size_full()
                            // The rectangle already has the original aspect ratio;
                            // a downsampled texture may have rounded dimensions.
                            .object_fit(ObjectFit::Fill),
                    )
                    .into_any_element()
            }
            _ => div()
                .text_color(rgb(0xc7c8ce))
                .child(if lightbox.loading() {
                    "Loading image…"
                } else {
                    "Image unavailable"
                })
                .into_any_element(),
        };
        Some(
            div()
                .id("image-lightbox")
                .key_context(CONTEXT)
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .flex_col()
                .bg(rgb(0x15161a))
                .text_color(rgb(0xf4f4f6))
                .on_action(
                    cx.listener(|this, _: &NextControl, w, _| this.lightbox_focus_next(false, w)),
                )
                .on_action(
                    cx.listener(|this, _: &PreviousControl, w, _| {
                        this.lightbox_focus_next(true, w)
                    }),
                )
                .on_key_down(cx.listener(Self::lightbox_key))
                .on_mouse_move(cx.listener(Self::lightbox_drag))
                .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .h(px(HEADER))
                        .flex_shrink_0()
                        .border_b_1()
                        .border_color(rgb(0x2b2e38))
                        .bg(rgb(0x1c1e25))
                        .px_4()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(peer.name.clone()),
                                )
                                .child(div().truncate().text_xs().text_color(rgb(0xb8bac3)).child(
                                    format!(
                                        "{} · {} · {position}",
                                        view::date(timestamp),
                                        view::time(timestamp, false)
                                    ),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .flex_shrink_0()
                                .child(self.lightbox_button(lightbox, Control::ZoomOut, cx))
                                .child(
                                    div()
                                        .w(px(54.))
                                        .h(px(30.))
                                        .rounded_full()
                                        .bg(rgb(0x292a36))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_sm()
                                        .child(scale),
                                )
                                .child(self.lightbox_button(lightbox, Control::ZoomIn, cx))
                                .child(self.lightbox_button(lightbox, Control::Close, cx)),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .w(px(SIDE))
                                .flex_shrink_0()
                                .flex()
                                .justify_center()
                                .child(self.lightbox_button(lightbox, Control::Previous, cx)),
                        )
                        .child(
                            div()
                                .id("lightbox-canvas")
                                .relative()
                                .h_full()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_mouse_down(MouseButton::Left, cx.listener(Self::lightbox_press))
                                .on_mouse_up(MouseButton::Left, cx.listener(Self::lightbox_release))
                                .on_mouse_up_out(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, _| {
                                        if let Some(lightbox) = &mut this.images.lightbox {
                                            lightbox.gesture = None;
                                        }
                                    }),
                                )
                                .on_scroll_wheel(cx.listener(Self::lightbox_wheel))
                                .child(body),
                        )
                        .child(
                            div()
                                .w(px(SIDE))
                                .flex_shrink_0()
                                .flex()
                                .justify_center()
                                .child(self.lightbox_button(lightbox, Control::Next, cx)),
                        ),
                )
                .child(
                    div()
                        .h(px(CAPTION))
                        .flex_shrink_0()
                        .px_4()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .truncate()
                                .text_sm()
                                .text_color(rgb(0xd0d1d8))
                                .child(caption.unwrap_or_default().to_owned()),
                        ),
                )
                .child(self.filmstrip(lightbox, &keys, current, f32::from(viewport.width), cx)),
        )
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::{WHEEL_STEP, Zoom, logical_image_size, wheel_zoom_factor};

    #[test]
    fn actual_size_maps_image_pixels_to_device_pixels() {
        let original = [1200., 800.];
        let area = [416., 316.];
        for display_scale in [1., 1.25, 2.] {
            let logical = logical_image_size(original, display_scale);
            let frame = Zoom::Fit
                .scale_at(logical, area, [208., 158.], 1.)
                .frame(logical, area);
            assert_eq!(
                frame.rect(logical, area).1.map(|axis| axis * display_scale),
                original
            );
        }
    }

    #[test]
    fn wheel_zoom_changes_by_five_percent_per_detent() {
        assert!((wheel_zoom_factor(45.) - 1.05).abs() < f32::EPSILON);
        assert!((wheel_zoom_factor(90.) - 1.05_f32.powi(2)).abs() < f32::EPSILON);
        assert!((wheel_zoom_factor(-45.) - 1. / WHEEL_STEP).abs() < f32::EPSILON);
        assert!(wheel_zoom_factor(10.) > 1. && wheel_zoom_factor(10.) < WHEEL_STEP);
    }
}
