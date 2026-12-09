use super::{ChatLayout, Client, lightbox::Lightbox};
use crate::{
    media,
    model::{AttachmentKind, Cursor},
};
use gpui::{Context, RenderImage, Window};
use std::{collections::VecDeque, sync::Arc};

const MAX_IMAGE_REFS: usize = 64;
// Each preview is at most 480 × 480 BGRA pixels (under 15 MiB total).
const MAX_THUMBNAILS: usize = 16;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ImageKey {
    pub(super) peer: String,
    pub(super) cursor: Cursor,
}

impl ImageKey {
    pub(super) fn new(peer: &str, cursor: Cursor) -> Self {
        Self {
            peer: peer.into(),
            cursor,
        }
    }
}

pub(super) enum Preview {
    Loading,
    Ready(Arc<RenderImage>),
    Unavailable,
}

struct Reference {
    key: ImageKey,
    image: media::ImageRef,
    revision: u64,
    preview: Option<Preview>,
}

pub(super) struct ImagePreviews {
    pub(super) enabled: bool,
    refs: VecDeque<Reference>,
    ready: VecDeque<ImageKey>,
    demand: Vec<ImageKey>,
    revision: u64,
    pub(super) lightbox: Option<Lightbox>,
    // A deleted message or account switch can invalidate a request, but there is
    // still at most one worker until that request exits.
    pub(super) busy: bool,
}

impl ImagePreviews {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            refs: VecDeque::new(),
            ready: VecDeque::new(),
            demand: Vec::new(),
            revision: 0,
            lightbox: None,
            busy: false,
        }
    }

    pub(super) fn get(&self, key: &ImageKey) -> Option<&media::ImageRef> {
        self.entry(key).map(|entry| &entry.image)
    }

    fn entry(&self, key: &ImageKey) -> Option<&Reference> {
        self.refs.iter().find(|entry| entry.key == *key)
    }

    pub(super) fn remember(
        &mut self,
        key: ImageKey,
        image: media::ImageRef,
        w: &mut Window,
    ) -> Option<ImageKey> {
        if !self.enabled {
            return None;
        }
        let evicted = if let Some(index) = self.refs.iter().position(|entry| entry.key == key) {
            let entry = &mut self.refs[index];
            if entry.image == image {
                // A valid replay can restore a cache file that was missing earlier.
                if matches!(entry.preview, Some(Preview::Unavailable)) {
                    entry.preview = None;
                }
                return None;
            }
            self.refs.remove(index)
        } else if self.refs.len() == MAX_IMAGE_REFS {
            self.refs.pop_front()
        } else {
            None
        };
        self.revision = self.revision.wrapping_add(1);
        self.refs.push_back(Reference {
            key,
            image,
            revision: self.revision,
            preview: None,
        });
        evicted.map(|mut entry| {
            self.retire(&mut entry, w);
            entry.key
        })
    }

    fn retire(&mut self, entry: &mut Reference, w: &Window) {
        self.ready.retain(|key| *key != entry.key);
        self.demand.retain(|key| *key != entry.key);
        if let Some(Preview::Ready(image)) = entry.preview.take() {
            retire_image(w, image);
        }
    }

    pub(super) fn forget(&mut self, key: &ImageKey, w: &mut Window) {
        if let Some(index) = self.refs.iter().position(|entry| entry.key == *key)
            && let Some(mut entry) = self.refs.remove(index)
        {
            self.retire(&mut entry, w);
        }
    }

    pub(super) fn clear(&mut self, w: &mut Window) {
        while let Some(mut entry) = self.refs.pop_front() {
            self.retire(&mut entry, w);
        }
        self.demand.clear();
        if let Some(mut lightbox) = self.lightbox.take() {
            lightbox.drop_image(w);
            w.blur();
        }
    }

    pub(super) fn state(&self, key: &ImageKey) -> &Preview {
        match self.entry(key) {
            Some(entry) => entry.preview.as_ref().unwrap_or(&Preview::Loading),
            None => &Preview::Unavailable,
        }
    }

    fn next_preview(&self) -> Option<&Reference> {
        self.demand
            .iter()
            .find_map(|key| self.entry(key).filter(|entry| entry.preview.is_none()))
    }

    // Keep the images requested by the current viewport warm, and otherwise
    // evict in decode order. A job that has scrolled out of view cannot displace
    // a viewport full of warm thumbnails.
    fn finish_preview(
        &mut self,
        key: &ImageKey,
        revision: u64,
        image: Option<Arc<RenderImage>>,
    ) -> Option<Arc<RenderImage>> {
        let Some(index) = self
            .refs
            .iter()
            .position(|entry| entry.key == *key && entry.revision == revision)
        else {
            return None;
        };
        let Some(image) = image else {
            self.refs[index].preview = Some(Preview::Unavailable);
            return None;
        };
        let retired = if self.ready.len() == MAX_THUMBNAILS {
            let evict = self.ready.iter().position(|key| !self.demand.contains(key));
            let Some(evict) = evict else {
                return None;
            };
            let evicted = self.ready.remove(evict).expect("cached thumbnail index");
            let entry = self
                .refs
                .iter_mut()
                .find(|entry| entry.key == evicted)
                .expect("cached thumbnail reference");
            match entry.preview.take() {
                Some(Preview::Ready(image)) => Some(image),
                _ => None,
            }
        } else {
            None
        };
        self.refs[index].preview = Some(Preview::Ready(image));
        self.ready.push_back(key.clone());
        retired
    }

    pub(super) fn neighbor(&self, key: &ImageKey, next: bool) -> Option<ImageKey> {
        let peers = self
            .refs
            .iter()
            .map(|entry| &entry.key)
            .filter(|item| item.peer == key.peer);
        if next {
            peers
                .filter(|item| item.cursor > key.cursor)
                .min_by_key(|item| &item.cursor)
                .cloned()
        } else {
            peers
                .filter(|item| item.cursor < key.cursor)
                .max_by_key(|item| &item.cursor)
                .cloned()
        }
    }

    pub(super) fn gallery(&self, peer: &str) -> Vec<ImageKey> {
        let mut keys: Vec<_> = self
            .refs
            .iter()
            .filter(|entry| entry.key.peer == peer)
            .map(|entry| entry.key.clone())
            .collect();
        keys.sort_unstable_by(|a, b| a.cursor.cmp(&b.cursor));
        keys
    }

    pub(super) fn clear_demand(&mut self) {
        self.demand.clear();
    }
}

impl Client {
    pub(super) fn restore_recent_images(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.images.enabled {
            return;
        }
        let (Some(account), Some(peer)) = (&self.account, &self.selected) else {
            return;
        };
        let peer = peer.id.clone();
        let handles = match self
            .store
            .recent_image_handles(&account.key, &peer, MAX_IMAGE_REFS)
        {
            Ok(handles) => handles,
            Err(_) => {
                eprintln!("Could not restore saved image references.");
                return;
            }
        };
        for (cursor, handle) in handles.into_iter().rev() {
            self.restore_image_ref(ImageKey::new(&peer, cursor), handle, w, cx);
        }
    }

    fn restore_image_ref(
        &mut self,
        key: ImageKey,
        handle: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.images.get(&key).is_none()
            && let Some(reference) = media::ImageRef::from_cache_handle(handle)
            && let Some(evicted) = self.images.remember(key, reference, w)
        {
            self.invalidate_image(&evicted, w, cx);
        }
    }

    pub(super) fn track_inline_images(
        &self,
        transcript: gpui::Div,
        peer: &str,
        cx: &Context<Self>,
    ) -> gpui::Div {
        if !self.images.enabled || self.images.lightbox.is_some() {
            return transcript;
        }
        if self.history.is_empty() && self.images.demand.is_empty() {
            return transcript;
        }
        let peer = peer.to_owned();
        let scroll = self.scroll.clone();
        let weak = cx.weak_entity();
        // Div provides fresh scroll bounds here, including wheel/resize and a
        // queued scroll-to-bottom. Start work out of the draw, after prepaint.
        transcript.on_children_prepainted(move |_, w, cx| {
            let viewport = scroll.bounds();
            let offset = scroll.offset().y;
            let demand = weak
                .read_with(cx, |this, _| {
                    if !this
                        .selected
                        .as_ref()
                        .is_some_and(|selected| selected.id == peer)
                    {
                        return None;
                    }
                    let prefix = usize::from(this.more);
                    let demand: Vec<_> = (scroll.top_item().max(prefix)..=scroll.bottom_item())
                        .rev()
                        .filter_map(|index| {
                            let message = this.history.get(index - prefix)?;
                            let row = scroll.bounds_for_item(index)?;
                            (message.attachment == Some(AttachmentKind::Image)
                                && row.top() + offset < viewport.bottom()
                                && row.bottom() + offset > viewport.top())
                            .then(|| ImageKey::new(&peer, message.cursor()))
                        })
                        .take(MAX_THUMBNAILS)
                        .collect();
                    (demand != this.images.demand
                        || (!this.images.busy && this.images.next_preview().is_some()))
                    .then_some(demand)
                })
                .ok()
                .flatten();
            if let Some(demand) = demand {
                let weak = weak.clone();
                let peer = peer.clone();
                w.defer(cx, move |w, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if this
                            .selected
                            .as_ref()
                            .is_some_and(|selected| selected.id == peer)
                            && this.conversation_visible(ChatLayout::for_width(
                                w.viewport_size().width,
                            ))
                        {
                            let account = this.account.as_ref().map(|account| account.key.clone());
                            if let Some(account) = account {
                                // Older images may have fallen out of the bounded gallery.
                                // Look up only newly visible rows that aren't in memory.
                                for key in demand.iter().rev() {
                                    if !this.images.demand.contains(key)
                                        && this.images.get(key).is_none()
                                    {
                                        match this.store.image_handle(
                                            &account,
                                            &key.peer,
                                            &key.cursor,
                                        ) {
                                            Ok(Some(handle)) => {
                                                this.restore_image_ref(key.clone(), handle, w, cx)
                                            }
                                            Err(_) => eprintln!(
                                                "Could not restore saved image references."
                                            ),
                                            Ok(None) => {}
                                        }
                                    }
                                }
                            }
                            this.images.demand = demand;
                            this.pump_images(w, cx);
                        }
                    });
                });
            }
        })
    }

    pub(super) fn pump_images(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.images.lightbox.is_some() {
            self.images.demand = self.film_demand();
        }
        if self.images.busy {
            return;
        }
        if self.images.lightbox.as_ref().is_some_and(Lightbox::loading) {
            self.start_lightbox_decode(w, cx);
            return;
        }
        if self.images.lightbox.is_none()
            && !self.conversation_visible(ChatLayout::for_width(w.viewport_size().width))
        {
            return;
        }
        let (Some(account), Some(entry)) = (&self.account, self.images.next_preview()) else {
            return;
        };
        if !self
            .selected
            .as_ref()
            .is_some_and(|peer| peer.id == entry.key.peer)
        {
            return;
        }
        let (key, revision, reference) = (entry.key.clone(), entry.revision, entry.image.clone());
        let account = account.key.clone();
        let path = self.paths.data.clone();
        self.images.busy = true;
        let worker = cx.background_executor().spawn(async move {
            media::load_preview(&path, &account, &reference)
                .ok()
                .map(render_image)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let loaded = worker.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.images.busy = false;
                if let Some(retired) = this.images.finish_preview(&key, revision, loaded) {
                    retire_image(w, retired);
                }
                cx.notify();
                this.pump_images(w, cx);
            });
        })
        .detach();
    }
}

pub(super) fn render_image(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2); // GPUI RenderImage uses BGRA.
    }
    Arc::new(RenderImage::new([image::Frame::new(pixels)]))
}

pub(super) fn retire_image(w: &Window, image: Arc<RenderImage>) {
    // In pinned GPUI, frame callbacks run before drawing. The first draw
    // without this image also waits for the previous Blade submission. Don't
    // remove its atlas tile until that draw has had a chance to finish.
    w.on_next_frame(move |w, _| {
        w.refresh();
        w.on_next_frame(move |w, _| {
            let _ = w.drop_image(image);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::fixtures::HANDLE;
    use serde_json::json;

    fn with_refs(count: usize) -> (ImagePreviews, Vec<ImageKey>) {
        let mut previews = ImagePreviews::new(true);
        let image = media::ImageRef::from_wire(
            &json!({"sgiCacheHandle": HANDLE, "size": 16, "contentType": "image/png"}),
        )
        .unwrap();
        let keys: Vec<_> = (0..count)
            .map(|i| ImageKey::new("peer", (i as i64, false, "sender".into())))
            .collect();
        for (i, key) in keys.iter().enumerate() {
            previews.refs.push_back(Reference {
                key: key.clone(),
                image: image.clone(),
                revision: i as u64,
                preview: None,
            });
        }
        (previews, keys)
    }

    fn pixels() -> Arc<RenderImage> {
        render_image(image::RgbaImage::new(1, 1))
    }

    #[test]
    fn preview_cache_protects_visible_images_and_stays_bounded() {
        let (mut previews, keys) = with_refs(MAX_THUMBNAILS + 1);
        previews.demand = keys[..MAX_THUMBNAILS].iter().rev().cloned().collect();
        assert!(previews.next_preview().unwrap().key == keys[MAX_THUMBNAILS - 1]);
        for (i, key) in keys[..MAX_THUMBNAILS].iter().enumerate() {
            assert!(
                previews
                    .finish_preview(key, i as u64, Some(pixels()))
                    .is_none()
            );
        }
        let fresh = keys.last().unwrap();
        assert!(previews.next_preview().is_none());
        assert!(
            previews
                .finish_preview(fresh, MAX_THUMBNAILS as u64, Some(pixels()))
                .is_none()
        );
        assert!(matches!(previews.state(fresh), Preview::Loading));

        previews.demand = vec![fresh.clone(), keys[0].clone()];
        assert!(previews.next_preview().unwrap().key == *fresh);
        assert!(
            previews
                .finish_preview(fresh, MAX_THUMBNAILS as u64, Some(pixels()))
                .is_some()
        );
        assert_eq!(previews.ready.len(), MAX_THUMBNAILS);
        assert!(matches!(previews.state(&keys[0]), Preview::Ready(_)));
        assert!(matches!(previews.state(&keys[1]), Preview::Loading));
        assert!(matches!(previews.state(fresh), Preview::Ready(_)));
    }

    #[test]
    fn stale_decode_cannot_replace_a_replayed_or_deleted_thumbnail() {
        let (mut previews, keys) = with_refs(1);
        let key = &keys[0];
        previews.refs[0].revision = 1;
        previews.finish_preview(key, 0, Some(pixels()));
        assert!(matches!(previews.state(key), Preview::Loading));
        previews.finish_preview(key, 1, None);
        assert!(matches!(previews.state(key), Preview::Unavailable));
        previews.refs.clear();
        previews.finish_preview(key, 1, Some(pixels()));
        assert!(matches!(previews.state(key), Preview::Unavailable));
        assert!(previews.ready.is_empty());
    }

    #[test]
    fn gallery_is_conversation_scoped_and_sorted_by_message_cursor() {
        let (mut previews, keys) = with_refs(3);
        previews.refs.swap(0, 2);
        let image = previews.refs[0].image.clone();
        previews.refs.push_front(Reference {
            key: ImageKey::new("another conversation", keys[1].cursor.clone()),
            image,
            revision: 3,
            preview: None,
        });
        assert!(previews.gallery("peer") == keys);
        assert!(previews.neighbor(&keys[1], false).as_ref() == Some(&keys[0]));
        assert!(previews.neighbor(&keys[1], true).as_ref() == Some(&keys[2]));
    }
}
