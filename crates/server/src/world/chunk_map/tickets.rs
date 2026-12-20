
use calcite_java::LongOpenHashSet;

use super::ChunkPos;
use super::rules::{RULES, TicketKind};

#[derive(Clone, Copy)]
pub struct Ticket {
    pub kind: TicketKind,
    pub level: u8,
    pub ticks_left: i64,
}

impl Ticket {
    pub fn new(kind: TicketKind, level: u8) -> Ticket {
        Ticket {
            kind,
            level,
            ticks_left: RULES.ticket_type(kind).timeout,
        }
    }

    fn same(&self, other: &Ticket) -> bool {
        self.kind == other.kind && self.level == other.level
    }
}

#[derive(Default)]
pub struct Tickets {
    chunks: crate::world::pos_hash::PosMap<ChunkPos, Vec<Ticket>>,
    pub dirty: bool,
}

impl Tickets {
    pub fn add(&mut self, pos: ChunkPos, ticket: Ticket) -> bool {
        self.dirty = true;
        let tickets = self.chunks.entry(pos).or_default();
        if let Some(existing) = tickets.iter_mut().find(|existing| existing.same(&ticket)) {
            existing.ticks_left = RULES.ticket_type(existing.kind).timeout;
            return false;
        }
        tickets.push(ticket);
        true
    }

    pub fn remove(&mut self, pos: ChunkPos, ticket: Ticket) -> bool {
        let Some(tickets) = self.chunks.get_mut(&pos) else {
            return false;
        };
        let Some(index) = tickets.iter().position(|existing| existing.same(&ticket)) else {
            return false;
        };
        tickets.remove(index);
        if tickets.is_empty() {
            self.chunks.remove(&pos);
        }
        self.dirty = true;
        true
    }

    pub fn persisted(&self) -> Vec<(ChunkPos, Ticket)> {
        let mut keys = LongOpenHashSet::default();
        for (&(x, z), tickets) in &self.chunks {
            if tickets.iter().any(|ticket| RULES.ticket_type(ticket.kind).persists) {
                keys.insert((i64::from(x) & 0xFFFF_FFFF) | (i64::from(z) << 32));
            }
        }
        keys.iter()
            .map(|key| (key as i32, (key >> 32) as i32))
            .flat_map(|pos| self.chunks[&pos].iter().filter(|ticket| RULES.ticket_type(ticket.kind).persists).map(move |ticket| (pos, *ticket)))
            .collect()
    }

    pub fn has_kind(&self,pos:ChunkPos,kind:TicketKind)->bool {
        self.chunks.get(&pos).is_some_and(|tickets|tickets.iter().any(|t|t.kind==kind))
    }

    pub fn lowest(&self, pos: ChunkPos, simulation: bool) -> Option<u8> {
        self.chunks
            .get(&pos)?
            .iter()
            .filter(|ticket| {
                let kind = RULES.ticket_type(ticket.kind);
                if simulation { kind.simulates } else { kind.loads }
            })
            .map(|ticket| ticket.level)
            .min()
    }

    pub fn purge(&mut self, mut may_expire: impl FnMut(ChunkPos) -> bool) -> Vec<(ChunkPos, bool)> {
        let mut changed = Vec::new();
        let mut positions: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        positions.sort_unstable();
        for pos in positions {
            let ready = may_expire(pos);
            let tickets = self.chunks.get_mut(&pos).expect("listed positions have tickets");
            let before = tickets.len();
            let mut simulated = false;
            tickets.retain_mut(|ticket| {
                let kind = RULES.ticket_type(ticket.kind);
                if kind.timeout == 0 || !(kind.expires_unloaded || ready) {
                    return true;
                }
                ticket.ticks_left -= 1;
                simulated |= ticket.ticks_left < 0 && kind.simulates;
                ticket.ticks_left >= 0
            });
            if tickets.len() != before {
                changed.push((pos, simulated));
                if tickets.is_empty() {
                    self.chunks.remove(&pos);
                }
            }
        }
        self.dirty = true;
        changed
    }

    pub fn with_kind(&self, kind: TicketKind) -> Vec<ChunkPos> {
        self.chunks
            .iter()
            .filter(|(_, tickets)| tickets.iter().any(|ticket| ticket.kind == kind))
            .map(|(&pos, _)| pos)
            .collect()
    }

    pub fn keep_dimension_active(&self, besides: TicketKind) -> bool {
        self.chunks.values().flatten().any(|ticket| ticket.kind != besides && RULES.ticket_type(ticket.kind).keeps_active)
    }

    pub fn positions(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.chunks.keys().copied()
    }

}
