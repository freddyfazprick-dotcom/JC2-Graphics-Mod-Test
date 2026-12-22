//! Walks an address range in blocks. Works with offsets, never with "address += step": the game is a 4 GB program, so
//! a range can end in the last megabyte of the 32-bit address space, where adding a step wraps round to 0.
//! (Update 83 did that: the search for the aim cameras never ended, kept one core and the memory bus busy for the rest
//! of the session and cost most of the frame rate.)

/// (address, length) of every block of `[base, base + size)`: starts are `step` apart, each block reaches up to
/// `overlap` bytes into the next one, so a structure across a border is whole in one of them.
pub fn blocks(base: usize, size: usize, step: usize, overlap: usize) -> impl Iterator<Item = (usize, usize)> {
    let mut off = 0usize;
    core::iter::from_fn(move || {
        if step == 0 || off >= size { return None; }
        let left = size - off;
        let r = (base + off, left.min(step.saturating_add(overlap)));
        off = if left > step { off + step } else { size };
        Some(r)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const MB: usize = 1 << 20;
    fn covers(base: usize, size: usize, step: usize, overlap: usize) {
        let v: Vec<_> = blocks(base, size, step, overlap).take(10_000).collect();
        assert_eq!(v.len(), size.div_ceil(step), "{base:#x} + {size:#x}");
        let mut next = base;                                                // no gap between blocks
        for (i, &(p, n)) in v.iter().enumerate() {
            assert_eq!(p, base + i * step); assert!(p <= next); assert!(n > 0 && p - base + n <= size);
            next = p + (n - 1) + if i + 1 < v.len() { 1 } else { 0 };
        }
        if size > 0 { assert_eq!(next, base + (size - 1)); }
    }
    #[test] fn ordinary_ranges() { for size in [0, 1, 4096, MB - 1, MB, MB + 1, 5 * MB + 123] { covers(0x3000_0000, size, MB, 0xe8); } }
    /// the bug: a range in the last megabyte of the address space
    #[test] fn top_of_the_address_space() {
        for size in [0x1_0000usize, 0x2_0000, MB, 3 * MB] { covers(usize::MAX - 0x1_ffff - size + 1, size, MB, 0xe8); }
        covers(usize::MAX - 0xffff, 0x1_0000 - 1, MB, 0xe8);
    }
}
