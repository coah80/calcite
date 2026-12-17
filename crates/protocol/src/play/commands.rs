use calcite_data::{entry_id,packets::play::clientbound};

use crate::{PacketWriter,Reader};

const LITERAL:u8=1;
const ARGUMENT:u8=2;
const EXECUTABLE:u8=4;
const SUGGESTIONS:u8=16;

pub fn commands(tree:&[u8])->Vec<u8>{
    PacketWriter::new(clientbound::COMMANDS).bytes(tree).finish()
}

#[derive(Default)]
pub struct CommandChanges {
    pub added:Vec<String>,
    pub removed:Vec<i32>,
}

pub fn root_commands(tree: &[u8]) -> Option<Vec<(i32, String)>> {
    Some(root_literals(tree)?.into_iter().map(|(id, name, _)| (id, name)).collect())
}

fn root_literals(tree: &[u8]) -> Option<Vec<(i32, String, &[u8])>> {
    let mut reader=Reader::new(tree);
    let count=reader.varint().ok()?;
    if count<=0||reader.u8().ok()?!=0{return None;}
    let n=reader.varint().ok()?;
    if !(0..count).contains(&n)||n>8192{return None;}
    let mut roots=Vec::new();
    for _ in 0..n{roots.push(reader.varint().ok()?);}
    let mut labels=Vec::new();
    for id in 1..count{
        if labels.len()==roots.len(){break;}
        let start = tree.len() - reader.remaining();
        let flags=reader.u8().ok()?;
        if flags&3!=LITERAL{break;}
        let children=reader.varint().ok()?;
        if !(0..count).contains(&children){return None;}
        for _ in 0..children{reader.varint().ok()?;}
        if flags&8!=0{reader.varint().ok()?;}
        let prefix = &tree[start..tree.len() - reader.remaining()];
        let name=reader.utf(32767).ok()?;
        if roots.contains(&id){labels.push((id,name,prefix));}
    }
    (labels.len()==roots.len()).then_some(labels)
}

pub fn plugin_commands(tree:&[u8],changes:&CommandChanges)->Vec<u8>{
    let labels=&changes.added;
    if labels.is_empty()&&changes.removed.is_empty(){return commands(tree);}
    let mut reader=Reader::new(tree);
    let nodes=reader.varint().expect("command node count");
    assert_eq!(reader.u8().expect("root flags"),0);
    let children=reader.varint().expect("root child count");
    let mut visible=Vec::new();
    for _ in 0..children {
        let id=reader.varint().expect("root child");
        if !changes.removed.contains(&id){visible.push(id);}
    }
    let remaining=reader.rest().strip_suffix(&[0]).expect("command root at index zero");
    let greedy=entry_id("minecraft:command_argument_type","minecraft:greedy_string").expect("greedy string parser");
    let ask=entry_id("minecraft:command_suggestion_type","minecraft:ask_server").expect("server suggestions");
    let literals = root_literals(tree).unwrap_or_default();
    let additions: Vec<_> = labels.iter().take(4096).map(|label| {
        let prefix = label.strip_prefix("minecraft:").and_then(|name| {
            literals.iter().find(|(_, key, _)| name == key).map(|(_, _, prefix)| *prefix)
        });
        (label, prefix)
    }).collect();
    let extra = additions.iter().map(|(_, prefix)| if prefix.is_some() { 1 } else { 2 }).sum::<i32>();
    let mut packet=PacketWriter::new(clientbound::COMMANDS);
    packet.varint(nodes + extra).u8(0).varint((visible.len() + additions.len()) as i32);
    for id in visible{packet.varint(id);}
    let mut next = nodes;
    for (_, prefix) in &additions {
        packet.varint(next);
        next += if prefix.is_some() { 1 } else { 2 };
    }
    packet.bytes(remaining);
    next = nodes;
    for (label, prefix) in additions {
        if let Some(prefix) = prefix {
            packet.bytes(prefix).utf(label, 256).expect("validated command name");
            next += 1;
            continue;
        }
        packet.u8(LITERAL|EXECUTABLE).varint(1).varint(next+1)
            .utf(label,256).expect("validated command name");
        packet.u8(ARGUMENT|EXECUTABLE|SUGGESTIONS).varint(0).utf("args",4).expect("argument")
            .varint(greedy as i32).varint(ask as i32);
        next += 2;
    }
    packet.varint(0).finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_literal_from_root_without_moving_nodes(){
        for level in 0..=4{
            let tree=calcite_data::command_tree(level,&[]);
            let labels=root_commands(tree).expect("generated literal root");
            let &(id,_)=labels.iter().find(|(_,s)|s=="list").unwrap();
            let changes=CommandChanges{removed:vec![id],..Default::default()};
            let packet=plugin_commands(tree,&changes);
            let mut reader=Reader::new(&packet);
            reader.varint().unwrap();
            let actual=root_commands(reader.rest()).unwrap();
            assert_eq!(actual,labels.into_iter().filter(|(i,_)|*i!=id).collect::<Vec<_>>());
        }
    }

    #[test]
    fn namespaced_literals_keep_signed_arguments_and_redirects() {
        for level in 0..=4 {
            let tree = calcite_data::command_tree(level, &[]);
            let roots = root_literals(tree).unwrap();
            let labels = ["msg", "tell", "list"];
            let added = labels.map(|name| format!("minecraft:{name}")).to_vec();
            let packet = plugin_commands(tree, &CommandChanges { added, ..Default::default() });
            let mut original = Reader::new(tree);
            let nodes = original.varint().unwrap();
            let mut reader = Reader::new(&packet);
            assert_eq!(reader.varint().unwrap(), clientbound::COMMANDS);
            assert_eq!(reader.varint().unwrap(), nodes+3);
            assert_eq!(reader.u8().unwrap(), original.u8().unwrap());
            let count = original.varint().unwrap();
            assert_eq!(reader.varint().unwrap(), count+3);
            for _ in 0..count { assert_eq!(reader.varint().unwrap(), original.varint().unwrap()); }
            for id in nodes..nodes+3 { assert_eq!(reader.varint().unwrap(), id); }
            assert_eq!(reader.bytes(original.remaining()-1).unwrap(), original.rest().strip_suffix(&[0]).unwrap());
            for name in labels {
                let prefix = roots.iter().find(|(_, label, _)| label == name).unwrap().2;
                assert_eq!(reader.bytes(prefix.len()).unwrap(), prefix);
                assert_eq!(reader.utf(256).unwrap(), format!("minecraft:{name}"));
            }
            assert_eq!(reader.varint().unwrap(), 0);
            reader.finish().unwrap();
        }
    }

    #[test]
    fn append_command_without_changing_existing_node_ids(){
        for level in 0..=4 {
            let tree=calcite_data::command_tree(level,&[]);
            assert_eq!(plugin_commands(tree,&CommandChanges::default()),commands(tree));
            let mut original=Reader::new(tree);
            let packet=plugin_commands(tree,&CommandChanges{added:vec!["test".to_owned()],..Default::default()});
            let mut reader=Reader::new(&packet);
            assert_eq!(reader.varint().unwrap(),clientbound::COMMANDS);
            let n=original.varint().unwrap();
            assert_eq!(reader.varint().unwrap(),n+2);
            assert_eq!(reader.u8().unwrap(),original.u8().unwrap());
            let children=original.varint().unwrap();
            assert_eq!(reader.varint().unwrap(),children+1);
            for _ in 0..children {assert_eq!(reader.varint().unwrap(),original.varint().unwrap());}
            assert_eq!(reader.varint().unwrap(),n);
            assert_eq!(reader.bytes(original.remaining()-1).unwrap(),original.rest().strip_suffix(&[0]).unwrap());
            assert_eq!(reader.u8().unwrap(),5);
            assert_eq!(reader.varint().unwrap(),1);
            assert_eq!(reader.varint().unwrap(),n+1);
            assert_eq!(reader.utf(256).unwrap(),"test");
            assert_eq!(reader.u8().unwrap(),22);
            assert_eq!(reader.varint().unwrap(),0);
            assert_eq!(reader.utf(256).unwrap(),"args");
            for (registry,key) in [("minecraft:command_argument_type","minecraft:greedy_string"),("minecraft:command_suggestion_type","minecraft:ask_server")] {
                assert_eq!(reader.varint().unwrap() as u32,entry_id(registry,key).unwrap());
            }
            assert_eq!(reader.varint().unwrap(),0);
            reader.finish().unwrap();
        }
    }
}
