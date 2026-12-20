use calcite_java::mth::floor;
use calcite_java::{GrowingHashSet, JavaHash};
use calcite_random::{RandomSource, shuffle};

use super::{Blast, BlockPosKey, Calculator, Level, MIN_POWER, POWER_SPREAD, Pos, RAYS, RESISTANCE_OFFSET, STEP, STEP_DECAY};

pub enum BlastPositions {
    Wide(Vec<Pos>),
    Local { origin: Pos, stride: u16, ids: Vec<u16>, air_at: Option<u64> },
}

fn decode(origin: Pos, stride: u16, id: u16) -> Pos {
    let [x, y, z] = origin;
    [x + i32::from(id % stride), y + i32::from(id / (stride * stride)), z + i32::from(id / stride % stride)]
}

impl BlastPositions {
    pub fn len(&self) -> usize {
        match self {
            Self::Wide(positions) => positions.len(),
            Self::Local { ids, .. } => ids.len(),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = Pos> + '_ {
        (0..self.len()).map(|i| match self {
            Self::Wide(positions) => positions[i],
            Self::Local { origin, stride, ids, .. } => decode(*origin, *stride, ids[i]),
        })
    }
}

impl Level {
    pub fn shuffle_blast(&mut self, positions: &mut BlastPositions) {
        match positions {
            BlastPositions::Wide(positions) => shuffle(positions, &mut self.random),
            BlastPositions::Local { ids, .. } => shuffle(ids, &mut self.random),
        }
    }

    pub fn blast_effects_pending(&self) -> bool {
        self.blocks.effect_count() != 0 || self.has_drops() || !self.posted.is_empty()
    }

    pub fn blast_is_air(&self, positions: &BlastPositions) -> bool {
        let BlastPositions::Local { air_at: Some(writes), .. } = positions else {
            return false;
        };
        if self.chunk_writes() != *writes || self.blast_effects_pending() {
            return false;
        }
        let mut last = None;
        for [x, _, z] in positions.iter() {
            let chunk = (x >> 4, z >> 4);
            if last != Some(chunk) {
                self.touch_chunk(chunk);
                last = Some(chunk);
            }
        }
        true
    }

    pub fn exploded_positions(&mut self, blast: &Blast) -> BlastPositions {
        if self.rewound.is_none() && blast.calculator == Calculator::Default && (1.0e-5..=6.2).contains(&blast.radius)
            && blast.center.iter().all(|v| v.is_finite() && v.abs() < 31_000_000.0)
        {
            let span = if blast.radius <= 4.0 { 7 } else { 11 };
            let origin = blast.center.map(|v| floor(v) - span);
            let end = origin.map(|v| v + 2 * span);
            if self.is_in_world_bounds(origin) && self.is_in_world_bounds(end)
                && self.has_columns_at([origin[0], origin[2]], [end[0], end[2]])
            {
                return if span == 7 { self.local_blast::<16>(blast, origin) } else { self.local_blast::<24>(blast, origin) };
            }
        }
        BlastPositions::Wide(self.trace_blast(blast))
    }

    fn local_blast<const S: usize>(&mut self, blast: &Blast, origin: Pos) -> BlastPositions {
        let center = blast.center.map(floor);
        let state = self.block(center);
        let initial = blast.resistance(state, center).map_or(0.0, |r| (r + RESISTANCE_OFFSET) * STEP);
        if initial >= blast.radius * (MIN_POWER + POWER_SPREAD) {
            for _ in RAYS.iter() {
                self.random.next_float();
            }
            return BlastPositions::Wide(Vec::new());
        }
        let mut wear = vec![-1.0_f32; S * S * S];
        let mut admitted = vec![0_u64; (S * S * S).div_ceil(64)];
        let mut ids = Vec::new();
        let mut air = true;
        let mut last_chunk = Some((center[0] >> 4, center[2] >> 4));
        let mut previous = Some((state, initial));
        wear[(S / 2 - 1) * (S * S + S + 1)] = initial;
        for direction in RAYS.iter() {
            let mut power = blast.radius * (MIN_POWER + self.random.next_float() * POWER_SPREAD);
            let mut at = blast.center;
            while power > 0.0 {
                let [x, y, z] = at.map(floor);
                let chunk = (x >> 4, z >> 4);
                let id = (y - origin[1]) as usize * S * S + (z - origin[2]) as usize * S + (x - origin[0]) as usize;
                let cost = &mut wear[id];
                if *cost < 0.0 {
                    let state = self.block([x, y, z]);
                    *cost = match previous {
                        Some((known, value)) if known == state => value,
                        _ => blast.resistance(state, [x, y, z]).map_or(0.0, |r| (r + RESISTANCE_OFFSET) * STEP),
                    };
                    previous = Some((state, *cost));
                } else if last_chunk != Some(chunk) {
                    self.touch_chunk(chunk);
                }
                last_chunk = Some(chunk);
                power -= *cost;
                let word = &mut admitted[id / 64];
                let mask = 1 << (id % 64);
                if power > 0.0 && *word & mask == 0 {
                    *word |= mask;
                    ids.push(id as u16);
                    air &= *cost == 0.0;
                }
                at = [0, 1, 2].map(|axis| at[axis] + direction[axis]);
                power -= STEP_DECAY;
            }
        }
        let stride = S as u16;
        let pos = |id| BlockPosKey(decode(origin, stride, id));
        if let Some(ids) = ordered(&ids, pos) {
            BlastPositions::Local { ids, origin, stride, air_at: air.then(|| self.chunk_writes()) }
        } else {
            let mut set = GrowingHashSet::default();
            for id in ids {
                set.insert(pos(id));
            }
            BlastPositions::Wide(set.into_ordered().into_iter().map(|key| key.0).collect())
        }
    }
}

fn ordered(ids: &[u16], pos: impl Fn(u16) -> BlockPosKey) -> Option<Vec<u16>> {
    let mut bins = vec![0_u16; 16];
    let mut hashes = Vec::with_capacity(ids.len());
    for &id in ids {
        let hash = pos(id).java_hash() as u32;
        let spread = (hash ^ (hash >> 16)) as u16;
        let index = usize::from(spread) & (bins.len() - 1);
        if bins[index] == 8 {
            return None;
        }
        bins[index] += 1;
        hashes.push(spread);
        if hashes.len() > bins.len() / 4 * 3 {
            let size = bins.len() * 2;
            bins.clear();
            bins.resize(size, 0);
            for &key in &hashes {
                bins[usize::from(key) & (size - 1)] += 1;
            }
        }
    }
    let mut start = 0;
    for bin in &mut bins {
        let count = *bin;
        *bin = start;
        start += count;
    }
    let mask = bins.len() - 1;
    let mut result = vec![0; ids.len()];
    for (&id, hash) in ids.iter().zip(hashes) {
        let next = &mut bins[usize::from(hash) & mask];
        result[usize::from(*next)] = id;
        *next += 1;
    }
    Some(result)
}
