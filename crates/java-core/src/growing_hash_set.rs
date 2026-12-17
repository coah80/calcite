use std::collections::HashSet;
use std::hash::Hash;

use crate::open_hash_map::JavaHash;

const NONE: u32 = u32::MAX;
const DEFAULT_CAPACITY: usize = 16;
const TREEIFY_THRESHOLD: usize = 8;
const UNTREEIFY_THRESHOLD: usize = 6;
const MIN_TREEIFY_CAPACITY: usize = 64;

#[derive(Clone, Copy)]
struct Links {
    next: u32,
    prev: u32,
    parent: u32,
    left: u32,
    right: u32,
    red: bool,
}

const UNLINKED: Links = Links { next: NONE, prev: NONE, parent: NONE, left: NONE, right: NONE, red: false };

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

pub struct GrowingHashSet<T> {
    keys: Vec<T>,
    hashes: Vec<i32>,
    links: Vec<Links>,
    table: Vec<u32>,
    trees: Vec<bool>,
    seen: HashSet<T>,
}

impl<T> Default for GrowingHashSet<T> {
    fn default() -> GrowingHashSet<T> {
        GrowingHashSet {
            keys: Vec::new(),
            hashes: Vec::new(),
            links: Vec::new(),
            table: Vec::new(),
            trees: Vec::new(),
            seen: HashSet::new(),
        }
    }
}

fn spread(hash: i32) -> i32 {
    hash ^ ((hash as u32) >> 16) as i32
}

impl<T: JavaHash + Hash + Clone> GrowingHashSet<T> {
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn contains(&self, key: &T) -> bool {
        self.seen.contains(key)
    }

    pub fn insert(&mut self, key: T) -> bool {
        if !self.seen.insert(key.clone()) {
            return false;
        }
        if self.table.is_empty() {
            self.resize();
        }
        let node = self.keys.len() as u32;
        let hash = spread(key.java_hash());
        self.keys.push(key);
        self.hashes.push(hash);
        self.links.push(UNLINKED);
        let bin = self.bin_of(hash);
        if self.table[bin] == NONE {
            self.table[bin] = node;
        } else if self.trees[bin] {
            self.put_tree(bin, node);
        } else {
            let mut last = self.table[bin];
            let mut count = 0;
            while self.links[last as usize].next != NONE {
                last = self.links[last as usize].next;
                count += 1;
            }
            self.links[last as usize].next = node;
            if count >= TREEIFY_THRESHOLD - 1 {
                self.treeify_bin(bin);
            }
        }
        if self.keys.len() > self.table.len() / 4 * 3 {
            self.resize();
        }
        true
    }

    pub fn into_ordered(self) -> Vec<T> {
        let mut slots: Vec<Option<T>> = self.keys.into_iter().map(Some).collect();
        let mut ordered = Vec::with_capacity(slots.len());
        for &head in &self.table {
            let mut node = head;
            while node != NONE {
                ordered.extend(slots[node as usize].take());
                node = self.links[node as usize].next;
            }
        }
        ordered
    }

    fn bin_of(&self, hash: i32) -> usize {
        hash as u32 as usize & (self.table.len() - 1)
    }

    fn chain(&self, head: u32) -> Vec<u32> {
        let mut nodes = Vec::new();
        let mut node = head;
        while node != NONE {
            nodes.push(node);
            node = self.links[node as usize].next;
        }
        nodes
    }

    fn resize(&mut self) {
        let old = std::mem::take(&mut self.table);
        let old_trees = std::mem::take(&mut self.trees);
        let capacity = if old.is_empty() { DEFAULT_CAPACITY } else { old.len() * 2 };
        self.table = vec![NONE; capacity];
        self.trees = vec![false; capacity];
        for (index, &head) in old.iter().enumerate() {
            if head == NONE {
                continue;
            }
            if self.links[head as usize].next == NONE {
                let bin = self.bin_of(self.hashes[head as usize]);
                self.table[bin] = head;
                continue;
            }
            let (low, high): (Vec<u32>, Vec<u32>) = self
                .chain(head)
                .into_iter()
                .partition(|&node| self.hashes[node as usize] as u32 as usize & old.len() == 0);
            let tree = old_trees[index];
            for (nodes, bin, other_empty) in [(&low, index, high.is_empty()), (&high, index + old.len(), low.is_empty())] {
                if nodes.is_empty() {
                    continue;
                }
                self.relink(nodes);
                self.table[bin] = nodes[0];
                if tree && nodes.len() > UNTREEIFY_THRESHOLD {
                    self.trees[bin] = true;
                    if !other_empty {
                        self.treeify(nodes);
                    }
                }
            }
        }
    }

    fn relink(&mut self, nodes: &[u32]) {
        for (position, &node) in nodes.iter().enumerate() {
            let links = &mut self.links[node as usize];
            links.prev = if position == 0 { NONE } else { nodes[position - 1] };
            links.next = nodes.get(position + 1).copied().unwrap_or(NONE);
        }
    }

    fn treeify_bin(&mut self, bin: usize) {
        if self.table.len() < MIN_TREEIFY_CAPACITY {
            self.resize();
            return;
        }
        let nodes = self.chain(self.table[bin]);
        self.relink(&nodes);
        self.trees[bin] = true;
        self.treeify(&nodes);
    }

    fn treeify(&mut self, nodes: &[u32]) {
        let mut root = NONE;
        for &node in nodes {
            let links = &mut self.links[node as usize];
            links.left = NONE;
            links.right = NONE;
            if root == NONE {
                links.parent = NONE;
                links.red = false;
                root = node;
                continue;
            }
            root = self.attach(root, node);
        }
        self.move_root_to_front(root);
    }

    fn attach(&mut self, root: u32, node: u32) -> u32 {
        let hash = self.hashes[node as usize];
        let mut at = root;
        loop {
            let side = if self.hashes[at as usize] < hash { Side::Right } else { Side::Left };
            let child = self.child(at, side);
            if child == NONE {
                self.set_child(at, side, node);
                self.links[node as usize].parent = at;
                return self.balance_insertion(root, node);
            }
            at = child;
        }
    }

    fn put_tree(&mut self, bin: usize, node: u32) {
        let mut root = self.table[bin];
        while self.links[root as usize].parent != NONE {
            root = self.links[root as usize].parent;
        }
        let hash = self.hashes[node as usize];
        let mut at = root;
        loop {
            let side = if self.hashes[at as usize] < hash { Side::Right } else { Side::Left };
            let child = self.child(at, side);
            if child != NONE {
                at = child;
                continue;
            }
            let after = self.links[at as usize].next;
            self.set_child(at, side, node);
            let links = &mut self.links[node as usize];
            links.next = after;
            links.parent = at;
            links.prev = at;
            self.links[at as usize].next = node;
            if after != NONE {
                self.links[after as usize].prev = node;
            }
            let root = self.balance_insertion(root, node);
            self.move_root_to_front(root);
            return;
        }
    }

    fn move_root_to_front(&mut self, root: u32) {
        let bin = self.bin_of(self.hashes[root as usize]);
        let first = self.table[bin];
        if root == first {
            return;
        }
        let Links { next, prev, .. } = self.links[root as usize];
        self.table[bin] = root;
        if next != NONE {
            self.links[next as usize].prev = prev;
        }
        if prev != NONE {
            self.links[prev as usize].next = next;
        }
        if first != NONE {
            self.links[first as usize].prev = root;
        }
        self.links[root as usize].next = first;
        self.links[root as usize].prev = NONE;
    }

    fn child(&self, node: u32, side: Side) -> u32 {
        let links = &self.links[node as usize];
        if side == Side::Left { links.left } else { links.right }
    }

    fn set_child(&mut self, node: u32, side: Side, child: u32) {
        let links = &mut self.links[node as usize];
        if side == Side::Left {
            links.left = child;
        } else {
            links.right = child;
        }
    }

    fn red(&self, node: u32) -> bool {
        node != NONE && self.links[node as usize].red
    }

    fn parent(&self, node: u32) -> u32 {
        if node == NONE { NONE } else { self.links[node as usize].parent }
    }

    fn balance_insertion(&mut self, mut root: u32, mut node: u32) -> u32 {
        self.links[node as usize].red = true;
        loop {
            let mut parent = self.parent(node);
            if parent == NONE {
                self.links[node as usize].red = false;
                return node;
            }
            let mut grand = self.parent(parent);
            if !self.red(parent) || grand == NONE {
                return root;
            }
            let side = if self.links[grand as usize].left == parent { Side::Left } else { Side::Right };
            let other = if side == Side::Left { Side::Right } else { Side::Left };
            let uncle = self.child(grand, other);
            if self.red(uncle) {
                self.links[uncle as usize].red = false;
                self.links[parent as usize].red = false;
                self.links[grand as usize].red = true;
                node = grand;
                continue;
            }
            if self.child(parent, other) == node {
                node = parent;
                root = self.rotate(root, node, side);
                parent = self.parent(node);
                grand = self.parent(parent);
            }
            if parent != NONE {
                self.links[parent as usize].red = false;
                if grand != NONE {
                    self.links[grand as usize].red = true;
                    root = self.rotate(root, grand, other);
                }
            }
        }
    }

    fn rotate(&mut self, mut root: u32, node: u32, toward: Side) -> u32 {
        let away = if toward == Side::Left { Side::Right } else { Side::Left };
        let pivot = self.child(node, away);
        if pivot == NONE {
            return root;
        }
        let inner = self.child(pivot, toward);
        self.set_child(node, away, inner);
        if inner != NONE {
            self.links[inner as usize].parent = node;
        }
        let above = self.links[node as usize].parent;
        self.links[pivot as usize].parent = above;
        if above == NONE {
            root = pivot;
            self.links[pivot as usize].red = false;
        } else if self.links[above as usize].left == node {
            self.links[above as usize].left = pivot;
        } else {
            self.links[above as usize].right = pivot;
        }
        self.set_child(pivot, toward, node);
        self.links[node as usize].parent = pivot;
        root
    }
}
