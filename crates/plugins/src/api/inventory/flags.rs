use calcite_nbt::{Compound,Tag};
use std::collections::BTreeSet;
use crate::vm::{Execution,Fault,Member,Result,Value};
use crate::java::arg;
use super::set_tag;

const FLAG:&str="org/bukkit/inventory/ItemFlag";
pub(super) const DISPLAY:&str="io/papermc/paper/datacomponent/item/TooltipDisplay";
pub(super) const BUILDER:&str="io/papermc/paper/datacomponent/item/TooltipDisplay$Builder";
pub(super) const TOOLTIP:&str="minecraft:tooltip_display";
const ADDITIONAL:&[&str]=&[
    "banner_patterns","bees","block_entity_data","block_state","bundle_contents","charged_projectiles",
    "container","container_loot","firework_explosion","fireworks","instrument","map_id","potion_contents",
    "pot_decorations","tropical_fish/pattern","written_book_content",
];

fn hidden(name:&str)->Result<&'static [&'static str]>{
    Ok(match name{
        "HIDE_ENCHANTS"=>&["enchantments"],
        "HIDE_ATTRIBUTES"=>&["attribute_modifiers"],
        "HIDE_UNBREAKABLE"=>&["unbreakable"],
        "HIDE_DESTROYS"=>&["can_break"],
        "HIDE_PLACED_ON"=>&["can_place_on"],
        "HIDE_DYE"=>&["dyed_color"],
        "HIDE_ARMOR_TRIM"=>&["trim"],
        "HIDE_STORED_ENCHANTS"=>&["stored_enchantments"],
        "HIDE_ADDITIONAL_TOOLTIP"=>ADDITIONAL,
        _=>return Err(Fault::new("java/lang/IllegalArgumentException","invalid item flag")),
    })
}

fn hidden_components(tooltip:&Compound)->BTreeSet<String>{
    tooltip.list("hidden_components").unwrap_or_default().iter().filter_map(|entry|{
        if let Tag::String(key)=entry{Some(key.to_owned())}else{None}
    }).collect()
}

fn set_hidden(tooltip:&mut Compound,components:BTreeSet<String>){
    set_tag(tooltip,"hidden_components",(!components.is_empty()).then(||Tag::List(components.into_iter().map(Tag::String).collect())));
}

impl Execution<'_>{
    pub(super) fn display_value(&mut self,class:&str,tooltip:&Compound)->Result<Value>{
        let display=self.new_object(class)?;
        self.put(display,"hideTooltip",tooltip.boolean("hide_tooltip").unwrap_or(false).into())?;
        self.put(display,"splitLines",tooltip.boolean("split_lines").unwrap_or(true).into())?;
        let mut values=Vec::new();
        for name in hidden_components(tooltip){values.push(self.registry_entry(super::components::TYPE,&name)?);}
        let hidden=self.set(values)?;
        self.put(display,"hiddenComponents",hidden)?;
        Ok(display)
    }

    pub(super) fn display_data(&mut self,value:Value)->Result<Tag>{
        let mut tooltip=Compound::new();
        if self.field(value,"hideTooltip").truth(){tooltip.insert("hide_tooltip".into(),Tag::Byte(1));}
        if !self.field(value,"splitLines").truth(){tooltip.insert("split_lines".into(),Tag::Byte(0));}
        let mut keys=BTreeSet::new();
        for ty in self.iterable_items(self.field(value,"hiddenComponents"))?{
            keys.insert(self.text(self.field(ty,"registryKey"))?.to_owned());
        }
        set_hidden(&mut tooltip,keys);
        Ok(Tag::Compound(tooltip))
    }

    pub(super) fn display_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let value=match m.name{
            "tooltipDisplay"=>self.display_value(BUILDER,&Compound::new())?,
            "build"=>{
                let Tag::Compound(data)=self.display_data(this)?else{return Err(Fault::invalid("invalid tooltip"));};
                self.display_value(DISPLAY,&data)?
            }
            "hideTooltip"|"splitLines" if args.is_empty()=>self.field(this,m.name),
            "hideTooltip"|"splitLines"=>{
                self.put(this,m.name,arg(args,0)?)?;
                this
            }
            "hiddenComponents" if args.is_empty()=>{
                let items=self.iterable_items(self.field(this,m.name))?;
                self.set(items)?
            }
            "hiddenComponents"|"addHiddenComponents"=>{
                let keys=if m.name=="hiddenComponents"{self.set(Vec::new())?}else{self.field(this,"hiddenComponents")};
                for ty in self.iterable_items(arg(args,0)?)?{self.add_element(keys,ty,true)?;}
                self.put(this,"hiddenComponents",keys)?;
                this
            }
            _=>return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn item_flags(&mut self,m:Member<'_>,this:Value,args:&[Value],data:&mut Compound)->Result<Value>{
        let mut tooltip=data.compound(TOOLTIP).cloned().unwrap_or_default();
        let mut components=hidden_components(&tooltip);
        let has=|name:&str|->Result<bool>{Ok(hidden(name)?.iter().all(|s|components.contains(&format!("minecraft:{s}"))))};
        match m.name{
            "isHideTooltip"=>return Ok(tooltip.boolean("hide_tooltip").unwrap_or(false).into()),
            "setHideTooltip"=>set_tag(&mut tooltip,"hide_tooltip",arg(args,0)?.truth().then_some(Tag::Byte(1))),
            "hasItemFlag"=>return Ok(has(self.text(arg(args,0)?)?)?.into()),
            "getItemFlags"=>{
                let mut values=Vec::new();
                for &name in super::super::enums::variants(FLAG).unwrap_or_default(){
                    if has(name)?{values.push(self.enum_value(FLAG,name)?);}
                }
                return self.set(values);
            }
            _=>{
                for &flag in self.vm.heap.values(arg(args,0)?)?.iter(){
                    for name in hidden(self.text(flag)?)?{
                        let component=format!("minecraft:{name}");
                        if m.name=="addItemFlags"{components.insert(component);}else{components.remove(&component);}
                    }
                }
                set_hidden(&mut tooltip,components);
            }
        }
        set_tag(data,TOOLTIP,(!tooltip.is_empty()).then_some(Tag::Compound(tooltip)));
        self.set_item_data(this,data)?;
        Ok(Value::Null)
    }
}
