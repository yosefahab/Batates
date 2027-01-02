//! The memory that the overlay is drawn in, shared with the compositor.

use glam::UVec2;
use memmap2::MmapMut;
use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
use std::io;
use std::os::fd::AsFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_shm::{self, WlShm};

use super::pixels::{Pixel, Rect, changes, repaint};
use super::state::State;
use crate::core::kind::Sprite;

/// Whether the compositor still reads a buffer. Its release event clears this.
pub type Busy = Arc<AtomicBool>;

/// Two buffers, so that one can be drawn while the compositor reads the other.
pub struct Buffers {
    memory: MmapMut,
    size: UVec2,
    slots: [Slot; 2],
}

struct Slot {
    buffer: WlBuffer,
    busy: Busy,
    /// What this buffer shows now.
    drawn: Vec<Sprite>,
}

impl Buffers {
    /// Creates two clear buffers of this many pixels.
    ///
    /// Memory that nothing was drawn to takes no space.
    pub fn new(shm: &WlShm, size: UVec2, queue: &QueueHandle<State>) -> io::Result<Self> {
        let bytes = Self::bytes(size);
        let too_large = || io::Error::other(format!("a {size} overlay does not fit in a pool"));
        let pool_bytes = i32::try_from(bytes * 2).map_err(|_| too_large())?;

        let file = memfd_create("batates", MemfdFlags::CLOEXEC)?;
        ftruncate(&file, bytes as u64 * 2)?;
        // SAFETY: the file is anonymous and only the compositor can also see
        // it. It never shrinks, and the compositor only reads it.
        let memory = unsafe { MmapMut::map_mut(&file) }?;

        let pool = shm.create_pool(file.as_fd(), pool_bytes, queue, ());
        let slots = [0, bytes].map(|offset| {
            let busy = Busy::default();
            let buffer = pool.create_buffer(
                offset as i32,
                size.x as i32,
                size.y as i32,
                size.x as i32 * size_of::<Pixel>() as i32,
                wl_shm::Format::Argb8888,
                queue,
                busy.clone(),
            );
            Slot {
                buffer,
                busy,
                drawn: Vec::new(),
            }
        });
        pool.destroy();
        Ok(Self {
            memory,
            size,
            slots,
        })
    }

    fn bytes(size: UVec2) -> usize {
        size.x as usize * size.y as usize * size_of::<Pixel>()
    }

    /// The size of each buffer in pixels.
    pub fn size(&self) -> UVec2 {
        self.size
    }

    /// The whole area of a buffer.
    pub fn area(&self) -> Rect {
        Rect {
            min: glam::IVec2::ZERO,
            max: self.size.as_ivec2(),
        }
    }

    /// Draws `sprites` into a free buffer and marks it as busy. Returns `None`
    /// while the compositor reads both.
    pub fn draw(&mut self, sprites: &[Sprite]) -> Option<&WlBuffer> {
        let area = self.area();
        let index = (self.slots.iter()).position(|slot| !slot.busy.load(Ordering::Relaxed))?;
        let bytes = Self::bytes(self.size);
        let slot = &mut self.slots[index];
        let (pixels, _) = self.memory[index * bytes..][..bytes].as_chunks_mut();
        for changed in changes(&slot.drawn, sprites) {
            if let Some(changed) = changed.intersection(area) {
                repaint(pixels, self.size.x as usize, changed, sprites);
            }
        }
        slot.drawn = sprites.to_vec();
        slot.busy.store(true, Ordering::Relaxed);
        Some(&slot.buffer)
    }
}

impl Drop for Buffers {
    fn drop(&mut self) {
        for slot in &self.slots {
            slot.buffer.destroy();
        }
    }
}
