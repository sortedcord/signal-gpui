// SPDX-License-Identifier: MIT
// Portions adapted from Sh Images v0.1.0 (Adrián Quirós), crates/sh-core/src/transform.rs
// and crates/sh-app/src/filmstrip.rs. See docs/licenses/sh-images-MIT.txt.

pub(super) const MAX_SCALE: f32 = 8.;
pub(super) const FILM_CELL: f32 = 56.;
pub(super) const FILM_GAP: f32 = 8.;
const FILM_RADIUS: usize = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Zoom {
    #[default]
    Fit,
    Scaled(Frame),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Frame {
    pub(super) scale: f32,
    // Translation relative to a centered image, in canvas pixels.
    shift: [f32; 2],
}

impl Frame {
    pub(super) fn rect(self, image: [f32; 2], area: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let size = image.map(|axis| axis * self.scale);
        let origin = std::array::from_fn(|i| (area[i] - size[i]) / 2. + self.shift[i]);
        (origin, size)
    }

    pub(super) fn can_pan(self, image: [f32; 2], area: [f32; 2]) -> bool {
        (0..2).any(|i| image[i] * self.scale > area[i])
    }

    fn clamp(self, image: [f32; 2], area: [f32; 2]) -> Self {
        Self {
            shift: std::array::from_fn(|i| {
                let edge = ((image[i] * self.scale - area[i]) / 2.).max(0.);
                self.shift[i].clamp(-edge, edge)
            }),
            ..self
        }
    }
}

pub(super) fn fit_scale(image: [f32; 2], area: [f32; 2]) -> f32 {
    ((area[0] - 16.).max(1.) / image[0])
        .min((area[1] - 16.).max(1.) / image[1])
        .min(1.)
}

impl Zoom {
    pub(super) fn frame(self, image: [f32; 2], area: [f32; 2]) -> Frame {
        let fit = fit_scale(image, area);
        match self {
            Self::Scaled(frame) if frame.scale > fit => frame.clamp(image, area),
            _ => Frame {
                scale: fit,
                shift: [0.; 2],
            },
        }
    }

    pub(super) fn scale_at(
        self,
        image: [f32; 2],
        area: [f32; 2],
        anchor: [f32; 2],
        target: f32,
    ) -> Self {
        if target <= fit_scale(image, area) {
            return Self::Fit;
        }
        let old = self.frame(image, area);
        let scale = target.min(MAX_SCALE);
        let shift = std::array::from_fn(|i| {
            // Preserve the same image point under the pointer unless an edge clamps it.
            let centered = anchor[i] - area[i] / 2.;
            centered - (centered - old.shift[i]) * scale / old.scale
        });
        Self::Scaled(Frame { scale, shift }.clamp(image, area))
    }

    pub(super) fn pan(self, image: [f32; 2], area: [f32; 2], delta: [f32; 2]) -> Self {
        let frame = self.frame(image, area);
        if !frame.can_pan(image, area) {
            return self;
        }
        Self::Scaled(
            Frame {
                shift: std::array::from_fn(|i| frame.shift[i] + delta[i]),
                ..frame
            }
            .clamp(image, area),
        )
    }
}

// A bounded window centered on the active image, without independent scroll state.
pub(super) fn film_window(current: usize, len: usize) -> std::ops::Range<usize> {
    if len == 0 {
        return 0..0;
    }
    let current = current.min(len - 1);
    current.saturating_sub(FILM_RADIUS)..(current + FILM_RADIUS + 1).min(len)
}

pub(super) fn film_left(width: f32, current: usize, start: usize) -> f32 {
    width / 2. - (current - start) as f32 * (FILM_CELL + FILM_GAP) - FILM_CELL / 2.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_and_actual_size_do_not_upscale_small_images_or_overshoot_limits() {
        let (small, large, area) = ([100., 50.], [1200., 600.], [616., 316.]);
        assert_eq!(fit_scale(small, area), 1.);
        assert_eq!(fit_scale(large, area), 0.5);
        let actual = Zoom::Fit.scale_at(large, area, [308., 158.], 1.);
        assert_eq!(actual.frame(large, area).rect(large, area).1, large);
        assert_eq!(actual.scale_at(large, area, [0.; 2], 0.1), Zoom::Fit);
        assert_eq!(
            actual
                .scale_at(large, area, [0.; 2], 20.)
                .frame(large, area)
                .scale,
            MAX_SCALE
        );
    }

    #[test]
    fn pointer_anchor_is_stable_and_drag_clamps_each_axis() {
        let (image, area, anchor) = ([1000., 200.], [516., 416.], [110., 208.]);
        let fitted = Zoom::Fit.frame(image, area);
        let zoomed = Zoom::Fit.scale_at(image, area, anchor, 1.);
        let unproject = |frame: Frame| (anchor[0] - frame.rect(image, area).0[0]) / frame.scale;
        assert_eq!(unproject(fitted), unproject(zoomed.frame(image, area)));
        let moved = zoomed.pan(image, area, [10000., -10000.]);
        assert_eq!(moved.frame(image, area).rect(image, area).0, [0., 108.]);
        assert_eq!(
            moved.frame(image, [700., 416.]).rect(image, [700., 416.]).0,
            [0., 108.]
        );
    }

    #[test]
    fn filmstrip_window_does_not_wrap_and_centers_selection() {
        assert_eq!(film_window(0, 0), 0..0);
        assert_eq!(film_window(0, 60), 0..8);
        assert_eq!(film_window(30, 60), 23..38);
        assert_eq!(film_window(59, 60), 52..60);
        let left = film_left(740., 30, 23);
        assert_eq!(left + 7. * (FILM_CELL + FILM_GAP) + FILM_CELL / 2., 370.);
    }
}
