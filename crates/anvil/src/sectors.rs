const BITS: usize = u64::BITS as usize;

#[derive(Default)]
pub(crate) struct Sectors {
    words: Vec<u64>,
}

impl Sectors {
    pub(crate) fn force(&mut self, start: usize, count: usize) {
        let words = (start + count).div_ceil(BITS);
        if self.words.len() < words {
            self.words.resize(words, 0);
        }
        self.mark(start, count, true);
    }

    pub(crate) fn free(&mut self, start: usize, count: usize) {
        self.mark(start, count, false);
    }

    pub(crate) fn allocate(&mut self, count: usize) -> usize {
        let mut from = 0;
        loop {
            let start = self.next(from, false);
            match self.next_used(start) {
                Some(end) if end - start < count => from = end,
                _ => {
                    self.force(start, count);
                    return start;
                }
            }
        }
    }

    fn used(&self, sector: usize) -> bool {
        self.words.get(sector / BITS).is_some_and(|word| word >> (sector % BITS) & 1 == 1)
    }

    fn mark(&mut self, start: usize, count: usize, used: bool) {
        for sector in start..start + count {
            let Some(word) = self.words.get_mut(sector / BITS) else { return };
            let bit = 1 << (sector % BITS);
            if used { *word |= bit } else { *word &= !bit }
        }
    }

    fn next(&self, from: usize, used: bool) -> usize {
        let mut at = from;
        while let Some(&word) = self.words.get(at / BITS) {
            let candidates = if used { word } else { !word } & (u64::MAX << (at % BITS));
            if candidates != 0 {
                return at / BITS * BITS + candidates.trailing_zeros() as usize;
            }
            at = (at / BITS + 1) * BITS;
        }
        at
    }

    fn next_used(&self, from: usize) -> Option<usize> {
        let sector = self.next(from, true);
        self.used(sector).then_some(sector)
    }
}
