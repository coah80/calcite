const SAMPLES: usize = 100;

pub struct TickTimes {
    samples: [u64; SAMPLES],
    total: u64,
}

impl Default for TickTimes {
    fn default() -> TickTimes {
        TickTimes {
            samples: [0; SAMPLES],
            total: 0,
        }
    }
}

impl TickTimes {
    pub fn record(&mut self, tick_count: u64, nanos: u64) {
        let index = (tick_count % SAMPLES as u64) as usize;
        self.total = self.total - self.samples[index] + nanos;
        self.samples[index] = nanos;
    }

    pub fn average(&self, tick_count: u64) -> u64 {
        self.total / tick_count.clamp(1, SAMPLES as u64)
    }

    pub fn samples(&self) -> &[u64] {
        &self.samples
    }

    pub fn sorted(&self) -> [u64; SAMPLES] {
        let mut samples = self.samples;
        samples.sort_unstable();
        samples
    }
}
