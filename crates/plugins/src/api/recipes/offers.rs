use super::super::location::illegal;
use super::super::entities::OFFER;
use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};

const FIELDS:[(&str,&str,&str);8]=[
    ("uses","getUses","setUses"),
    ("maxUses","getMaxUses","setMaxUses"),
    ("experienceReward","hasExperienceReward","setExperienceReward"),
    ("villagerExperience","getVillagerExperience","setVillagerExperience"),
    ("priceMultiplier","getPriceMultiplier","setPriceMultiplier"),
    ("demand","getDemand","setDemand"),
    ("specialPrice","getSpecialPrice","setSpecialPrice"),
    ("ignoreDiscounts","shouldIgnoreDiscounts","setIgnoreDiscounts"),
];

fn default_value(field:&str)->Value{
    match field{
        "priceMultiplier"=>Value::Float(0.0),
        "experienceReward"|"ignoreDiscounts"=>false.into(),
        _=>Value::Int(0),
    }
}

impl Execution<'_>{
    fn offer_ingredients(&mut self,offer:Value)->Result<Value>{
        let list=self.field(offer,"ingredients");
        if list!=Value::Null{return Ok(list);}
        let list=self.list(Vec::new())?;
        self.put(offer,"ingredients",list)?;
        Ok(list)
    }

    fn set_offer_ingredients(&mut self,offer:Value,items:Vec<Value>)->Result<()>{
        if items.len()>2{return Err(illegal("MerchantRecipe can only have maximum 2 ingredients"));}
        let copies=items.into_iter().map(|item|self.item_value(self.item_data(item)?.clone())).collect::<Result<Vec<_>>>()?;
        let list=self.list(copies)?;
        self.put(offer,"ingredients",list)
    }

    pub(super) fn merchant_offer_api(&mut self,m:Member<'_>,this:Value,args:&[Value])->Result<Option<Value>>{
        let first=||arg(args,0);
        if m.name=="<init>"{
            let source=first()?;
            if self.vm.heap.class(source)?==OFFER{
                for (field,_,_) in FIELDS{self.put(this,field,self.field(source,field))?;}
                let result=self.item_value(self.item_data(self.field(source,"result"))?.clone())?;
                self.put(this,"result",result)?;
                let items=self.iterable_items(self.field(source,"ingredients"))?;
                self.set_offer_ingredients(this,items)?;
                return Ok(Some(Value::Null));
            }
            let result=self.item_value(self.item_data(source)?.clone())?;
            self.put(this,"result",result)?;
            for (field,_,_) in FIELDS{self.put(this,field,default_value(field))?;}
            let order:&[&str]=match args.len(){
                2=>&["maxUses"],
                7=>&["uses","maxUses","experienceReward","villagerExperience","priceMultiplier","ignoreDiscounts"],
                _=>&["uses","maxUses","experienceReward","villagerExperience","priceMultiplier","demand","specialPrice","ignoreDiscounts"],
            };
            for (field,&value) in order.iter().zip(&args[1..]){self.put(this,field,value)?;}
            let ingredients=self.list(Vec::new())?;
            self.put(this,"ingredients",ingredients)?;
            return Ok(Some(Value::Null));
        }
        if let Some(&(field,_,_))=FIELDS.iter().find(|(_,getter,_)|*getter==m.name){
            let value=self.field(this,field);
            return Ok(Some(if value==Value::Null{default_value(field)}else{value}));
        }
        if let Some(&(field,_,_))=FIELDS.iter().find(|(_,_,setter)|*setter==m.name){
            self.put(this,field,first()?)?;
            return Ok(Some(Value::Null));
        }
        let result=match m.name{
            "addIngredient"=>{
                let list=self.offer_ingredients(this)?;
                let mut items=self.iterable_items(list)?;
                items.push(first()?);
                self.set_offer_ingredients(this,items)?;
                Value::Null
            }
            "removeIngredient"=>{
                let list=self.offer_ingredients(this)?;
                let mut items=self.iterable_items(list)?;
                let index=first()?.int()?;
                if index<0||index as usize>=items.len(){return Err(crate::vm::Fault::new("java/lang/IndexOutOfBoundsException",index.to_string()));}
                items.remove(index as usize);
                self.set_offer_ingredients(this,items)?;
                Value::Null
            }
            "setIngredients"=>{
                let items=self.iterable_items(first()?)?;
                self.set_offer_ingredients(this,items)?;
                Value::Null
            }
            "getIngredients"=>{
                let list=self.offer_ingredients(this)?;
                let items=self.iterable_items(list)?;
                let copies=items.into_iter().map(|item|self.item_value(self.item_data(item)?.clone())).collect::<Result<Vec<_>>>()?;
                self.list(copies)?
            }
            _=>return Ok(None),
        };
        Ok(Some(result))
    }
}
