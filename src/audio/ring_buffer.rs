use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// Default ring buffer capacity: power-of-2 (~1.36 s of 48 kHz stereo `f32` samples).
/// Using a power of two eliminates slow `%` modulo divisions on the real-time audio path.
pub const DEFAULT_CAPACITY: usize = 131_072;
/// Default maximum latency backlog before trimming oldest samples (50 ms stereo at 48 kHz).
pub const DEFAULT_MAX_LATENCY_SAMPLES: usize = 4_800;

/// Cache-line-padded atomic cursor to eliminate false sharing between capture & mixer CPU cores.
#[repr(align(64))]
struct AlignedAtomicUsize(AtomicUsize);

impl AlignedAtomicUsize {
    const fn new(val: usize) -> Self {
        Self(AtomicUsize::new(val))
    }
}

/// Real-time lock-free-reader circular buffer for interleaved `f32` audio samples.
///
/// Design guarantees:
/// - **Reader (`mixer_loop`, 5.33 ms real-time thread):** 100% **wait-free / zero mutexes**,
///   zero allocations, zero `%` divisions (power-of-two bitmask).
/// - **Writer(s):** Protected by an internal `writer_lock` only against rare concurrent rehook
///   writers; never blocks or contends with the real-time reader.
/// - **Overflow safety:** If the buffer fills completely, newest incoming samples are dropped
///   without corrupting unread slots. On normal operation the reader trims backlog to
///   `max_latency_samples` (50 ms) every 5.33 ms.
/// - **Underflow safety:** Remaining destination slice is zero-filled with silence (`0.0`).
pub struct AudioRingBuffer {
    buffer: UnsafeCell<Box<[f32]>>,
    capacity: usize,
    mask: usize,
    write_pos: AlignedAtomicUsize,
    read_pos: AlignedAtomicUsize,
    clear_requested: AtomicBool,
    writer_lock: Mutex<()>,
}

// SAFETY: Access to disjoint regions of `buffer` is synchronized by Acquire/Release ordering on
// `write_pos` (written only under `writer_lock`) and `read_pos` (written only by the reader).
unsafe impl Send for AudioRingBuffer {}
unsafe impl Sync for AudioRingBuffer {}

impl Default for AudioRingBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

impl AudioRingBuffer {
    /// Creates a new ring buffer with capacity rounded up to the next power of two.
    pub fn new(requested_capacity: usize) -> Self {
        let cap = requested_capacity.max(2).next_power_of_two();
        Self {
            buffer: UnsafeCell::new(vec![0.0_f32; cap].into_boxed_slice()),
            capacity: cap,
            mask: cap - 1,
            write_pos: AlignedAtomicUsize::new(0),
            read_pos: AlignedAtomicUsize::new(0),
            clear_requested: AtomicBool::new(false),
            writer_lock: Mutex::new(()),
        }
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Writes `samples` into the ring buffer without blocking the real-time reader.
    /// If capacity is full (reader stopped), excess newest samples are dropped safely.
    pub fn write(&self, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }

        let _guard = match self.writer_lock.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };

        let wp = self.write_pos.0.load(Ordering::Relaxed);
        let rp = self.read_pos.0.load(Ordering::Acquire);
        let used = wp.wrapping_sub(rp);
        let free = self.capacity.saturating_sub(used);
        if free == 0 {
            return;
        }

        // If `samples` exceeds remaining free slots, keep only what fits (newest data when
        // input itself is larger than capacity is handled safely without touching unread slots).
        let src = if samples.len() > free {
            &samples[samples.len() - free..]
        } else {
            samples
        };
        let len = src.len();
        let idx = wp & self.mask;
        let first = (self.capacity - idx).min(len);
        let second = len - first;

        // SAFETY: `used + len <= capacity`, so `[idx..idx+len]` (mod capacity) is disjoint from
        // the unread slice `[rp..wp]` visible to the reader.
        unsafe {
            let buf = &mut *self.buffer.get();
            buf[idx..idx + first].copy_from_slice(&src[..first]);
            if second > 0 {
                buf[..second].copy_from_slice(&src[first..]);
            }
        }

        self.write_pos.0.store(wp.wrapping_add(len), Ordering::Release);
    }

    /// Wait-free, lock-free read of up to `destination.len()` samples.
    /// Clamps backlog to `max_latency_samples` and zero-fills silence on underflow.
    /// Returns the number of real samples read before silence padding.
    pub fn read(&self, destination: &mut [f32], max_latency_samples: usize) -> usize {
        if destination.is_empty() {
            return 0;
        }

        let wp = self.write_pos.0.load(Ordering::Acquire);
        let mut rp = self.read_pos.0.load(Ordering::Relaxed);

        if self.clear_requested.swap(false, Ordering::AcqRel) {
            self.read_pos.0.store(wp, Ordering::Release);
            destination.fill(0.0);
            return 0;
        }

        let mut available = wp.wrapping_sub(rp);
        if available > max_latency_samples {
            let excess = available - max_latency_samples;
            rp = rp.wrapping_add(excess);
            available = max_latency_samples;
        }

        let to_read = available.min(destination.len());
        if to_read > 0 {
            let idx = rp & self.mask;
            let first = (self.capacity - idx).min(to_read);
            let second = to_read - first;

            // SAFETY: The writer never overwrites indices in `[rp..wp]` before we advance `read_pos`.
            unsafe {
                let buf = &*self.buffer.get();
                destination[..first].copy_from_slice(&buf[idx..idx + first]);
                if second > 0 {
                    destination[first..to_read].copy_from_slice(&buf[..second]);
                }
            }
            rp = rp.wrapping_add(to_read);
        }

        self.read_pos.0.store(rp, Ordering::Release);

        if to_read < destination.len() {
            destination[to_read..].fill(0.0);
        }

        to_read
    }

    /// Convenience read using `DEFAULT_MAX_LATENCY_SAMPLES` (4800).
    #[inline]
    pub fn read_default(&self, destination: &mut [f32]) -> usize {
        self.read(destination, DEFAULT_MAX_LATENCY_SAMPLES)
    }

    /// Returns an approximate snapshot of samples currently available to read.
    #[inline]
    pub fn available_read(&self) -> usize {
        let wp = self.write_pos.0.load(Ordering::Acquire);
        let rp = self.read_pos.0.load(Ordering::Acquire);
        wp.wrapping_sub(rp)
    }

    /// Requests the reader to drop all buffered samples on its next read (lock-free).
    #[inline]
    pub fn clear(&self) {
        self.clear_requested.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn write_read_wrap_around_and_silence_fill() {
        let rb = AudioRingBuffer::new(8);
        assert_eq!(rb.capacity(), 8);

        rb.write(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        let mut out = [99.0_f32; 3];
        assert_eq!(rb.read(&mut out, 8), 3);
        assert_eq!(out, [1.0, 2.0, 3.0]);

        // Force wrap around index 0
        rb.write(&[6.0, 7.0, 8.0, 9.0, 10.0]);
        let mut out2 = [99.0_f32; 9];
        assert_eq!(rb.read(&mut out2, 8), 7);
        assert_eq!(out2, [4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 0.0, 0.0]);
    }

    #[test]
    fn read_trims_backlog_to_max_latency() {
        let rb = AudioRingBuffer::new(16);
        let samples: Vec<f32> = (0..12).map(|i| i as f32).collect();
        rb.write(&samples);

        let mut out = [0.0_f32; 4];
        assert_eq!(rb.read(&mut out, 4), 4);
        assert_eq!(out, [8.0, 9.0, 10.0, 11.0]);
    }

    #[test]
    fn spsc_multithreaded_integrity() {
        let rb = Arc::new(AudioRingBuffer::new(4096));
        let w_rb = Arc::clone(&rb);
        let total = 20_000usize;

        let writer = thread::spawn(move || {
            let mut next = 0usize;
            while next < total {
                let batch = (total - next).min(64);
                let data: Vec<f32> = (next..next + batch).map(|v| v as f32).collect();
                if w_rb.capacity() - w_rb.available_read() >= batch {
                    w_rb.write(&data);
                    next += batch;
                } else {
                    thread::yield_now();
                }
            }
        });

        let mut received = Vec::with_capacity(total);
        let mut buf = [0.0_f32; 128];
        while received.len() < total {
            let n = rb.read(&mut buf, 4096);
            if n > 0 {
                received.extend_from_slice(&buf[..n]);
            } else {
                thread::yield_now();
            }
        }
        writer.join().unwrap();

        assert_eq!(received.len(), total);
        for (i, &v) in received.iter().enumerate() {
            assert_eq!(v, i as f32, "mismatch at index {i}");
        }
    }
}
