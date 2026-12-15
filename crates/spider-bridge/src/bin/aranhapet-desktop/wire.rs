//! APF1: bounded little-endian, premultiplied RGBA8, independent of GNOME.
use std::io::{self, Write};

pub const MAX_PACKET: usize = 16 * 1024 * 1024;
pub const MAX_ACTORS: u32 = 64;

#[derive(Clone, Copy)]
pub struct Sprite<'a> {
    pub kind: u32,
    pub id: u64,
    pub origin: [i32; 2],
    pub size: [u32; 2],
    pub flags: u32,
    pub pixels: &'a [u8],
}

pub struct Packet {
    bytes: Vec<u8>,
    count: u32,
}
impl Packet {
    pub fn new(tick: u64, width: u32, height: u32) -> Self {
        let mut bytes = Vec::with_capacity(65536);
        bytes.extend_from_slice(&[0; 4]); // length prefix
        bytes.extend_from_slice(b"APF1");
        bytes.extend_from_slice(&tick.to_le_bytes());
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&[0; 4]); // actor count
        Self { bytes, count: 0 }
    }
    pub fn push(&mut self, s: Sprite<'_>) -> Result<(), String> {
        let [w, h] = s.size;
        let size = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4));
        if !(1..=2048).contains(&w)
            || !(1..=2048).contains(&h)
            || size != Some(s.pixels.len())
            || self.count >= MAX_ACTORS
            || self.bytes.len() + 32 + s.pixels.len() > MAX_PACKET
        {
            return Err("desktop frame exceeds protocol limits".into());
        }
        self.bytes.extend_from_slice(&s.kind.to_le_bytes());
        self.bytes.extend_from_slice(&s.id.to_le_bytes());
        for n in s.origin {
            self.bytes.extend_from_slice(&n.to_le_bytes());
        }
        for n in s.size {
            self.bytes.extend_from_slice(&n.to_le_bytes());
        }
        self.bytes.extend_from_slice(&s.flags.to_le_bytes());
        // APF1 requires premultiplied RGBA8. Resampling/compositing can
        // leave RGB slightly above alpha; project only invalid channels
        // back into the valid range, without premultiplying twice.
        let start = self.bytes.len();
        self.bytes.extend_from_slice(s.pixels);
        for pixel in self.bytes[start..].as_chunks_mut::<4>().0 {
            let a = pixel[3];
            for channel in &mut pixel[..3] {
                *channel = (*channel).min(a);
            }
        }
        self.count += 1;
        Ok(())
    }
    pub fn finish(mut self) -> Vec<u8> {
        let n = (self.bytes.len() - 4) as u32;
        self.bytes[..4].copy_from_slice(&n.to_le_bytes());
        self.bytes[24..28].copy_from_slice(&self.count.to_le_bytes());
        self.bytes
    }
}
pub fn write_frame(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    out.write_all(bytes)?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_preserves_valid_pixels_and_clamps_invalid_rgb() {
        let pixels = [
            10, 20, 30, 40, // valid premultiplied
            90, 12, 70, 40, // overshoot on R and B
            255, 1, 2, 0, // invisible pixel with RGB residue
            255, 128, 64, 255, // opaque pixel
        ];
        let mut packet = Packet::new(0, 1920, 1040);
        packet
            .push(Sprite {
                kind: 1,
                id: 1,
                origin: [0, 0],
                size: [4, 1],
                flags: 0,
                pixels: &pixels,
            })
            .unwrap();
        let bytes = packet.finish();
        assert_eq!(
            &bytes[60..],
            &[10, 20, 30, 40, 40, 12, 40, 40, 0, 0, 0, 0, 255, 128, 64, 255]
        );
    }

    #[test]
    fn wire_layout_and_bounds() {
        let mut p = Packet::new(240, 1920, 1000);
        p.push(Sprite {
            kind: 1,
            id: 42,
            origin: [-2, 3],
            size: [1, 1],
            flags: 0,
            pixels: &[10, 20, 30, 40],
        })
        .unwrap();
        assert!(p
            .push(Sprite {
                kind: 1,
                id: 43,
                origin: [0, 0],
                size: [1, 1],
                flags: 0,
                pixels: &[]
            })
            .is_err());
        let b = p.finish();
        assert_eq!(&b[..4], &60_u32.to_le_bytes());
        assert_eq!(&b[4..8], b"APF1");
        assert_eq!(&b[24..28], &1_u32.to_le_bytes());
        assert_eq!(&b[40..44], &(-2_i32).to_le_bytes());
        assert_eq!(&b[60..], &[10, 20, 30, 40]);
    }
}
