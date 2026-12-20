use std::mem;

use calcite_parity::{compare_lines, run_java};
use calcite_random::{LegacyRandom, RandomSource};

use super::{Blast, BlastDrops, BlastRules, BlastSpawns, BlockInteraction, Calculator};
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::interaction::Effect;
use crate::world::tnt::Primed;
use crate::world::shell::{Shell, number, script_lines, vector};

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");
const SCRIPT: &str = include_str!("../../../tests/explosions.txt");

fn item_name(item: u32) -> &'static str {
    calcite_data::registry("minecraft:item").and_then(|items| items.name_of(item as usize)).expect("drops hold registered items")
}

fn blast(words: &[&str]) -> Blast {
    let interaction = match words[6] {
        "keep" => BlockInteraction::Keep,
        "destroy" => BlockInteraction::Destroy,
        "decay" => BlockInteraction::DestroyWithDecay,
        other => panic!("unknown block interaction {other}"),
    };
    Blast {
        center: vector(words, 1),
        radius: number(words, 4),
        fire: words[5] == "fire",
        interaction,
        calculator: if words[7] == "portal" { Calculator::UsedPortal } else { Calculator::Default },
        source_kind: None,
        source_facts: None,
        wind_charge: false,
        thrown_wind_charge: false,
        triggers_blocks: true,
        mob_caused: false,
        cause: None,
        player_gathers: false,
    }
}

fn flush(level: &mut Level, label: &str, out: &mut Vec<String>) {
    for ([x, y, z], state) in mem::take(&mut level.blocks.log) {
        out.push(format!("{label} change {x},{y},{z}={}", state.id()));
    }
    let mut drops = Vec::new();
    let mut primings = Vec::new();
    for effect in level.release() {
        match effect {
            Effect::Event { kind, pos: [x, y, z], data, .. } => out.push(format!("{label} event {kind} {x},{y},{z}={data}")),
            Effect::Drop(drop) => drops.push(drop),
            Effect::Primed(primed) => primings.push(primed),
            _ => {}
        }
    }
    for drop in drops {
        let [x, y, z] = drop.position.map(|axis| axis.to_bits() as i64);
        out.push(format!("{label} drop {x},{y},{z}={}x{}", item_name(drop.stack.item), drop.stack.count));
    }
    for primed in primings {
        let [x, y, z] = primed.position.map(|axis| axis.to_bits() as i64);
        let [dx, dy, dz] = primed.delta.map(|axis| axis.to_bits() as i64);
        out.push(format!("{label} primed {x},{y},{z} {dx},{dy},{dz} fuse={}", primed.fuse));
    }
}

fn run_script(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Option<(String, Shell)> = None;
    let mut rules = BlastRules { tnt_explodes: true, block_drops: true };
    for words in script_lines(script) {
        if words[0] == "scenario" {
            current = Some((words[1].to_owned(), Shell::new(words[2])));
            rules = BlastRules { tnt_explodes: true, block_drops: true };
            continue;
        }
        let (name, shell) = current.as_mut().expect("commands follow a scenario");
        if shell.setup(&words) {
            continue;
        }
        let level = &mut shell.level;
        match words[0] {
            "seed" => *level.random = LegacyRandom::new(number(&words, 1)),
            "rule" if words[1] == "tnt_explodes" => rules.tnt_explodes = number(&words, 2),
            "rays" => {
                let positions = level.exploded_positions(&blast(&words));
                let listed: String = positions.iter().map(|[x, y, z]| format!(" {x},{y},{z}")).collect();
                out.push(format!("{name} rays {}{listed}", positions.len()));
                out.push(format!("{name} rays random={}", level.random.next_long()));
            }
            "explode" => {
                let label = format!("{name} explode");
                let blast = blast(&words);
                let mut positions = level.exploded_positions(&blast);
                if blast.interacts_with_blocks() {
                    level.shuffle_blast(&mut positions);
                    let mut drops = BlastDrops::default();
                    for pos in positions.iter() {
                        let state = level.block(pos);
                        if !state.is_air() {
                            level.explosion_hit(pos, state, &blast, &rules, &mut drops, &mut Queued);
                        }
                    }
                    level.pop_blast_drops(drops);
                }
                if blast.fire {
                    level.explosion_fire(&positions);
                }
                level.update_light();
                flush(level, &label, &mut out);
                out.push(format!("{label} count={} random={}", positions.len(), level.random.next_long()));
            }
            "seen" => {
                let area = Aabb::new(vector(&words, 4), vector(&words, 7));
                out.push(format!("{name} seen {}", level.seen_percent(vector(&words, 1), &area, &calcite_physics::CollisionContext::empty()).to_bits() as i32));
            }
            "end" => out.push(format!("{name} end blocks={}", shell.blocks_hash())),
            other => panic!("unknown explosion script command {other}"),
        }
    }
    out
}

struct Queued;

impl BlastSpawns for Queued {
    fn award(&mut self, _: &mut LegacyRandom, _: &Level, _: [f64; 3], _: i32) {}

    fn prime(&mut self, level: &mut Level, primed: Primed) {
        level.queue_effect(Effect::Primed(primed));
    }
}

#[test]
fn explosions_match_vanilla() {
    let vanilla = run_java(MANIFEST_DIR, "tests/ExplosionParity.java", &[], SCRIPT.as_bytes());
    let ours = run_script(SCRIPT);
    compare_lines(&vanilla, &ours);
}
