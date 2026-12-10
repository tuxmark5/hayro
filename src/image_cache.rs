//! Images ready to draw, kept with the [`RenderCache`](crate::RenderCache): hayro decodes an image
//! on every draw, so a page drawn in tiles would decode and resample each of its images per tile.

use kurbo::Affine;
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use vello_cpu::Pixmap;
use vello_cpu::peniko::ImageQuality;

/// The budget of [`ImageCache::default`], in bytes.
const DEFAULT_BUDGET: usize = 128 << 20;

/// Raster images as drawn: decoded, resampled to the size they were drawn at and premultiplied.
/// The least recently drawn make room once their pixels pass the budget.
#[derive(Clone)]
pub(crate) struct ImageCache(Rc<RefCell<Inner>>);

impl ImageCache {
    /// A cache holding at most `budget` bytes of pixels.
    pub(crate) fn new(budget: usize) -> Self {
        let inner = Inner {
            entries: FxHashMap::default(),
            bytes: 0,
            budget,
            clock: 0,
        };

        Self(Rc::new(RefCell::new(inner)))
    }

    pub(crate) fn get(&self, key: &ImageKey) -> Option<CachedImage> {
        let mut inner = self.0.borrow_mut();
        let used = inner.tick();

        let entry = inner.entries.get_mut(key)?;
        entry.used = used;
        Some(entry.image.clone())
    }

    pub(crate) fn insert(&self, key: ImageKey, image: CachedImage) {
        let mut inner = self.0.borrow_mut();
        let size = image.size();

        if size > inner.budget {
            return;
        }

        while inner.bytes + size > inner.budget {
            let oldest = inner.entries.iter().min_by_key(|(_, e)| e.used).map(|(k, _)| *k);
            let Some(oldest) = oldest else { break };

            if let Some(entry) = inner.entries.remove(&oldest) {
                inner.bytes -= entry.image.size();
            }
        }

        let used = inner.tick();
        inner.bytes += size;

        if let Some(old) = inner.entries.insert(key, Entry { image, used }) {
            inner.bytes -= old.image.size();
        }
    }
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new(DEFAULT_BUDGET)
    }
}

/// One image at one drawn size: tiles of a page share it, other scales do not.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ImageKey {
    pub(crate) image: u128,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) type3: bool,
}

/// An image being drawn, which `Renderer::draw_image` caches once it has made the pixmap.
pub(crate) struct PendingImage {
    pub(crate) key: ImageKey,
    /// From the decoded image's pixels to its unit space: the decoder may have shrunk it.
    pub(crate) scale: Affine,
}

#[derive(Clone)]
pub(crate) struct CachedImage {
    pub(crate) pixmap: Arc<Pixmap>,
    pub(crate) quality: ImageQuality,
    /// From the pixmap to the image's unit space: drawn under the image's transform.
    pub(crate) transform: Affine,
}

impl CachedImage {
    fn size(&self) -> usize {
        self.pixmap.width() as usize * self.pixmap.height() as usize * 4
    }
}

struct Inner {
    entries: FxHashMap<ImageKey, Entry>,
    bytes: usize,
    budget: usize,
    clock: u64,
}

impl Inner {
    /// The next use's stamp: the smallest is the least recently drawn.
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }
}

struct Entry {
    image: CachedImage,
    used: u64,
}
