//! Squarified treemap layout (Bruls, Huizing and van Wijk).

use crate::tree::{Key, Node};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const HEADER: f32 = 20.;
const PADDING: f32 = 2.;
/// Groups smaller than this are drawn as one tile.
const MIN_GROUP: (f32, f32) = (56., 48.);

pub struct Tile<'a> {
    pub rect: Rect,
    pub node: &'a Node,
    pub depth: usize,
    /// The node's children are drawn on top of it.
    pub open: bool,
    /// The top-level group that this tile belongs to, if any.
    pub group: Option<&'a Key>,
}

/// Lays out everything below `root`. Groups come before their contents.
pub fn tiles(root: &Node, area: Rect) -> Vec<Tile<'_>> {
    let mut out = Vec::new();
    place(root, area, 0, None, &mut out);
    out
}

fn place<'a>(
    parent: &'a Node,
    area: Rect,
    depth: usize,
    group: Option<&'a Key>,
    out: &mut Vec<Tile<'a>>,
) {
    let values: Vec<f64> = parent.children.iter().map(|c| c.value as f64).collect();
    for (node, rect) in parent.children.iter().zip(squarify(&values, area)) {
        // Too small to see or point at.
        if rect.w < 1. || rect.h < 1. {
            continue;
        }
        let is_group = !node.children.is_empty();
        let group = group.or(is_group.then_some(&node.key));
        let open = is_group && rect.w >= MIN_GROUP.0 && rect.h >= MIN_GROUP.1;
        out.push(Tile {
            rect,
            node,
            depth,
            open,
            group,
        });
        if open {
            let inner = Rect {
                x: rect.x + PADDING,
                y: rect.y + HEADER,
                w: rect.w - PADDING * 2.,
                h: rect.h - HEADER - PADDING,
            };
            place(node, inner, depth + 1, group, out);
        }
    }
}

/// Divides `area` in proportion to `values`, keeping the parts close to square.
/// Works best when the values are roughly in descending order.
pub fn squarify(values: &[f64], area: Rect) -> Vec<Rect> {
    let total: f64 = values.iter().sum();
    let empty = Rect {
        w: 0.,
        h: 0.,
        ..area
    };
    let mut out = Vec::with_capacity(values.len());
    if total <= 0. || area.w <= 0. || area.h <= 0. {
        out.resize(values.len(), empty);
        return out;
    }
    let scale = area.w as f64 * area.h as f64 / total;
    // f64 throughout, so that rounding doesn't build up over many rows.
    let (mut x, mut y) = (area.x as f64, area.y as f64);
    let (mut w, mut h) = (area.w as f64, area.h as f64);
    let mut rest = values;
    while !rest.is_empty() {
        let side = w.min(h);
        let (mut len, mut sum, mut worst) = (0, 0., f64::INFINITY);
        let (mut min, mut max) = (f64::INFINITY, 0f64);
        for value in rest {
            let part = value * scale;
            let (new_min, new_max, new_sum) = (min.min(part), max.max(part), sum + part);
            let ratio = if new_min > 0. && side > 0. {
                let (side2, sum2) = (side * side, new_sum * new_sum);
                (side2 * new_max / sum2).max(sum2 / (side2 * new_min))
            } else {
                f64::INFINITY
            };
            if len > 0 && ratio > worst {
                break;
            }
            (min, max, sum, worst) = (new_min, new_max, new_sum, ratio);
            len += 1;
        }
        let thickness = if side > 0. { sum / side } else { 0. };
        let mut offset = 0.;
        for value in &rest[..len] {
            let length = if sum > 0. {
                side * value * scale / sum
            } else {
                0.
            };
            let (rx, ry, rw, rh) = if w >= h {
                (x, y + offset, thickness, length)
            } else {
                (x + offset, y, length, thickness)
            };
            out.push(Rect {
                x: rx as f32,
                y: ry as f32,
                w: rw as f32,
                h: rh as f32,
            });
            offset += length;
        }
        if w >= h {
            x += thickness;
            w = (w - thickness).max(0.);
        } else {
            y += thickness;
            h = (h - thickness).max(0.);
        }
        rest = &rest[len..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 10.,
        y: 20.,
        w: 600.,
        h: 400.,
    };

    fn check(values: &[f64]) -> Vec<Rect> {
        let rects = squarify(values, AREA);
        assert_eq!(rects.len(), values.len());
        let total: f64 = values.iter().sum();
        for (r, v) in rects.iter().zip(values) {
            let expected = v / total * 240_000.;
            let area = r.w as f64 * r.h as f64;
            assert!((area - expected).abs() < 1., "{r:?}: {area} != {expected}");
            assert!(r.x >= AREA.x - 0.01 && r.y >= AREA.y - 0.01, "{r:?}");
            assert!(r.x + r.w <= AREA.x + AREA.w + 0.01, "{r:?}");
            assert!(r.y + r.h <= AREA.y + AREA.h + 0.01, "{r:?}");
        }
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let dx = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
                let dy = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
                assert!(dx < 0.01 || dy < 0.01, "{a:?} overlaps {b:?}");
            }
        }
        rects
    }

    #[test]
    fn matches_the_published_example() {
        let rects = check(&[6., 6., 4., 3., 2., 2., 1.]);
        // The first two values share the first column, as in the paper.
        assert_eq!((rects[0].w, rects[0].h), (300., 200.));
        assert_eq!((rects[1].x, rects[1].y), (10., 220.));
    }

    #[test]
    fn fills_the_area_without_overlap() {
        check(&[1.]);
        check(&[5.; 37]);
        // Unsorted, across five orders of magnitude.
        let values: Vec<f64> = (0..400)
            .map(|i| 1e5 / (1. + (i ^ 5) as f64).powi(2))
            .collect();
        check(&values);
    }

    #[test]
    fn handles_zero_and_empty_input() {
        assert!(squarify(&[], AREA).is_empty());
        assert_eq!(squarify(&[0., 0.], AREA).len(), 2);
        let rects = squarify(&[3., 0., 0.], AREA);
        assert_eq!((rects[0].w, rects[0].h), (600., 400.));
        assert!(rects.iter().all(|r| r.w.is_finite() && r.h.is_finite()));
    }
}
