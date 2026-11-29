//! The one memory a terrain takes (spec 0034, part 3, for a sectioned DEM).
//!
//! Two things hold terrain in memory: a sectioned DEM's decoded blocks, and the heights a shell
//! keeps between stage runs. Both go in one [`Memory`], within one budget: the terrain memory limit.
//! The oldest entry goes first, whichever kind it is, so a run that needs room still finishes.
//! A DEM opens with a memory of its own; a shell hands it the memory its kept heights are in
//! ([`crate::sectioned::SectionedDem::share_memory`]).

use super::cache::{CacheStats, Lru, Weigh};
use super::terrain::Block;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// The bytes a kept batch of heights is counted at besides its heights: its key and its place.
pub const HEIGHTS_ENTRY_BYTES: u64 = 128;

/// The heights of one batch of points, and the coarser cell they were read at, if any.
pub type Heights = Arc<(Vec<f64>, Option<f64>)>;

/// What an entry is: block `i` of `level` of the DEM `dem`, or a batch of heights by its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Slot {
    Block { dem: u64, level: u8, i: u32 },
    Heights([u8; 32]),
}

#[derive(Debug, Clone)]
pub(crate) enum Item {
    Block(Block),
    Heights(Heights),
}

impl Weigh for Item {
    fn bytes(&self) -> u64 {
        match self {
            Item::Block(b) => b.bytes(),
            Item::Heights(h) => 8 * h.0.len() as u64 + HEIGHTS_ENTRY_BYTES,
        }
    }
}

/// The bytes each kind holds now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub blocks: u64,
    pub heights: u64,
}

/// A new name for each DEM that puts blocks in a memory.
pub(crate) fn next_dem_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Decoded blocks and kept heights within one budget in bytes.
#[derive(Debug)]
pub struct Memory {
    lru: Mutex<Lru<Slot, Item>>,
}

impl Memory {
    /// A memory of `budget` bytes, to share.
    pub fn new(budget: u64) -> Arc<Memory> {
        Arc::new(Memory {
            lru: Mutex::new(Lru::new(budget)),
        })
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Lru<Slot, Item>> {
        self.lru.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn budget(&self) -> u64 {
        self.lock().budget()
    }

    /// Set the budget; the oldest entries over it go at once.
    pub fn set_budget(&self, bytes: u64) {
        self.lock().set_budget(bytes);
    }

    /// What the memory has done, both kinds together.
    pub fn stats(&self) -> CacheStats {
        self.lock().stats()
    }

    pub fn reset_peak(&self) {
        self.lock().reset_peak();
    }

    /// The bytes the blocks hold, and the bytes the heights hold.
    pub fn held(&self) -> Held {
        let mut held = Held::default();
        for (_, item) in self.lock().iter() {
            match item {
                Item::Block(_) => held.blocks += item.bytes(),
                Item::Heights(_) => held.heights += item.bytes(),
            }
        }
        held
    }

    /// The heights kept under `key`, if they are still held.
    pub fn heights(&self, key: &[u8; 32]) -> Option<Heights> {
        match self.lock().get(&Slot::Heights(*key)) {
            Some(Item::Heights(h)) => Some(h),
            _ => None,
        }
    }

    /// Keep `heights` under `key`; the oldest entries go to make room. `false`, and nothing kept,
    /// when they are larger than the whole budget.
    pub fn keep_heights(&self, key: [u8; 32], heights: Heights) -> bool {
        let item = Item::Heights(heights);
        let mut lru = self.lock();
        if item.bytes() > lru.budget() {
            return false;
        }
        lru.put(Slot::Heights(key), item);
        true
    }

    /// Forget every kept batch of heights; the blocks stay.
    pub fn forget_heights(&self) {
        self.lock().retain(|s, _| !matches!(s, Slot::Heights(_)));
    }

    /// Forget the blocks of the DEM `dem`: it is closed, or uses another memory now.
    pub(crate) fn forget_blocks_of(&self, dem: u64) {
        self.lock()
            .retain(|s, _| !matches!(s, Slot::Block { dem: d, .. } if *d == dem));
    }
}
