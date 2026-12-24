// Blood's prefix decoder uses its output as history. Keep that property
// within a call and retain only the last window across caller buffer changes.

use alloc::vec::Vec;

pub(crate) const WINDOW: usize = 1 << 15;

#[derive(Default)]
pub(crate) struct History {
    ring: Vec<u8>,
}

impl History {
    // `before` is the stream position of the start of this output slice.
    pub(crate) fn retain(&mut self, before: u64, output: &[u8]) {
        if output.is_empty() {
            return;
        }
        if self.ring.is_empty() {
            self.ring.resize(WINDOW, 0);
        }
        let skip = output.len().saturating_sub(WINDOW);
        let start = (before as usize).wrapping_add(skip) % WINDOW;
        let bytes = &output[skip..];
        let n = bytes.len().min(WINDOW - start);
        self.ring[start..start + n].copy_from_slice(&bytes[..n]);
        self.ring[..bytes.len() - n].copy_from_slice(&bytes[n..]);
    }

    // The caller checks the distance against both the advertised window
    // and stream position before starting a match, also protecting reset.
    pub(crate) fn copy_match(
        &self,
        before: u64,
        out: &mut [u8],
        mut pos: usize,
        distance: usize,
        len: usize,
    ) {
        let end = pos + len;
        if pos < distance {
            let back = distance - pos;
            let start = (before - back as u64) as usize % WINDOW;
            let count = back.min(len);
            let n = count.min(WINDOW - start);
            out[pos..pos + n].copy_from_slice(&self.ring[start..start + n]);
            out[pos + n..pos + count].copy_from_slice(&self.ring[..count - n]);
            pos += count;
            if pos == end {
                return;
            }
        }
        if distance == 1 {
            let byte = out[pos - 1];
            out[pos..end].fill(byte);
        } else {
            // As in inflate/fast.blood, double the available period for
            // overlapping matches; each individual source is already written.
            let src = pos - distance;
            while pos < end {
                let n = (pos - src).min(end - pos);
                out.copy_within(src..src + n, pos);
                pos += n;
            }
        }
    }
}
