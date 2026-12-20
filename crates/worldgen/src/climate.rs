use std::cmp::Ordering;

use crate::biome::{Biome, biome};
use crate::definition::{CLIMATE_BIOMES, CLIMATE_PRESETS};

const QUANTIZATION_FACTOR: f32 = 10000.0;
const CHILDREN_PER_NODE: usize = 19;
const DIMENSIONS: usize = 7;

pub type Space = [[i64; 2]; DIMENSIONS];
pub type Target = [i64; DIMENSIONS];

pub fn quantize(value: f32) -> i64 {
    (value * QUANTIZATION_FACTOR) as i64
}

pub fn target(values: [f32; 6]) -> Target {
    let [temperature, humidity, continentalness, erosion, depth, weirdness] = values.map(quantize);
    [temperature, humidity, continentalness, erosion, depth, weirdness, 0]
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LastResult(Option<u32>);

#[derive(Clone, Copy)]
enum Kind {
    Leaf { biome: Biome, entry: u32 },
    SubTree { start: u32, len: u32 },
}

struct Node {
    space: Space,
    kind: Kind,
}

#[derive(Default)]
struct Builder {
    nodes: Vec<Node>,
    children: Vec<u32>,
}

enum Boxes {
    Compact(Box<[[[i32; 2]; DIMENSIONS]]>),
    Wide(Box<[Space]>),
}

pub struct ParameterList {
    nodes: Box<[Kind]>,
    boxes: Boxes,
    leaf_order: Box<[u32]>,
    possible: Vec<Biome>,
}

impl ParameterList {
    pub fn preset(name: &str) -> Option<ParameterList> {
        let biomes: Vec<Biome> = CLIMATE_BIOMES.iter().map(|name| biome(name)).collect();
        CLIMATE_PRESETS
            .iter()
            .find(|preset| preset.name == name)
            .map(|preset| ParameterList::new(preset.entries.iter().map(|entry| (entry.space, biomes[entry.biome as usize])).collect()))
    }

    pub fn new(entries: Vec<(Space, Biome)>) -> ParameterList {
        assert!(!entries.is_empty(), "Need at least one value to build the search tree.");
        let mut tree = Builder::default();
        let mut possible = Vec::new();
        let mut compact = true;
        let mut leaves = Vec::with_capacity(entries.len());
        let mut leaf_order = vec![0; entries.len()].into_boxed_slice();
        for (entry, (space, biome)) in entries.into_iter().enumerate() {
            if !possible.contains(&biome) {
                possible.push(biome);
            }
            compact &= space.iter().flatten().all(|&bound| i32::try_from(bound).is_ok());
            leaves.push(tree.push(Node { space, kind: Kind::Leaf { biome, entry: entry as u32 } }));
        }
        let root = tree.build(leaves);
        tree.children.push(root);
        let nodes = tree.children.iter().enumerate().map(|(position, &index)| {
            let kind = tree.nodes[index as usize].kind;
            if let Kind::Leaf { entry, .. } = kind {
                leaf_order[entry as usize] = position as u32;
            }
            kind
        }).collect();
        let spaces = tree.children.iter().map(|&index| tree.space(index));
        let boxes = if compact {
            Boxes::Compact(spaces.map(|space| space.map(|pair| pair.map(|value| value as i32))).collect())
        } else {
            Boxes::Wide(spaces.copied().collect())
        };
        ParameterList { nodes, boxes, leaf_order, possible }
    }

    pub fn possible_biomes(&self) -> &[Biome] {
        &self.possible
    }

    pub fn find(&self, target: &Target, last: &mut LastResult) -> Biome {
        let leaf = match &self.boxes {
            Boxes::Compact(boxes) => self.closest(boxes, target, last.0),
            Boxes::Wide(boxes) => self.closest(boxes, target, last.0),
        };
        match self.nodes[leaf as usize] {
            Kind::Leaf { biome, entry } => {
                last.0 = Some(entry);
                biome
            }
            Kind::SubTree { .. } => unreachable!("searches end on leaves"),
        }
    }

    fn closest<T: Copy + Into<i64>>(&self, boxes: &[[[T; 2]; DIMENSIONS]], target: &Target, last: Option<u32>) -> u32 {
        let root = self.nodes.len() as u32 - 1;
        if root == 0 {
            return root;
        }
        let best = last
            .and_then(|entry| self.leaf_order.get(entry as usize))
            .map(|&leaf| (leaf, distance(&boxes[leaf as usize], target)));
        self.search(root, boxes, target, best).expect("the search tree always has a closest leaf").0
    }

    fn search<T: Copy + Into<i64>>(
        &self,
        node: u32,
        boxes: &[[[T; 2]; DIMENSIONS]],
        target: &Target,
        mut best: Option<(u32, i64)>,
    ) -> Option<(u32, i64)> {
        let Kind::SubTree { start, len } = self.nodes[node as usize] else {
            unreachable!("only branches need searching")
        };
        let mut distances = [0i64; CHILDREN_PER_NODE];
        let children = start..start + len;
        for (slot, space) in distances.iter_mut().zip(&boxes[start as usize..(start + len) as usize]) {
            *slot = distance(space, target);
        }
        for (child, &lower_bound) in children.zip(&distances) {
            if lower_bound < best.map_or(i64::MAX, |(_, distance)| distance) {
                best = match self.nodes[child as usize] {
                    Kind::Leaf { .. } => Some((child, lower_bound)),
                    Kind::SubTree { .. } => self.search(child, boxes, target, best),
                };
            }
        }
        best
    }
}

impl Builder {
    fn push(&mut self, node: Node) -> u32 {
        self.nodes.push(node);
        (self.nodes.len() - 1) as u32
    }

    fn space(&self, node: u32) -> &Space {
        &self.nodes[node as usize].space
    }

    fn build(&mut self, mut children: Vec<u32>) -> u32 {
        assert!(!children.is_empty(), "Need at least one child to build a node");
        if children.len() == 1 {
            return children[0];
        }
        if children.len() <= CHILDREN_PER_NODE {
            children.sort_by_key(|&child| magnitude(self.space(child)));
            return self.subtree(&children);
        }
        let mut min_cost = i64::MAX;
        let mut min_dimension = 0;
        let mut min_buckets = Vec::new();
        for dimension in 0..DIMENSIONS {
            children.sort_by(|&a, &b| compare(self.space(a), self.space(b), dimension, false));
            let buckets: Vec<(Space, Vec<u32>)> = bucketize(&children)
                .into_iter()
                .map(|bucket| (self.bounds(&bucket), bucket))
                .collect();
            let total_cost = buckets
                .iter()
                .fold(0i64, |total, (space, _)| total.wrapping_add(cost(space)));
            if min_cost > total_cost {
                min_cost = total_cost;
                min_dimension = dimension;
                min_buckets = buckets;
            }
        }
        min_buckets.sort_by(|a, b| compare(&a.0, &b.0, min_dimension, true));
        let built: Vec<u32> = min_buckets
            .into_iter()
            .map(|(_, bucket)| self.build(bucket))
            .collect();
        self.subtree(&built)
    }

    fn subtree(&mut self, children: &[u32]) -> u32 {
        assert!(children.len() <= CHILDREN_PER_NODE, "buckets never hold more nodes than a subtree takes");
        let space = self.bounds(children);
        let start = self.children.len() as u32;
        self.children.extend_from_slice(children);
        self.push(Node {
            space,
            kind: Kind::SubTree {
                start,
                len: children.len() as u32,
            },
        })
    }

    fn bounds(&self, children: &[u32]) -> Space {
        assert!(!children.is_empty(), "SubTree needs at least one child");
        let mut bounds = *self.space(children[0]);
        for &child in &children[1..] {
            for (bound, parameter) in bounds.iter_mut().zip(self.space(child)) {
                *bound = [parameter[0].min(bound[0]), parameter[1].max(bound[1])];
            }
        }
        bounds
    }
}

fn center(parameter: &[i64; 2], absolute: bool) -> i64 {
    let center = parameter[0].wrapping_add(parameter[1]) / 2;
    if absolute { center.wrapping_abs() } else { center }
}

fn magnitude(space: &Space) -> i64 {
    space
        .iter()
        .fold(0i64, |total, parameter| total.wrapping_add(center(parameter, true)))
}

fn compare(a: &Space, b: &Space, dimension: usize, absolute: bool) -> Ordering {
    (0..DIMENSIONS)
        .map(|offset| (dimension + offset) % DIMENSIONS)
        .map(|axis| center(&a[axis], absolute).cmp(&center(&b[axis], absolute)))
        .find(|ordering| ordering.is_ne())
        .unwrap_or(Ordering::Equal)
}

fn bucketize(nodes: &[u32]) -> Vec<Vec<u32>> {
    let exponent = (calcite_math::log(nodes.len() as f64 - 0.01) / calcite_math::log(CHILDREN_PER_NODE as f64)).floor();
    let expected = CHILDREN_PER_NODE.pow(exponent as u32);
    let mut buckets = Vec::new();
    let mut bucket = Vec::new();
    for &node in nodes {
        bucket.push(node);
        if bucket.len() >= expected {
            buckets.push(std::mem::take(&mut bucket));
        }
    }
    if !bucket.is_empty() {
        buckets.push(bucket);
    }
    buckets
}

fn cost(space: &Space) -> i64 {
    space.iter().fold(0i64, |total, parameter| {
        total.wrapping_add(parameter[1].wrapping_sub(parameter[0]).wrapping_abs())
    })
}

pub(crate) fn parameter_distance(parameter: &[i64; 2], target: i64) -> i64 {
    let above = target.wrapping_sub(parameter[1]).wrapping_add(1);
    let below = parameter[0].wrapping_sub(target);
    if above > 0 { above } else { below.max(0) }
}

fn distance<T: Copy + Into<i64>>(space: &[[T; 2]; DIMENSIONS], target: &Target) -> i64 {
    space.iter().zip(target).fold(0i64, |total, (parameter, &value)| {
        let distance = parameter_distance(&parameter.map(Into::into), value);
        total.wrapping_add(distance.wrapping_mul(distance))
    })
}
