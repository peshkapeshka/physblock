//! Read-only JEI views of actual engine recipes, never new game serializers.
//! Source: CreateJEI.loadCategories, MechanicalPressBlockEntity.canCompress
//! and AllRecipeTypes.shouldIgnoreInAutomation (Create 6.0.10-280, MIT).
//! Match the same filters as the target Physblock consumers.

use mod_api::{ClientHost, Ingredient, ItemKey, Recipe, RecipeRule, serde_json::{Value,json}};
use crate::{index::{Builder,Disp,Rec}, recipes::Shape};
use std::{collections::HashMap, sync::Arc};
use super::View;

pub(crate) const STAGES:&[&str]=&[
 "create:fan_smoking","create:fan_blasting","create:automatic_shapeless",
 "create:automatic_packing","create:automatic_shaped","create:block_cutting",
 "create:automatic_brewing","create:mystery_conversion",
];
/// Our key for a stack given by its components (`stack_json`).
pub(super) const STACK:&str="jei_horizon:stack";
fn stack_json(item:&str,components:&str,subtype:bool)->Value {json!({STACK:{"item":item,"components":components,"subtype":subtype}})}
fn accepted(r:&Recipe)->bool { !r.id.ends_with("_manual_only") }
fn classify_crafting(r:&Recipe) -> (bool,bool,bool) {
    let n=r.ingredients.len();
    if r.group==TOOLBOX {return (false,false,false);}
    if r.results.len()!=1 || n==0 || !accepted(r) {return (false,false,false);}
    let ty=r.json.get("type").and_then(mod_api::serde_json::Value::as_str).unwrap_or("");
    let shapeless=ty=="minecraft:crafting_shapeless";
    let shaped=ty=="minecraft:crafting_shaped";
    let same=r.ingredients.iter().all(|i| *i==r.ingredients[0]);
    let square=shaped && r.json.get("pattern").and_then(mod_api::serde_json::Value::as_array)
        .is_some_and(|rows| match rows.len() {n @ (2|3)=>rows.iter().all(|v|v.as_str().is_some_and(|s|s.chars().count()==n && !s.contains(' '))),_=>false});
    let packing=(n==4||n==9)&&same&&(shapeless||square);
    let mixing=shapeless&&n>=2&&!packing;
    let crafter=shaped || shapeless&&n==1;
    (mixing,packing,crafter)
}
fn one_recipe(r:&Recipe)->Option<(&Ingredient,ItemKey)> {
    let [i]=r.ingredients.as_slice() else{return None};
    let [o]=r.results.as_slice() else{return None};
    if i.rule.is_some() || i.custom.is_some() || i.children.is_some() {return None;}
    Some((i,o.item()))
}
fn names(i:&Ingredient)->Vec<String> {
    if !i.order.is_empty() {return i.order.clone();}
    let mut items=i.items.iter().cloned().collect::<Vec<_>>();
    items.sort();
    items
}
/// `CreateJEI.doInputsMatch`: the first item the one takes is one the other takes.
fn inputs_match(a:&Ingredient,b:&Ingredient)->bool {
    names(a).first().is_some_and(|n|b.items.contains(n) || b.order.contains(n))
}
/// `fan_blasting`: smelting recipes no blasting recipe takes the input of, then blasting, less
/// those smoking makes the same of.
fn blasting(smelting:&[Recipe],blasting:&[Recipe],smoking:&[Recipe])->Vec<Recipe> {
    let smelting=smelting.iter().filter(|r|{
        let Some((i,_))=one_recipe(r) else {return false};
        !blasting.iter().filter_map(one_recipe).any(|(o,_)|inputs_match(i,o))
    });
    smelting.chain(blasting).filter(|r|{
        let Some((i,out))=one_recipe(r) else {return false};
        accepted(r) && !smoking.iter().filter_map(one_recipe).any(|(o,made)|made==out && inputs_match(i,o))
    }).cloned().collect()
}
/// `BlockCuttingCategory.condenseRecipes`: a recipe an ingredient, with all its results.
fn cutting(list:&[Recipe])->Vec<Recipe> {
    let mut at:HashMap<Vec<String>,usize>=HashMap::new();
    let mut out:Vec<Recipe>=Vec::new();
    for r in list.iter().filter(|r|accepted(r)) {
        let Some(RecipeRule::Stonecutting{input,result})=&r.rule else {continue};
        let n=*at.entry(names(input)).or_insert_with(||{
            let mut c=Recipe::new(r.id.clone(),"create:block_cutting",r.json.clone());
            c.ingredients=vec![input.clone()];
            out.push(c);
            out.len()-1
        });
        out[n].results.push(result.clone());
    }
    out
}
/// The game's own lists `source` and `extend` read for `kind`.
pub(crate) fn sources(kind:&str)->&'static [&'static str] {
    match kind {
        "create:automatic_shapeless"|"create:automatic_packing"|"create:automatic_shaped"=>&["minecraft:crafting"],
        "create:block_cutting"=>&["minecraft:stonecutting"],
        "create:fan_smoking"=>&["minecraft:smoking"],
        "create:fan_blasting"=>&["minecraft:smelting","minecraft:blasting","minecraft:smoking"],
        "create:crushing"=>&["create:milling"],
        "create:deploying"=>&["create:sandpaper_polishing","create:item_application"],
        _=>&[],
    }
}
const STRIPPING:&str="_via_vanilla_stripping";
pub(crate) const TOOLBOX:&str="create.toolbox.color";
/// What Create adds to the game's own list of `kind`.
pub(crate) fn extend(host:&dyn ClientHost,kind:&str,mut list:Arc<[Recipe]>,read:&dyn Fn(&str)->Arc<[Recipe]>)->Arc<[Recipe]> {
    // Without Create there is nothing to add.
    let has=|id:&str|item_key(host,id).is_some();
    let (before,after):(Vec<Recipe>,Vec<Recipe>)=match kind {
        "minecraft:crafting"=>(vec![],toolboxes(host)),
        // A millstone's recipes the crushing wheels have none of their own for.
        "create:crushing"=>{
            let first=|r:&Recipe|host.recipe_ingredient(&r.json.get("ingredients")?.get(0)?.to_string()).ok().flatten();
            let taken=list.iter().filter_map(first).collect::<Vec<_>>();
            (vec![],read("create:milling").iter().filter(|r|first(r).is_none_or(|i|!taken.iter().any(|t|inputs_match(&i,t)))).cloned().collect())
        }
        "create:deploying"=>{
            let mut own=Vec::new();
            for r in read("create:sandpaper_polishing").iter() {
                let Some(input)=r.json.get("ingredients").and_then(|i|i.get(0)) else {continue};
                own.push(like(&format!("{}_using_deployer",r.id),kind,r,vec![input.clone(),json!("#create:sandpaper")]));
            }
            for r in read("create:item_application").iter().filter(|r|accepted(r) && !r.id.ends_with(STRIPPING)) {
                let Some(used)=r.json.get("ingredients").and_then(Value::as_array) else {continue};
                own.push(like(&format!("{}_using_deployer",r.id),kind,r,used.clone()));
            }
            if list.iter().any(|r|!accepted(r)) {list=list.iter().filter(|r|accepted(r)).cloned().collect();}
            (vec![],own)
        }
        "create:item_application" if has("create:brass_hand")=>(vec![],stripping(host)),
        "create:filling" if has("create:spout")=>(vec![],vessels(host,true)),
        "create:emptying" if has("create:item_drain")=>(vessels(host,false),vec![]),
        _=>return list,
    };
    if before.is_empty() && after.is_empty() {return list;}
    // The list is ours alone: moved, not copied (the crafting one is thousands long).
    let blank=Recipe::new("","",Arc::new(Value::Null));
    let own:Vec<Recipe>=match Arc::get_mut(&mut list) {
        Some(l)=>l.iter_mut().map(|r|std::mem::replace(r,blank.clone())).collect(),
        None=>list.to_vec(),
    };
    before.into_iter().chain(own).chain(after).collect()
}
/// `r` as another type's recipe of `ingredients`.
fn like(id:&str,kind:&str,r:&Recipe,ingredients:Vec<Value>)->Recipe {
    let mut js=(*r.json).clone();
    if let Some(m)=js.as_object_mut() {
        m.insert("type".into(),json!(kind));
        m.insert("ingredients".into(),Value::Array(ingredients));
    }
    Recipe::new(id,kind,Arc::new(js))
}
fn item_key(host:&dyn ClientHost,id:&str)->Option<ItemKey> {host.item_key(&mod_api::Identifier::parse(id).ok()?)}
/// `ToolboxColoringRecipeMaker`.
fn toolboxes(host:&dyn ClientHost)->Vec<Recipe> {
    const COLOURS:&[&str]=&["white","orange","magenta","light_blue","yellow","lime","pink","gray","light_gray","cyan","purple","blue","green","red","black"];
    let brown="create:brown_toolbox";
    if item_key(host,brown).is_none() {return vec![];}
    COLOURS.iter().filter_map(|c|{
        let made=format!("create:{c}_toolbox");
        let stack=mod_api::ItemStack::new(item_key(host,&made)?,1)?;
        let tag=json!(format!("#c:dyes/{c}"));
        let dye=host.recipe_ingredient(&tag.to_string()).ok().flatten().filter(|i|!names(i).is_empty())
            .unwrap_or_else(||Ingredient::of(vec![format!("minecraft:{c}_dye")]));
        let mut r=Recipe::new(format!("create:{TOOLBOX}/{c}"),"minecraft:crafting",Arc::new(json!({"type":"minecraft:crafting_shapeless",
            "group":TOOLBOX,"category":"misc","ingredients":[brown,tag],"result":{"id":made}})));
        r.group=TOOLBOX.into();
        r.ingredients=vec![Ingredient::of(vec![brown.into()]),dye];
        r.results=vec![stack];
        Some(r)
    }).collect()
}
/// `LogStrippingFakeRecipes`. No host call answers `AxeItem.getAxeStrippingState`: every log's
/// stripped form is named for it.
fn stripping(host:&dyn ClientHost)->Vec<Recipe> {
    let Some(logs)=host.recipe_ingredient("\"#minecraft:logs\"").ok().flatten() else {return vec![]};
    let axe=stack_json("minecraft:iron_axe",r#"{"minecraft:custom_name":{translate:"create.recipe.item_application.any_axe",italic:0b},"minecraft:attribute_modifiers":[]}"#,false);
    names(&logs).into_iter().filter_map(|log|{
        let made=log.replacen(':',":stripped_",1);
        item_key(host,&made)?;
        Some(Recipe::new(format!("{made}{STRIPPING}"),"create:item_application",Arc::new(json!({"type":"create:item_application",
            "ingredients":[log,axe],"results":[{"id":made}]}))))
    }).collect()
}
/// `SpoutCategory.consumeRecipes` / `ItemDrainCategory.consumeRecipes`: buckets, then potions.
fn vessels(host:&dyn ClientHost,fill:bool)->Vec<Recipe> {
    let mut out=Vec::new();
    let mut push=|id:String,empty:Value,full:Value,fluid:&super::Fluid|{
        let (kind,used,made)=if fill {
            let mut f=json!({"fluid":fluid.id,"amount":fluid.amount});
            if let Some(c)=&fluid.components {f["components"]=c.clone();}
            ("create:filling",json!([empty,f]),json!([full]))
        } else {
            let mut f=json!({"id":fluid.id,"amount":fluid.amount});
            if let Some(c)=&fluid.components {f["components"]=c.clone();}
            ("create:emptying",json!([full]),json!([empty,f]))
        };
        out.push(Recipe::new(id,kind,Arc::new(json!({"type":kind,"ingredients":used,"results":made}))));
    };
    let as_item=|id:&str|if fill {json!({"id":id})} else {json!(id)};
    let vessel=|id:&str|if fill {json!(id)} else {json!({"id":id})};
    let milk=item_key(host,"minecraft:milk_bucket");
    for f in super::fluid_ids(host) {
        let bucket=host.fluid_bucket(&f).or_else(||milk.filter(|_|f.ends_with(":milk")));
        let Some(bucket)=bucket.map(|k|k.id(host).to_string()) else {continue};
        let name=f.replace(':',"_");
        let id=if fill {format!("create:fill_minecraft_bucket_with_{name}")} else {format!("create:empty_{}_of_{name}",bucket.replace(':',"_"))};
        push(id,vessel("minecraft:bucket"),as_item(&bucket),&super::Fluid::plain(&f));
    }
    let potions=host.registry_entries("minecraft:potion").unwrap_or_default();
    if potions.is_empty() || host.fluid_key("create:potion").is_none() {return out;}
    for (item,bottle) in [("minecraft:potion","regular"),("minecraft:splash_potion","splash"),("minecraft:lingering_potion","lingering")] {
        for p in &potions {
            let p=p.to_string();
            let mut f=potion_fluid(bottle,&p,true);
            f.amount=250;
            let id=format!("create:potions/{bottle}/{}",p.replace(':',"/"));
            push(id,vessel("minecraft:glass_bottle"),stack_json(item,&crate::subtypes::potion(&p),true),&f);
        }
    }
    out
}
/// The list of a derived category, from the game's lists `read` answers.
pub(crate) fn source(host:&dyn ClientHost,kind:&str,read:&dyn Fn(&str)->Arc<[Recipe]>)->Arc<[Recipe]> {
    match kind {
        "create:automatic_brewing"=>read("minecraft:brewing"),
        // Exact stock Create 6.0.10 MysteriousItemConversionCategory examples.
        // These are UI projections of genuine interactions, not registering recipes.
        "create:mystery_conversion"=>[
            ("create:empty_blaze_burner","create:blaze_burner"),
            ("create:peculiar_bell","create:haunted_bell"),
        ].into_iter().filter_map(|(input,result)|{
            use mod_api::Identifier;
            let a=Identifier::parse(input).ok()?;
            let z=Identifier::parse(result).ok()?;
            host.item_key(&a)?;
            host.item_key(&z)?;
            Some(Recipe::new(result.to_owned(),kind,Arc::new(json!({"input":input,"result":{"id":result}}))))
        }).collect(),
        "create:automatic_shapeless"|"create:automatic_packing"|"create:automatic_shaped" => {
            let index=match kind {"create:automatic_shapeless"=>0,"create:automatic_packing"=>1,_=>2};
            let all=read("minecraft:crafting");
            let mut list=all.iter().filter(|r|{
                let (x,y,z)=classify_crafting(r);[x,y,z][index]
            }).collect::<Vec<_>>();
            // `automatic_shaped` starts with the shapeless recipes of one ingredient.
            if index==2 {list.sort_by_key(|r|r.json.get("type").and_then(Value::as_str)==Some("minecraft:crafting_shaped"));}
            list.into_iter().cloned().collect()
        },
        "create:block_cutting"=>cutting(&read("minecraft:stonecutting")).into(),
        "create:fan_smoking"=>read("minecraft:smoking").iter().filter(|r|accepted(r) && one_recipe(r).is_some()).cloned().collect(),
        "create:fan_blasting"=>blasting(&read("minecraft:smelting"),&read("minecraft:blasting"),&read("minecraft:smoking")).into(),
        _=>Arc::from([]),
    }
}
pub(crate) fn convert(b:&mut Builder<'_>, cat:usize, category:&str,r:&Recipe)->Option<Rec> {
    if category=="create:automatic_brewing" {return brewing(b,cat,r);}
    if category=="create:mystery_conversion" {
        let input=b.resolve_custom_ingredient(r.json.get("input")?)?;
        let output=b.resolve_custom_result(r.json.get("result")?)?;
        let view=View::default();
        return Some(Rec{cat,id:r.id.clone(),inputs:vec![input],outputs:vec![vec![output]],shape:Shape{inputs:1,outputs:1,create:Some(view),..Default::default()},transfer:false,tags:vec![]});
    }
    let shaped=category=="create:automatic_shaped";
    let mut view=View::default();
    let (mut inputs, outputs)=match &r.rule {
        None =>{
            let mut inputs=r.ingredients.iter().map(|i|b.ingredient(i)).collect::<Vec<_>>();
            if shaped {
                let rows=r.json.get("pattern").and_then(mod_api::serde_json::Value::as_array);
                let cols=rows.and_then(|rows|rows.first()).and_then(mod_api::serde_json::Value::as_str).map(|s|s.chars().count()).unwrap_or(1);
                view.cols=cols;
                if let Some(rows)=rows {
                    let mut used=std::mem::take(&mut inputs).into_iter();
                    for row in rows {
                        let row=row.as_str()?;
                        for c in row.chars() { inputs.push(if c==' ' {Vec::new()} else {used.next()?}); }
                    }
                }
            }
            // Fifteen places at most, the results past them taking turns there.
            let mut outputs:Vec<Vec<Disp>>=Vec::new();
            for (n,s) in r.results.iter().enumerate() {
                let d=b.stack(s);
                if n<15 {outputs.push(vec![d]);} else {outputs[n%15].push(d);}
            }
            (inputs,outputs)
        }
        _=>return None,
    };
    if inputs.iter().all(Vec::is_empty) || outputs.is_empty() || (!shaped && inputs.iter().any(Vec::is_empty)){return None;}
    if category=="create:automatic_shapeless" {inputs=super::condense(inputs);}
    let shape=Shape{inputs:inputs.len(),outputs:outputs.len(),create:Some(view),..Default::default()};
    Some(Rec{cat,id:r.id.clone(), inputs, outputs, shape, transfer:false, tags:vec![]})
}

fn restricted(v:&Value,keys:&[&str])->bool {v.as_object().is_some_and(|m| m.keys().all(|k|keys.contains(&k.as_str())))}
fn bottle(v:&Value)->Option<&'static str> {
    match v.as_str()? {"minecraft:potion"=>Some("regular"),"minecraft:splash_potion"=>Some("splash"),"minecraft:lingering_potion"=>Some("lingering"),_=>None}
}
/// `PotionFluidHandler.getFluidFromPotionItem`, a bucket of it.
pub(super) fn potion_fluid(bottle:&str,potion:&str,water:bool)->super::Fluid {
    if water && bottle=="regular" && potion=="minecraft:water" {return super::Fluid::plain("minecraft:water");}
    super::Fluid{components:Some(json!({"minecraft:potion_contents":{"potion":potion},"create:potion_fluid_bottle_type":bottle})),
        ..super::Fluid::plain("create:potion")}
}
fn fluid(b:&Builder<'_>,bottle:&str,potion:&str)->Option<super::Fluid> {
    mod_api::Identifier::parse_namespaced(potion)?;
    let f=potion_fluid(bottle,potion,true);
    b.host.fluid_key(&f.id)?;
    Some(f)
}
fn brewing(b:&mut Builder<'_>,cat:usize,r:&Recipe)->Option<Rec> {
    if !restricted(&r.json,&["type","input","reagent","output","neoforge:conditions"]){return None;}
    let input = r.json.get("input")?;
    let output = r.json.get("output")?;
    let reagent = r.json.get("reagent")?;
    if !restricted(input,&["item","potion_contents"]) || !restricted(input.get("potion_contents")?,&["potions"])
        || !restricted(reagent,&["item"]) || !restricted(output,&["id","count","components"])
        || output.get("count").and_then(Value::as_u64).unwrap_or(1)!=1
        || !restricted(output.get("components")?,&["minecraft:potion_contents"])
        || !restricted(output.pointer("/components/minecraft:potion_contents")?,&["potion"]) { return None; }
    let in_f=fluid(b,bottle(input.get("item")?)?,input.pointer("/potion_contents/potions")?.as_str()?)?;
    let out_f=fluid(b,bottle(output.get("id")?)?,output.pointer("/components/minecraft:potion_contents/potion")?.as_str()?)?;
    // Output is truly fluid, not a fabricated bottle result. Access via uses of
    // the actual reagent or a mixer/basin catalyst in this item-only viewer.
    let ing=b.resolve_custom_ingredient(reagent.get("item")?)?;
    let view=View{fluids_in:vec![in_f],fluids_out:vec![out_f],heat:Some("heated".into()),..Default::default()};
    let shape=Shape{inputs:1,outputs:0,create:Some(view),..Default::default()};
    Some(Rec{cat,id:r.id.clone(),inputs:vec![ing],outputs:vec![],shape,transfer:false,tags:vec![]})
}
