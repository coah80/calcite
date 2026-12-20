use crate::dispatcher::Family;
use crate::tree::{NodeId, ROOT, Tree};

const OPTIONAL_OPEN: &str = "[";
const OPTIONAL_CLOSE: &str = "]";
const REQUIRED_OPEN: &str = "(";
const REQUIRED_CLOSE: &str = ")";
const OR: &str = "|";
const TO_ROOT: &str = "...";

fn redirect_text<P>(tree: &Tree<P>, target: NodeId) -> String {
    if target == ROOT {
        TO_ROOT.to_owned()
    } else {
        format!("-> {}", tree.node(target).usage_text())
    }
}

pub fn all_usage<F: Family>(
    tree: &Tree<F::Parser>,
    node: NodeId,
    source: &F::Source,
    restricted: bool,
) -> Vec<String> {
    let mut result = Vec::new();
    collect_usage::<F>(tree, node, source, &mut result, "", restricted);
    result
}

fn collect_usage<F: Family>(
    tree: &Tree<F::Parser>,
    id: NodeId,
    source: &F::Source,
    result: &mut Vec<String>,
    prefix: &str,
    restricted: bool,
) {
    let node = tree.node(id);
    if restricted && !F::can_use(source, id, node.flags.level) {
        return;
    }
    if node.flags.executable {
        result.push(prefix.to_owned());
    }
    if let Some(redirect) = node.redirect {
        let redirect = redirect_text(tree, redirect);
        result.push(if prefix.is_empty() {
            format!("{} {redirect}", node.usage_text())
        } else {
            format!("{prefix} {redirect}")
        });
        return;
    }
    for &child in node.children() {
        let usage = tree.node(child).usage_text();
        let prefix = if prefix.is_empty() {
            usage
        } else {
            format!("{prefix} {usage}")
        };
        collect_usage::<F>(tree, child, source, result, &prefix, restricted);
    }
}

pub fn smart_usage<F: Family>(
    tree: &Tree<F::Parser>,
    node: NodeId,
    source: &F::Source,
) -> Vec<(NodeId, String)> {
    let optional = tree.node(node).flags.executable;
    tree.node(node)
        .children()
        .iter()
        .filter_map(|&child| {
            smart_child_usage::<F>(tree, child, source, optional, false).map(|usage| (child, usage))
        })
        .collect()
}

fn smart_child_usage<F: Family>(
    tree: &Tree<F::Parser>,
    id: NodeId,
    source: &F::Source,
    optional: bool,
    deep: bool,
) -> Option<String> {
    let node = tree.node(id);
    if !F::can_use(source, id, node.flags.level) {
        return None;
    }
    let own = node.usage_text();
    let own = if optional {
        format!("{OPTIONAL_OPEN}{own}{OPTIONAL_CLOSE}")
    } else {
        own
    };
    if deep {
        return Some(own);
    }
    let child_optional = node.flags.executable;
    if let Some(redirect) = node.redirect {
        return Some(format!("{own} {}", redirect_text(tree, redirect)));
    }
    let children: Vec<NodeId> = node
        .children()
        .iter()
        .copied()
        .filter(|&child| F::can_use(source, child, tree.node(child).flags.level))
        .collect();
    match children.as_slice() {
        [] => {}
        [only] => {
            if let Some(usage) =
                smart_child_usage::<F>(tree, *only, source, child_optional, child_optional)
            {
                return Some(format!("{own} {usage}"));
            }
        }
        _ => {
            let mut child_usage: Vec<String> = Vec::new();
            for &child in &children {
                if let Some(usage) = smart_child_usage::<F>(tree, child, source, child_optional, true)
                    && !child_usage.contains(&usage)
                {
                    child_usage.push(usage);
                }
            }
            if child_usage.len() == 1 {
                let usage = child_usage.remove(0);
                let usage = if child_optional {
                    format!("{OPTIONAL_OPEN}{usage}{OPTIONAL_CLOSE}")
                } else {
                    usage
                };
                return Some(format!("{own} {usage}"));
            }
            if child_usage.len() > 1 {
                let (open, close) = if child_optional {
                    (OPTIONAL_OPEN, OPTIONAL_CLOSE)
                } else {
                    (REQUIRED_OPEN, REQUIRED_CLOSE)
                };
                let names: Vec<String> = children
                    .iter()
                    .map(|&child| tree.node(child).usage_text())
                    .collect();
                return Some(format!("{own} {open}{}{close}", names.join(OR)));
            }
        }
    }
    Some(own)
}
