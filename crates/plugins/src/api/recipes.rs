use super::location::illegal;
use crate::java::arg;
use crate::Item;
use crate::vm::{Data, Execution, Member, Result, Value};
use calcite_data::{CraftedStack, CraftingRule, Ingredient, RecipeData, SmithingResult, StationInput};
use calcite_items::ItemStack;

pub(super) const SHAPED: &str = "org/bukkit/inventory/ShapedRecipe";
pub(super) const CHOICE: &str = "org/bukkit/inventory/RecipeChoice";
pub(super) const EXACT_CHOICE: &str = "org/bukkit/inventory/RecipeChoice$ExactChoice";
pub(super) const MATERIAL_CHOICE: &str = "org/bukkit/inventory/RecipeChoice$MaterialChoice";

pub(super) const SHAPELESS: &str = "org/bukkit/inventory/ShapelessRecipe";
pub(super) const RECIPE: &str = "org/bukkit/inventory/Recipe";
pub(crate) const ITERATOR: &str = "org/bukkit/craftbukkit/inventory/RecipeIterator";
pub(super) const CRAFTING: &str = "org/bukkit/inventory/CraftingRecipe";
const CATEGORY: &str = "org/bukkit/inventory/recipe/CraftingBookCategory";

mod cooking;
mod offers;
pub(super) mod smithing;

pub(super) fn native(class: &str) -> bool {
    matches!(class, SHAPED | SHAPELESS | RECIPE | CRAFTING | CHOICE | MATERIAL_CHOICE | EXACT_CHOICE | ITERATOR | super::entities::OFFER)
        || smithing::native(class) || cooking::native(class)
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    let keyed=matches!(name,SHAPED|SHAPELESS|smithing::TRANSFORM|smithing::TRIM|smithing::SMITHING|cooking::STONECUTTING)||cooking::cooking_class(name);
    match target {
        RECIPE => keyed||name==super::entities::OFFER,
        "org/bukkit/Keyed" => keyed,
        CRAFTING => matches!(name,SHAPED|SHAPELESS),
        smithing::SMITHING => matches!(name,smithing::TRANSFORM|smithing::TRIM),
        cooking::COOKING => cooking::cooking_class(name),
        _ => false,
    }
}

impl Execution<'_> {
    fn material_choice(&mut self, ids: &[u32]) -> Result<Value> {
        let values = ids.iter().map(|&id| Value::Int(id as i32)).collect();
        self.allocate(MATERIAL_CHOICE, Data::Values(values))
    }

    pub(super) fn crafting_recipe(&mut self, name: &str, rule: &CraftingRule, item: Option<u32>) -> Result<Value> {
        let (class, result) = match rule {
            CraftingRule::Shaped { result, .. } => (SHAPED, result),
            CraftingRule::Shapeless { result, .. } => (SHAPELESS, result),
            _ => return Ok(Value::Null),
        };
        if item.is_some_and(|id| id != result.item) {
            return Ok(Value::Null);
        }
        let output = self.crafted_value(result)?;
        let recipe = self.new_object(class)?;
        let ingredients = match rule {
            CraftingRule::Shaped { slots, width, .. } => {
                let mut choices = Vec::new();
                let mut rows = Vec::new();
                for row in slots.chunks(*width) {
                    let mut shape = String::new();
                    for slot in row {
                        if let Some(ids) = slot {
                            let symbol = b'a' + choices.len() as u8;
                            let letter = self.boxed("java/lang/Character", Value::Int(symbol.into()))?;
                            choices.push((letter, self.material_choice(ids)?));
                            shape.push(symbol as char);
                        } else {
                            shape.push(' ');
                        }
                    }
                    rows.push(self.string(shape)?);
                }
                let shape = self.allocate("[Ljava/lang/String;", Data::Values(rows))?;
                self.put(recipe, "shape", shape)?;
                self.allocate("java/util/LinkedHashMap", Data::Map(choices))?
            }
            CraftingRule::Shapeless { ingredients, .. } => {
                let choices = ingredients.iter().map(|ids| self.material_choice(ids)).collect::<Result<_>>()?;
                self.list(choices)?
            }
            _ => return Ok(Value::Null),
        };
        let key = self.key(name)?;
        self.put(recipe, "key", key)?;
        self.put(recipe, "result", output)?;
        self.put(recipe, "ingredients", ingredients)?;
        Ok(recipe)
    }

    fn crafted_value(&mut self, result: &CraftedStack) -> Result<Value> {
        let patch = ItemStack::wire_patch(&result.patch).map_err(|_| illegal("invalid recipe patch"))?;
        let stack = ItemStack::new(result.item, result.count, patch);
        self.item_value(Item::from_stack(&stack).ok_or_else(|| illegal("invalid recipe result"))?)
    }

    fn crafted_stack(&mut self, item: Value) -> Result<CraftedStack> {
        let stack = self.item_data(item)?.stack().ok_or_else(|| illegal("invalid recipe result"))?;
        self.recipe_stack(&stack)
    }

    fn recipe_stack(&mut self, stack: &ItemStack) -> Result<CraftedStack> {
        let patch = calcite_items::wire_patch_bytes(&stack.patch).into_boxed_slice();
        self.charge(patch.len() + 9)?;
        Ok(CraftedStack { item: stack.item, count: stack.count, patch })
    }

    fn station_input(&mut self, choice: Value) -> Result<StationInput> {
        if self.vm.heap.class(choice)? != EXACT_CHOICE {
            return Ok(self.recipe_ingredient(choice)?.into());
        }
        let values = self.vm.heap.values(choice)?.to_vec();
        let mut stacks = Vec::with_capacity(values.len());
        let mut choices = Vec::with_capacity(values.len());
        let mut items = Vec::with_capacity(values.len());
        for value in values {
            let stack = self.item_data(value)?.stack().ok_or_else(|| illegal("invalid exact ingredient"))?;
            items.push(stack.item);
            choices.push(self.recipe_stack(&stack)?);
            stacks.push(stack);
        }
        items.sort_unstable();
        items.dedup();
        let test: calcite_data::StackTest = std::sync::Arc::new(move |input| {
            input.downcast_ref::<ItemStack>().is_some_and(|stack| stacks.iter().any(|choice| choice.same_item_same_components(stack)))
        });
        Ok(StationInput { items: items.into(), exact: Some((choices.into(), test)) })
    }

    fn station_choice(&mut self, input: &StationInput) -> Result<Value> {
        let Some((choices, _)) = &input.exact else { return self.material_choice(&input.items) };
        let stacks = choices.iter().map(|stack| self.crafted_value(stack)).collect::<Result<_>>()?;
        self.allocate(EXACT_CHOICE, Data::Values(stacks))
    }

    fn exact_with_data(&self, choice: Value) -> Result<bool> {
        Ok(self.vm.heap.class(choice).ok()==Some(EXACT_CHOICE)
            && self.vm.heap.values(choice)?.iter().any(|&stack|self.item_data(stack).is_ok_and(|item|!item.encoded.is_empty())))
    }

    fn resend_recipes(&self) {
        if let Some(server)=self.server.as_deref(){server.resend_recipes();}
    }

    fn add_station(&mut self, recipe: Value) -> Result<Option<bool>> {
        if let Some(added) = self.add_cooking(recipe)? {
            return Ok(Some(added));
        }
        self.add_smithing(recipe)
    }

    fn recipe_object(&mut self, data: &RecipeData, id: u16, item: Option<u32>) -> Result<Value> {
        let name = &data.recipe(id).name;
        if let Some(cooking) = data.cooking_recipe(id) {
            if item.is_some_and(|id| id != cooking.result.item) { return Ok(Value::Null); }
            return self.cooking_object(name, cooking);
        }
        if let Some(cutting) = data.stonecutter_recipe(id) {
            if item.is_some_and(|id| id != cutting.result.item) { return Ok(Value::Null); }
            return self.stonecutting_object(name, cutting);
        }
        if let Some(smithing) = data.smithing_recipe(id) {
            let result = match &smithing.result { SmithingResult::Transform(stack) => Some(stack.item), SmithingResult::Trim(_) => None };
            if item.is_some_and(|id| Some(id) != result) { return Ok(Value::Null); }
            return self.smithing_object(name, smithing);
        }
        self.crafting_recipe(name, data.rule(id), item)
    }

    fn ingredient_id(&self, material: Value) -> Result<Value> {
        let id = calcite_data::entry_id("minecraft:item", &self.material_key(material)?)
            .filter(|id| *id != 0)
            .ok_or_else(|| illegal("invalid ingredient"))?;
        Ok(Value::Int(id as i32))
    }

    fn single_material(&mut self,material:Value)->Result<Value>{
        self.allocate(MATERIAL_CHOICE,Data::Values(vec![self.ingredient_id(material)?]))
    }

    fn choice_stack(&mut self,choice:Value)->Result<Value>{
        if choice==Value::Null{return Ok(choice);}
        let Some(&first)=self.vm.heap.values(choice)?.first() else { return Ok(Value::Null) };
        if self.vm.heap.class(choice)?==EXACT_CHOICE {
            return self.item_value(self.item_data(first)?.clone());
        }
        let stack=ItemStack::new(first.int()? as u32,1,Default::default());
        self.item_value(Item::from_stack(&stack).ok_or_else(||illegal("invalid ingredient"))?)
    }

    fn choice_values(&mut self,choice:Value)->Result<Vec<Value>>{
        let entries=self.vm.heap.values(choice)?.to_vec();
        if self.vm.heap.class(choice)?==EXACT_CHOICE {
            return entries.into_iter().map(|v|self.item_value(self.item_data(v)?.clone())).collect();
        }
        let all=(self.vm.environment.registry)("minecraft:item");
        entries.into_iter().map(|v|self.material(all.get(v.int()? as usize).ok_or_else(||illegal("invalid ingredient"))?)).collect()
    }

    fn recipe_ingredient(&self, choice: Value) -> Result<Ingredient> {
        if self.vm.heap.class(choice)?==EXACT_CHOICE {
            let ids=self.vm.heap.values(choice)?.iter().map(|&v|{
                self.item_data(v)?.stack().map(|s|s.item).ok_or_else(||illegal("invalid exact ingredient"))
            }).collect::<Result<Vec<_>>>()?;
            return Ok(ids.into());
        }
        let ids = self.vm.heap.values(choice)?.iter()
            .map(|value| value.int().map(|id| id as u32)).collect::<Result<Vec<_>>>()?;
        Ok(Ingredient::from(ids))
    }

    fn shaped_rule(&self, recipe: Value, ingredients: Value, result: CraftedStack) -> Result<CraftingRule> {
        let shape = self.vm.heap.values(self.field(recipe, "shape"))?;
        let mut slots = Vec::new();
        for &row in shape.iter() {
            for symbol in self.text(row)?.encode_utf16() {
                let choice = self.pairs(ingredients)?.iter().find(|(key,_)| {
                    self.field(*key, "value") == Value::Int(symbol.into())
                });
                slots.push(match choice {
                    Some(&(_, value)) if value != Value::Null => Some(self.recipe_ingredient(value)?),
                    _ => None,
                });
            }
        }
        let height = shape.len();
        let width = slots.len().checked_div(height).ok_or_else(|| illegal("missing recipe shape"))?;
        Ok(CraftingRule::Shaped { width, height, slots: slots.into(), result })
    }

    pub(super) fn recipe_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let first = || arg(args, 0);
        if m.class==super::entities::OFFER&&let Some(value)=self.merchant_offer_api(m,this,args)?{return Ok(Some(value));}
        if smithing::native(m.class)&&let Some(value)=self.smithing_api(m,this,args)?{return Ok(Some(value));}
        if cooking::native(m.class)&&let Some(value)=self.cooking_api(m,this,args)?{return Ok(Some(value));}
        if m.name=="addRecipe"&&first()?==Value::Null{return Ok(Some(false.into()));}
        if m.name=="addRecipe"&&let Some(added)=self.add_station(first()?)?{
            if added{
                let key=self.text(self.field(first()?,"key"))?.to_owned();
                self.vm.bindings.recipes.insert(key,self.principal);
                self.resend_recipes();
            }
            return Ok(Some(added.into()));
        }
        let result = match m.name {
            "empty" if m.class==CHOICE=>self.material_choice(&[])?,
            "clone" if matches!(m.class,EXACT_CHOICE|MATERIAL_CHOICE|CHOICE)=>self.clone_choice(this)?,
            "exactChoice" if m.class==CHOICE => {
                let list=if let Some(&rest)=args.get(1){
                    let mut stacks=vec![first()?];
                    stacks.extend_from_slice(&self.vm.heap.values(rest)?);
                    self.list(stacks)?
                }else{first()?};
                let choice=self.new_object(EXACT_CHOICE)?;
                self.recipe_api(Member::new(EXACT_CHOICE,"<init>","(Ljava/util/List;)V"),choice,&[list])?;
                choice
            }
            "<init>" if matches!(m.class, SHAPED | SHAPELESS) => {
                let (key,result)=if args.len()==1{(self.random_key()?,first()?)}else{(first()?,arg(args,1)?)};
                let result = self.item_value(self.item_data(result)?.clone())?;
                let ingredients = if m.class == SHAPED {
                    self.allocate("java/util/LinkedHashMap", Data::Map(Vec::new()))?
                } else { self.list(Vec::new())? };
                self.put(this, "key", key)?;
                self.put(this, "result", result)?;
                self.put(this, "ingredients", ingredients)?;
                Value::Null
            }
            "<init>" if matches!(m.class,MATERIAL_CHOICE|EXACT_CHOICE) => {
                let source=first()?;
                let choices=match self.vm.heap.class(source)?{
                    super::inventory::MATERIAL|super::inventory::STACK|super::inventory::CRAFT_STACK=>vec![source],
                    super::tags::TAG=>{
                        let set=self.virtual_call(source,"getValues","()Ljava/util/Set;",&[])?;
                        self.iterable_items(set)?
                    }
                    _=>self.iterable_items(source)?,
                };
                if choices.is_empty(){return Err(illegal("recipe choice is empty"));}
                let mut values=Vec::with_capacity(choices.len());
                for choice in choices{
                    values.push(if m.class==EXACT_CHOICE{
                        self.item_value(self.item_data(choice)?.clone())?
                    }else{
                        self.ingredient_id(choice)?
                    });
                }
                self.object_mut(this)?.data=Data::Values(values);
                Value::Null
            }
            "shape" if m.class == SHAPED => {
                let rows = self.vm.heap.values(first()?)?.to_vec();
                if !(1..=3).contains(&rows.len()) { return Err(illegal("invalid recipe height")); }
                let width = self.text(rows[0])?.encode_utf16().count();
                let mut symbols = Vec::new();
                for &row in &rows {
                    let chars = self.text(row)?.encode_utf16();
                    if !(1..=3).contains(&width) || chars.clone().count() != width {
                        return Err(illegal("invalid recipe width"));
                    }
                    symbols.extend(chars.filter(|&ch| ch != 32));
                }
                let old = self.field(this, "ingredients");
                let choices = self.allocate("java/util/LinkedHashMap",Data::Map(Vec::new()))?;
                for symbol in symbols {
                    let key = self.boxed("java/lang/Character",Value::Int(symbol.into()))?;
                    let value = self.pairs(old)?.iter().find(|(k,_)| self.equal(*k,key))
                        .map_or(Value::Null, |&(_,v)| v);
                    self.map_put(choices,key,value)?;
                }
                let shape = self.allocate("[Ljava/lang/String;", Data::Values(rows))?;
                self.put(this,"shape",shape)?;
                self.put(this,"ingredients",choices)?;
                this
            }
            "setIngredient" if m.class == SHAPED => {
                let key = self.boxed("java/lang/Character",first()?)?;
                let choices = self.field(this,"ingredients");
                if !self.pairs(choices)?.iter().any(|(k,_)| self.equal(*k,key)) {
                    return Err(illegal("symbol is absent from recipe shape"));
                }
                let material = arg(args,1)?;
                let choice = match self.vm.heap.class(material)? {
                    MATERIAL_CHOICE|EXACT_CHOICE => material,
                    super::inventory::MATERIAL => self.single_material(material)?,
                    super::inventory::STACK | super::inventory::CRAFT_STACK => {
                        let stack = self.item_data(material)?.stack().ok_or_else(|| illegal("invalid ingredient"))?;
                        self.material_choice(&[stack.item])?
                    }
                    _ => return Ok(None),
                };
                self.map_put(choices,key,choice)?;
                this
            }
            "getRecipe" => {
                let data = calcite_data::recipes();
                let key = first()?;
                let Some(id) = data.id_of(self.text(key)?) else { return Ok(Some(Value::Null)) };
                self.recipe_object(&data, id, None)?
            }
            "getRecipesFor"|"recipeIterator" => {
                let item=if m.name=="recipeIterator"{None}else{
                    Some(self.item_data(first()?)?.stack().ok_or_else(||illegal("invalid recipe result"))?.item)
                };
                let data = calcite_data::recipes();
                self.charge(data.rules.len())?;
                let mut found = Vec::new();
                for (id, entry) in data.recipes.iter().enumerate() {
                    if entry.name.is_empty() { continue; }
                    let recipe = self.recipe_object(&data, id as u16, item)?;
                    if recipe != Value::Null {
                        found.push(recipe);
                    }
                }
                if item.is_none(){
                    let iterator=self.allocate(ITERATOR,Data::Values(found))?;
                    self.put(iterator,"cursor",Value::Int(0))?;
                    iterator
                }else{self.list(found)?}
            }
            "getChoiceList" => self.list(self.vm.heap.values(self.field(this, "ingredients"))?.to_vec())?,
            "getChoiceMap"|"getIngredientMap" => {
                let mut choices = self.pairs(self.field(this, "ingredients"))?.to_vec();
                if m.name=="getIngredientMap"{
                    for (_,choice) in &mut choices{*choice=self.choice_stack(*choice)?;}
                }
                self.allocate("java/util/LinkedHashMap", Data::Map(choices))?
            }
            "getShape" => {
                let shape = self.vm.heap.values(self.field(this, "shape"))?.to_vec();
                self.allocate("[Ljava/lang/String;", Data::Values(shape))?
            }
            "getItemStack"=>self.choice_stack(this)?,
            "getChoices"=>{
                let choices=self.choice_values(this)?;
                self.list(choices)?
            }
            "test" if matches!(self.vm.heap.class(this)?,MATERIAL_CHOICE|EXACT_CHOICE)=>{
                let item=self.item_data(first()?)?;
                if self.vm.heap.class(this)?==EXACT_CHOICE{
                    self.vm.heap.values(this)?.iter().any(|&v|self.item_data(v).is_ok_and(|other|other.similar(item))).into()
                }else{
                    let ids=self.vm.heap.values(this)?;
                    item.stack().is_some_and(|s|ids.contains(&Value::Int(s.item as i32))).into()
                }
            }
            "getUses" => self.field(this, "uses"),
            "getMaxUses" => self.field(this, "maxUses"),
            "getKey" => self.field(this, "key"),
            "getResult" if self.vm.heap.class(this)? == smithing::TRIM => self.item_value(Item::empty())?,
            "getResult" => self.item_value(self.item_data(self.field(this, "result"))?.clone())?,
            "addIngredient" if m.descriptor.contains("Lorg/bukkit/Material;")||m.descriptor.contains("Lorg/bukkit/inventory/RecipeChoice;") => {
                let (count, material) = match args {
                    [material] => (1, *material),
                    [Value::Int(count), material] => (*count, *material),
                    _ => return Ok(None),
                };
                let list = self.field(this, "ingredients");
                if !(1..=9).contains(&count)
                    || self.vm.heap.values(list)?.len() + count as usize > 9
                {
                    return Err(illegal("invalid shapeless recipe size"));
                }
                for _ in 0..count {
                    let choice=if matches!(self.vm.heap.class(material)?,EXACT_CHOICE|MATERIAL_CHOICE){material}else{self.single_material(material)?};
                    self.add_element(list, choice, false)?;
                }
                this
            }
            "addRecipe" if self.is_instance(first()?,SHAPED)?||self.is_instance(first()?,SHAPELESS)? => {
                let recipe = first()?;
                let key = self.text(self.field(recipe, "key"))?.to_owned();
                let result = self.crafted_stack(self.field(recipe, "result"))?;
                let choices = self.field(recipe, "ingredients");
                let shaped=self.is_instance(recipe,SHAPED)?;
                let inputs=if shaped{
                    self.pairs(choices)?.iter().map(|&(_,choice)|choice).collect::<Vec<_>>()
                }else{self.vm.heap.values(choices)?.to_vec()};
                for choice in inputs{
                    if self.exact_with_data(choice)?{
                        return Ok(Some(false.into()));
                    }
                }
                let rule = if shaped {
                    self.shaped_rule(recipe, choices, result)?
                } else {
                    let ingredients = self.vm.heap.values(choices)?.iter()
                        .map(|&choice| self.recipe_ingredient(choice)).collect::<Result<_>>()?;
                    CraftingRule::Shapeless { ingredients, result }
                };
                let added = RecipeData::add_crafting(&key, rule);
                if added {
                    self.vm.bindings.recipes.insert(key, self.principal);
                    self.resend_recipes();
                }
                added.into()
            }
            "addRecipe" if self.is_instance(first()?,RECIPE)? => false.into(),
            "removeRecipe" => {
                let key = self.text(first()?)?.to_owned();
                let removed=self.vm.bindings.recipes.remove(&key).is_some()&&RecipeData::remove(&key);
                if removed{self.resend_recipes();}
                removed.into()
            }
            "updateRecipes" => {
                self.resend_recipes();
                Value::Null
            }
            "getCategory" if matches!(m.class,SHAPED|SHAPELESS|CRAFTING) => match self.field(this,"category"){
                Value::Null=>self.enum_value(CATEGORY,"MISC")?,
                category=>category,
            },
            "setCategory" if matches!(m.class,SHAPED|SHAPELESS|CRAFTING) => {
                if first()?==Value::Null{return Err(illegal("category cannot be null"));}
                self.put(this,"category",first()?)?;
                Value::Null
            }
            "getGroup" if matches!(m.class,SHAPED|SHAPELESS|CRAFTING) => match self.field(this,"group"){
                Value::Null=>self.string("")?,
                group=>group,
            },
            "setGroup" if matches!(m.class,SHAPED|SHAPELESS|CRAFTING) => {
                self.put(this,"group",first()?)?;
                Value::Null
            }
            "hasNext" if self.vm.heap.class(this)?==ITERATOR =>
                ((self.field(this,"cursor").int()? as usize)<self.vm.heap.values(this)?.len()).into(),
            "next" if self.vm.heap.class(this)?==ITERATOR => {
                let index=self.field(this,"cursor").int()?;
                let recipe=self.vm.heap.values(this)?.get(index as usize).copied()
                    .ok_or_else(||crate::vm::Fault::new("java/util/NoSuchElementException","no more recipes"))?;
                self.put(this,"cursor",Value::Int(index+1))?;
                self.put(this,"last",recipe)?;
                recipe
            }
            "remove" if self.vm.heap.class(this)?==ITERATOR => {
                let recipe=self.field(this,"last");
                if recipe==Value::Null{return Err(crate::vm::Fault::new("java/lang/IllegalStateException","no current recipe"));}
                let key=self.text(self.field(recipe,"key"))?.to_owned();
                self.vm.bindings.recipes.remove(&key);
                if RecipeData::remove(&key){self.resend_recipes();}
                self.put(this,"last",Value::Null)?;
                Value::Null
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
