// Blood's prefix decoder uses its output as history. Keep that property for
// large buffers. Small ones, and the first window of large ones, are decoded
// here first, after the history, so that matches never cross two buffers.

use alloc::vec::Vec;

pub(crate) const WINDOW: usize = 1 << 15;

/// Copies go in chunks of up to this size, and may write that far past a match.
pub(crate) const SLACK: usize = 40;
pub(crate) const LONGEST: usize = 258;

/// Output one step of `codes` may touch: three literals, the longest match and
/// what its last chunk writes too far.
pub(crate) const REACH: usize = 3 + LONGEST + SLACK;

/// The same for `whole`, where two steps need the most: each moves on by up to
/// a byte's worth, and the last copies 32 bytes.
pub(crate) const ROOM: usize = 2 * 255 + 32;
const _: () = assert!(ROOM >= REACH);

/// Output buffers this large are written directly, after their first window.
pub(crate) const DIRECT: usize = 1 << 16;

/// The last output, at least a window of it once there is that much.
#[derive(Default)]
pub(crate) struct History {
    pub(crate) buffer: Vec<u8>,
    pub(crate) end: usize,
}

impl History {
    pub(crate) fn clear(&mut self) {
        self.end = 0;
    }

    pub(crate) fn past(&self) -> &[u8] {
        &self.buffer[..self.end]
    }

    /// Make room after the history for `room` bytes, at most `DIRECT`, and one
    /// more step of the main loop. This may move the history.
    pub(crate) fn reserve(&mut self, room: usize) {
        const FULL: usize = WINDOW + DIRECT + ROOM;
        let mut need = self.end + room + ROOM;
        if need > FULL {
            self.buffer.copy_within(self.end - WINDOW..self.end, 0);
            need -= self.end - WINDOW;
            self.end = WINDOW;
        }
        // Many streams are short, so clear only about as much as they use.
        if need > self.buffer.len() {
            self.buffer.resize(FULL.min(need * 2), 0);
        }
    }

    /// Append what a caller's buffer holds from `start`, or its last window.
    pub(crate) fn retain(&mut self, output: &[u8], start: usize) {
        let kept = &output[start.max(output.len().saturating_sub(WINDOW))..];
        if kept.is_empty() {
            return;
        }
        if kept.len() == WINDOW {
            self.end = 0;
        }
        self.reserve(kept.len());
        self.buffer[self.end..self.end + kept.len()].copy_from_slice(kept);
        self.end += kept.len();
    }
}

/// Copy a match whose source starts inside `out`, which must hold `SLACK` bytes
/// after the longest match: copy in chunks and let the last run past the end.
#[inline(always)]
pub(crate) fn copy_roomy(out: &mut [u8], run: &mut Run, at: usize, distance: usize, length: usize) {
    let span = &mut out[at - distance..at + LONGEST + SLACK];
    if distance < 8 {
        return repeat(span, run, at, distance, length);
    }
    // One step of 40 covers most matches, whatever their distance, which avoids
    // branches that are hard to predict.
    for i in (0..40).step_by(8) {
        copy_chunk::<8>(span, i, distance);
    }
    if length <= 40 {
        return;
    }
    // A no-op that, with this span, shows the compiler all copies are in bounds.
    let length = length.min(LONGEST);
    let mut i = 40;
    while i < length {
        for k in (0..40).step_by(8) {
            copy_chunk::<8>(span, i + k, distance);
        }
        i += 40;
    }
}

/// The last run, for one that continues it.
#[derive(Default)]
pub(crate) struct Run {
    end: usize,
    byte: u8,
}

#[inline(never)]
fn repeat(span: &mut [u8], run: &mut Run, at: usize, distance: usize, length: usize) {
    if distance == 1 {
        if run.end != at {
            run.byte = span[0];
        }
        run.end = at + length;
        return span[1..=length.min(LONGEST)].fill(run.byte);
    }
    let start = u64::from_le_bytes(span[..8].try_into().expect("length is 8"));
    let period = start & ((1 << (distance * 8)) - 1);
    let pattern = u128::from(period)
        .wrapping_mul(COPIES[distance])
        .to_le_bytes();
    let step = usize::from(STEP[distance]);
    let to = &mut span[distance..][..LONGEST + SLACK];
    let mut i = 0;
    while i < length.min(LONGEST) {
        to[i..i + 16].copy_from_slice(&pattern);
        to[i + step..i + step + 16].copy_from_slice(&pattern);
        i += step * 2;
    }
}

/// Multiplying a period of 1 to 7 bytes by its entry repeats it over 16.
const COPIES: [u128; 8] = {
    let mut copies = [0; 8];
    let mut distance = 1;
    while distance < 8 {
        let mut at = 0;
        while at < 16 {
            copies[distance] |= 1 << (at * 8);
            at += distance;
        }
        distance += 1;
    }
    copies
};

/// The whole periods of 1 to 7 bytes in 16.
const STEP: [u8; 8] = [16, 16, 16, 15, 16, 15, 12, 14];

// Each chunk is no longer than the distance, so its source is already final.
#[inline(always)]
fn copy_chunk<const N: usize>(span: &mut [u8], i: usize, distance: usize) {
    let chunk: [u8; N] = span[i..i + N].try_into().expect("length is N");
    span[distance + i..distance + i + N].copy_from_slice(&chunk);
}

// As in inflate/fast.blood, double the available period for overlapping
// matches; each individual source is already written.
pub(crate) fn copy_exactly(out: &mut [u8], mut at: usize, distance: usize, length: usize) {
    if distance >= 8 && length + 8 <= out.len() - at {
        let span = &mut out[at - distance..at + length + 8];
        for i in (0..length).step_by(8) {
            copy_chunk::<8>(span, i, distance);
        }
        return;
    }
    let (src, end) = (at - distance, at + length);
    if length <= 16 {
        for i in at..end {
            out[i] = out[i - distance];
        }
        return;
    }
    while at < end {
        let n = (at - src).min(end - at);
        out.copy_within(src..src + n, at);
        at += n;
    }
}
