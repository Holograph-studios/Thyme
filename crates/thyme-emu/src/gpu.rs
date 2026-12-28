//! Virtual 2D + 3D GPU (`ThymeGpu`) with MMIO command queue & Z-buffer rasterizer.

use crate::Device;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

pub const GPU_CMD_CLEAR: u32 = 1;
pub const GPU_CMD_RECT_2D: u32 = 2;
pub const GPU_CMD_TRI_3D: u32 = 3;
pub const GPU_CMD_PRESENT: u32 = 4;

pub struct ThymeGpu {
    pub width: u32,
    pub height: u32,
    pub vram: Vec<u32>,
    pub depth: Vec<f32>,
    pub frames_presented: u32,

    // MMIO registers
    color: u32,
    rect: [u32; 4],   // x, y, w, h
    verts: [[i32; 3]; 3], // 3 x (x, y, z)
    vcols: [u32; 3],  // per-vertex ARGB color
}

impl ThymeGpu {
    pub fn new(width: u32, height: u32) -> Self {
        let pixels = (width * height) as usize;
        Self {
            width,
            height,
            vram: vec![0xFF00_0000; pixels],
            depth: vec![f32::INFINITY; pixels],
            frames_presented: 0,
            color: 0xFFFF_FFFF,
            rect: [0; 4],
            verts: [[0; 3]; 3],
            vcols: [0xFFFF_FFFF; 3],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> u32 {
        if x < self.width && y < self.height {
            self.vram[(y * self.width + x) as usize]
        } else {
            0
        }
    }

    pub fn clear(&mut self, color: u32) {
        self.vram.fill(color);
        self.depth.fill(f32::INFINITY);
    }

    pub fn draw_rect_2d(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) {
        let x1 = x.saturating_add(w).min(self.width);
        let y1 = y.saturating_add(h).min(self.height);
        for py in y..y1 {
            let row = (py * self.width) as usize;
            for px in x..x1 {
                self.vram[row + px as usize] = color;
            }
        }
    }

    /// Barycentric 3D triangle rasterizer with Z-buffer depth test and RGB interpolation.
    pub fn draw_tri_3d(&mut self, v0: [i32; 3], v1: [i32; 3], v2: [i32; 3], c0: u32, c1: u32, c2: u32) {
        let min_x = v0[0].min(v1[0]).min(v2[0]).max(0) as u32;
        let max_x = v0[0].max(v1[0]).max(v2[0]).min(self.width as i32 - 1).max(0) as u32;
        let min_y = v0[1].min(v1[1]).min(v2[1]).max(0) as u32;
        let max_y = v0[1].max(v1[1]).max(v2[1]).min(self.height as i32 - 1).max(0) as u32;

        let area = edge(v0, v1, v2) as f32;
        if area.abs() < 1e-5 {
            return;
        }
        let inv_area = 1.0 / area;

        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let p = [px as i32, py as i32, 0];
                let w0 = edge(v1, v2, p) as f32 * inv_area;
                let w1 = edge(v2, v0, p) as f32 * inv_area;
                let w2 = edge(v0, v1, p) as f32 * inv_area;
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let z = w0 * v0[2] as f32 + w1 * v1[2] as f32 + w2 * v2[2] as f32;
                    let idx = (py * self.width + px) as usize;
                    if z < self.depth[idx] {
                        self.depth[idx] = z;
                        self.vram[idx] = blend_argb(c0, c1, c2, w0, w1, w2);
                    }
                }
            }
        }
    }

    fn execute_cmd(&mut self, cmd: u32) {
        match cmd {
            GPU_CMD_CLEAR => self.clear(self.color),
            GPU_CMD_RECT_2D => {
                self.draw_rect_2d(self.rect[0], self.rect[1], self.rect[2], self.rect[3], self.color);
            }
            GPU_CMD_TRI_3D => {
                self.draw_tri_3d(
                    self.verts[0],
                    self.verts[1],
                    self.verts[2],
                    self.vcols[0],
                    self.vcols[1],
                    self.vcols[2],
                );
            }
            GPU_CMD_PRESENT => {
                self.frames_presented = self.frames_presented.wrapping_add(1);
            }
            _ => {}
        }
    }

    /// Saves the current framebuffer as a standard binary PPM (P6) image.
    pub fn save_ppm(&self, path: &Path) -> io::Result<()> {
        let mut f = File::create(path)?;
        write!(f, "P6\n{} {}\n255\n", self.width, self.height)?;
        let mut rgb = Vec::with_capacity(self.vram.len() * 3);
        for &px in &self.vram {
            rgb.push(((px >> 16) & 0xFF) as u8);
            rgb.push(((px >> 8) & 0xFF) as u8);
            rgb.push((px & 0xFF) as u8);
        }
        f.write_all(&rgb)
    }
}

fn edge(a: [i32; 3], b: [i32; 3], c: [i32; 3]) -> i64 {
    (c[0] as i64 - a[0] as i64) * (b[1] as i64 - a[1] as i64)
        - (c[1] as i64 - a[1] as i64) * (b[0] as i64 - a[0] as i64)
}

fn blend_argb(c0: u32, c1: u32, c2: u32, w0: f32, w1: f32, w2: f32) -> u32 {
    let ch = |shift: u32| -> u32 {
        let v0 = ((c0 >> shift) & 0xFF) as f32;
        let v1 = ((c1 >> shift) & 0xFF) as f32;
        let v2 = ((c2 >> shift) & 0xFF) as f32;
        (w0 * v0 + w1 * v1 + w2 * v2).clamp(0.0, 255.0) as u32
    };
    0xFF00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

impl Device for ThymeGpu {
    fn name(&self) -> &str { "ThymeGPU" }

    fn read_u8(&mut self, offset: u32) -> u8 {
        let val = self.read_u32(offset & !3);
        let shift = (offset & 3) * 8;
        ((val >> shift) & 0xFF) as u8
    }

    fn write_u8(&mut self, offset: u32, val: u8) {
        let base = offset & !3;
        let shift = (offset & 3) * 8;
        let mut cur = self.read_u32(base);
        cur = (cur & !(0xFF << shift)) | ((val as u32) << shift);
        self.write_u32(base, cur);
    }

    fn read_u32(&mut self, offset: u32) -> u32 {
        match offset {
            0x00 => self.width,
            0x04 => self.height,
            0x0C => self.color,
            0x50 => self.frames_presented,
            o if o >= 0x0100 => {
                let idx = ((o - 0x0100) / 4) as usize;
                self.vram.get(idx).copied().unwrap_or(0)
            }
            _ => 0,
        }
    }

    fn write_u32(&mut self, offset: u32, val: u32) {
        match offset {
            0x08 => self.execute_cmd(val),
            0x0C => self.color = val,
            0x10 => self.rect[0] = val,
            0x14 => self.rect[1] = val,
            0x18 => self.rect[2] = val,
            0x1C => self.rect[3] = val,
            0x20 => self.verts[0][0] = val as i32,
            0x24 => self.verts[0][1] = val as i32,
            0x28 => self.verts[0][2] = val as i32,
            0x2C => self.verts[1][0] = val as i32,
            0x30 => self.verts[1][1] = val as i32,
            0x34 => self.verts[1][2] = val as i32,
            0x38 => self.verts[2][0] = val as i32,
            0x3C => self.verts[2][1] = val as i32,
            0x40 => self.verts[2][2] = val as i32,
            0x44 => self.vcols[0] = val,
            0x48 => self.vcols[1] = val,
            0x4C => self.vcols[2] = val,
            o if o >= 0x0100 => {
                let idx = ((o - 0x0100) / 4) as usize;
                if let Some(px) = self.vram.get_mut(idx) {
                    *px = val;
                }
            }
            _ => {}
        }
    }
}
