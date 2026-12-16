//! Frame rendering: slice one frame out of the pre-loaded sheet and
//! convert it to premultiplied BGRA for `UpdateLayeredWindow`.
//! No disk I/O here — the sheet lives in memory from startup.

use crate::avatar::Avatar;

/// Render the given state/frame to premultiplied BGRA bytes
/// (`frame_width * frame_height * 4`), optionally mirrored horizontally
/// (used when the pet walks left).
pub fn render_frame(avatar: &Avatar, state: &str, frame_index: u32, flip: bool) -> Vec<u8> {
    let mut out = Vec::new();
    render_frame_into(avatar, state, frame_index, flip, &mut out);
    out
}

/// Same as [`render_frame`] but reuses the caller's buffer (the per-tick
/// path must not allocate every frame).
pub fn render_frame_into(
    avatar: &Avatar,
    state: &str,
    frame_index: u32,
    flip: bool,
    out: &mut Vec<u8>,
) {
    let (fw, fh) = (
        avatar.frame_width() as usize,
        avatar.frame_height() as usize,
    );
    render_frame_scaled(avatar, state, frame_index, flip, fw, fh, out);
}

/// Render a frame scaled to `out_w`×`out_h` (nearest-neighbour; used to
/// draw the companion cat smaller than the dog).
#[allow(clippy::too_many_arguments)]
pub fn render_frame_scaled(
    avatar: &Avatar,
    state: &str,
    frame_index: u32,
    flip: bool,
    out_w: usize,
    out_h: usize,
    out: &mut Vec<u8>,
) {
    debug_assert_eq!(
        avatar.rgba.len(),
        (avatar.width * avatar.height * 4) as usize,
        "decoded sheet buffer size mismatch"
    );
    let fw = avatar.frame_width() as usize;
    let fh = avatar.frame_height() as usize;
    let spec = avatar.spec_for(state);
    let col = (frame_index % spec.frames.max(1)) as usize;
    let row = spec.row as usize;

    out.clear();
    out.resize(out_w * out_h * 4, 0);
    for y in 0..out_h {
        for x in 0..out_w {
            let src_y = (y * fh) / out_h.max(1);
            let mut src_x = (x * fw) / out_w.max(1);
            if flip {
                src_x = fw - 1 - src_x;
            }
            let sx = col * fw + src_x;
            let sy = row * fh + src_y;
            let i = (sy * avatar.width as usize + sx) * 4;
            let (r, g, b, a) = (
                avatar.rgba[i],
                avatar.rgba[i + 1],
                avatar.rgba[i + 2],
                avatar.rgba[i + 3],
            );
            let o = (y * out_w + x) * 4;
            out[o] = premultiply(b, a);
            out[o + 1] = premultiply(g, a);
            out[o + 2] = premultiply(r, a);
            out[o + 3] = a;
        }
    }
}

fn premultiply(c: u8, a: u8) -> u8 {
    ((c as u32 * a as u32 + 127) / 255) as u8
}

/// Alpha of pixel (x, y) in a rendered premultiplied frame (0 if outside).
pub fn frame_alpha(frame: &[u8], frame_w: u32, x: i32, y: i32) -> u8 {
    if x < 0 || y < 0 || x as u32 >= frame_w {
        return 0;
    }
    let i = ((y as usize) * (frame_w as usize) + x as usize) * 4 + 3;
    frame.get(i).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::{Manifest, StateSpec};
    use std::collections::BTreeMap;

    fn tiny_avatar() -> Avatar {
        // 4x1 sheet = two 2x1 frames; row 0: red-ish then green-ish.
        let mut states = BTreeMap::new();
        states.insert("idle".into(), StateSpec { row: 0, frames: 2 });
        states.insert("walk".into(), StateSpec { row: 0, frames: 2 });
        Avatar {
            manifest: Manifest {
                name: "Tiny".into(),
                frame_width: 2,
                frame_height: 1,
                fps: 10,
                sprite_sheet: "tiny.png".into(),
                states,
            },
            rgba: vec![
                255, 0, 0, 255, // frame0 px0 opaque red (RGBA)
                0, 255, 0, 128, // frame0 px1 half green
                0, 0, 255, 255, // frame1 px0 blue
                255, 255, 255, 0, // frame1 px1 transparent white
            ],
            width: 4,
            height: 1,
        }
    }

    #[test]
    fn renders_bgra_premultiplied() {
        let a = tiny_avatar();
        let f = render_frame(&a, "idle", 0, false);
        // px0: opaque red -> BGRA (0,0,255,255)
        assert_eq!(&f[0..4], &[0, 0, 255, 255]);
        // px1: half-alpha green -> G premultiplied to ~128
        assert_eq!(f[4], 0);
        assert!((127..=129).contains(&f[5]), "green premult = {}", f[5]);
        assert_eq!(f[6], 0);
        assert_eq!(f[7], 128);
    }

    #[test]
    fn flip_mirrors_horizontally() {
        let a = tiny_avatar();
        let f = render_frame(&a, "idle", 0, true);
        assert_eq!(f[3], 128); // first pixel is now the half-alpha one
        assert_eq!(f[7], 255);
    }

    #[test]
    fn scaled_render_nearest_neighbour() {
        let a = tiny_avatar();
        let mut out = Vec::new();
        render_frame_scaled(&a, "idle", 0, false, 4, 1, &mut out);
        assert_eq!(out.len(), 16);
        // Downscale source is 2px wide -> 4px wide: px0,px0,px1,px1.
        assert_eq!(&out[0..4], &[0, 0, 255, 255]); // red
        assert_eq!(&out[4..8], &[0, 0, 255, 255]); // red again
        assert_eq!(out[8], 0); // green (premultiplied G=0 in B channel)
        assert_eq!(out[11], 128); // alpha of px1
        assert_eq!(out[15], 128);
        // Upscale 2x: each source pixel doubles.
        let mut up = Vec::new();
        render_frame_scaled(&a, "idle", 1, false, 4, 1, &mut up);
        assert_eq!(&up[0..4], &[255, 0, 0, 255]); // blue px0 -> BGRA
    }

    #[test]
    fn frame_index_wraps_and_alpha_lookup() {
        let a = tiny_avatar();
        let f1 = render_frame(&a, "idle", 1, false);
        let f3 = render_frame(&a, "idle", 3, false); // wraps to frame 1
        assert_eq!(f1, f3);
        assert_eq!(frame_alpha(&f1, 2, 0, 0), 255);
        assert_eq!(frame_alpha(&f1, 2, 1, 0), 0);
        assert_eq!(frame_alpha(&f1, 2, 9, 0), 0);
        assert_eq!(frame_alpha(&f1, 2, -1, 0), 0);
    }
}
