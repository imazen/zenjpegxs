//! Mct.c: inverse Star-Tetrix with reflected CFA coordinate access.
use crate::{
    error::{Error, Result},
    header::HeaderDynamic,
};
use alloc::vec::Vec;
fn access(
    p: &[Vec<i32>; 4],
    c: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    mut rx: i32,
    mut ry: i32,
    cf: u8,
    ct: usize,
) -> i32 {
    const DISPLACEMENT: [[(i32, i32); 4]; 2] = [
        [(0, 1), (1, 1), (0, 0), (1, 0)],
        [(1, 1), (0, 1), (1, 0), (0, 0)],
    ];
    const INDEX: [[[usize; 2]; 2]; 2] = [[[2, 0], [3, 1]], [[3, 1], [2, 0]]];
    let (dx, dy) = DISPLACEMENT[ct][c];
    if 2 * x + rx + dx < 0 || 2 * x + rx + dx >= 2 * w {
        rx = -rx;
    }
    if (cf == 3 && (ry + dy < 0 || ry + dy > 1)) || 2 * y + ry + dy < 0 || 2 * y + ry + dy >= 2 * h
    {
        ry = -ry;
    }
    let xx = (2 * x + rx + dx) / 2;
    let yy = (2 * y + ry + dy) / 2;
    let ci = INDEX[ct][((2 + rx + dx) % 2) as usize][((2 + ry + dy) % 2) as usize];
    p[ci][(yy * w + xx) as usize]
}
pub(crate) fn inverse_star(
    p: &mut [Vec<i32>; 4],
    w: usize,
    h: usize,
    d: &HeaderDynamic,
) -> Result<()> {
    if d.cf_e1 >= 31 || d.cf_e2 >= 31 || w == 0 || h == 0 || p.iter().any(|p| p.len() < w * h) {
        return crate::error::located(Error::InvalidBitstream);
    }
    let ct = if d.xcrg[1] == 32768 && d.ycrg[1] == 0 && d.xcrg[2] == 0 && d.ycrg[2] == 32768 {
        0
    } else {
        1
    };
    for stage in 0..4 {
        for y in 0..h {
            for x in 0..w {
                let at = y * w + x;
                let get = |c, rx, ry| {
                    access(
                        p, c, x as i32, y as i32, w as i32, h as i32, rx, ry, d.cf, ct,
                    )
                };
                match stage {
                    0 | 1 => {
                        let c = if stage == 0 { 0 } else { 3 };
                        let sum = get(c, -1, -1)
                            .wrapping_add(get(c, 1, -1))
                            .wrapping_add(get(c, -1, 1))
                            .wrapping_add(get(c, 1, 1));
                        if stage == 0 {
                            p[c][at] = p[c][at].wrapping_sub(sum >> 3);
                        } else {
                            p[c][at] = p[c][at].wrapping_add(sum >> 2);
                        }
                    }
                    2 => {
                        let b = get(0, -1, 0).wrapping_add(get(0, 1, 0));
                        let r = get(0, 0, -1).wrapping_add(get(0, 0, 1));
                        let delta = b
                            .wrapping_shl(d.cf_e2 as u32)
                            .wrapping_add(r.wrapping_shl(d.cf_e1 as u32))
                            >> 3;
                        p[0][at] = p[0][at].wrapping_sub(delta);
                        let get = |rx, ry| {
                            access(
                                p, 3, x as i32, y as i32, w as i32, h as i32, rx, ry, d.cf, ct,
                            )
                        };
                        let b = get(0, -1).wrapping_add(get(0, 1));
                        let r = get(-1, 0).wrapping_add(get(1, 0));
                        let delta = b
                            .wrapping_shl(d.cf_e2 as u32)
                            .wrapping_add(r.wrapping_shl(d.cf_e1 as u32))
                            >> 3;
                        p[3][at] = p[3][at].wrapping_sub(delta);
                    }
                    _ => {
                        for c in [1, 2] {
                            let get = |rx, ry| {
                                access(
                                    p, c, x as i32, y as i32, w as i32, h as i32, rx, ry, d.cf, ct,
                                )
                            };
                            let sum = get(-1, 0)
                                .wrapping_add(get(1, 0))
                                .wrapping_add(get(0, -1))
                                .wrapping_add(get(0, 1));
                            p[c][at] = p[c][at].wrapping_add(sum >> 2);
                        }
                    }
                }
            }
        }
    }
    p.swap(0, 2);
    p.swap(1, 3);
    Ok(())
}
