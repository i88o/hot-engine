//! Bloom filter for memory-efficient fingerprint membership tests with an
//! estimated false positive rate.

use hot_engine_api::{HotEngineError, Result};

const MAX_BITS: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct BloomFilter {
    bits: Vec<u64>,
    bit_count: usize,
    hash_count: u32,
    inserted: usize,
}

impl BloomFilter {
    pub fn new(expected_items: usize, false_positive_rate: f64) -> Result<Self> {
        if expected_items == 0 {
            return Err(HotEngineError::Configuration(
                "bloom expected_items must be greater than zero".to_string(),
            ));
        }

        if !(false_positive_rate > 0.0 && false_positive_rate < 1.0) {
            return Err(HotEngineError::Configuration(
                "bloom false_positive_rate must be within 0.0..1.0".to_string(),
            ));
        }

        let items = expected_items as f64;

        let bit_count =
            (-(items * false_positive_rate.ln()) / (2f64.ln().powi(2))).ceil() as usize;

        let bit_count = bit_count.clamp(64, MAX_BITS);

        let hash_count =
            ((bit_count as f64 / items) * 2f64.ln()).ceil() as u32;

        let hash_count = hash_count.clamp(1, 32);

        Self::with_params(bit_count, hash_count)
    }

    pub fn with_params(bit_count: usize, hash_count: u32) -> Result<Self> {
        if bit_count == 0 || bit_count > MAX_BITS {
            return Err(HotEngineError::Configuration(format!(
                "bloom bit_count must be within 1..={}",
                MAX_BITS
            )));
        }

        if hash_count == 0 || hash_count > 32 {
            return Err(HotEngineError::Configuration(
                "bloom hash_count must be within 1..=32".to_string(),
            ));
        }

        let words = (bit_count + 63) / 64;

        Ok(Self {
            bits: vec![0u64; words],
            bit_count,
            hash_count,
            inserted: 0,
        })
    }

    pub fn bit_count(&self) -> usize {
        self.bit_count
    }

    pub fn hash_count(&self) -> u32 {
        self.hash_count
    }

    pub fn inserted(&self) -> usize {
        self.inserted
    }

    pub fn is_empty(&self) -> bool {
        self.inserted == 0
    }

    fn hashes(&self, value: &str) -> (u64, u64) {
        let first = fnv1a(value.as_bytes(), 0xcbf2_9ce4_8422_2325);
        let second = fnv1a(value.as_bytes(), 0x9e37_79b9_7f4a_7c15);

        (first, second | 1)
    }

    fn index_of(&self, hash: u64) -> usize {
        (hash % self.bit_count as u64) as usize
    }

    fn set_bit(&mut self, index: usize) {
        let word = index / 64;
        let mask = 1u64 << (index % 64);

        self.bits[word] |= mask;
    }

    fn get_bit(&self, index: usize) -> bool {
        let word = index / 64;
        let mask = 1u64 << (index % 64);

        self.bits[word] & mask != 0
    }

    pub fn insert(&mut self, value: &str) -> bool {
        let (first, second) = self.hashes(value);
        let mut changed = false;

        for slot in 0..self.hash_count {
            let combined = first.wrapping_add((slot as u64).wrapping_mul(second));
            let index = self.index_of(combined);

            if !self.get_bit(index) {
                self.set_bit(index);
                changed = true;
            }
        }

        if changed {
            self.inserted += 1;
        }

        changed
    }

    pub fn contains(&self, value: &str) -> bool {
        let (first, second) = self.hashes(value);

        for slot in 0..self.hash_count {
            let combined = first.wrapping_add((slot as u64).wrapping_mul(second));

            if !self.get_bit(self.index_of(combined)) {
                return false;
            }
        }

        true
    }

    pub fn check_and_insert(&mut self, value: &str) -> bool {
        if self.contains(value) {
            return false;
        }

        self.insert(value);

        true
    }

    pub fn estimated_false_positive_rate(&self) -> f64 {
        if self.inserted == 0 {
            return 0.0;
        }

        let exponent = -(self.hash_count as f64) * self.inserted as f64
            / self.bit_count as f64;

        (1.0 - exponent.exp()).powi(self.hash_count as i32)
    }

    pub fn fill_ratio(&self) -> f64 {
        let set_bits: u32 = self.bits.iter().map(|word| word.count_ones()).sum();

        set_bits as f64 / self.bit_count as f64
    }

    pub fn clear(&mut self) {
        for word in self.bits.iter_mut() {
            *word = 0;
        }

        self.inserted = 0;
    }
}

fn fnv1a(bytes: &[u8], offset_basis: u64) -> u64 {
    let mut hash = offset_basis;

    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }

    hash
}
