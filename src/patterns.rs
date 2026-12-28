use crate::{crafting_terminal, storage};
use mod_api::*;

pub(crate) const GRID: usize = 9;
pub(crate) const DATA: &str = "ae2_pattern";
pub(crate) const PROCESSING_INPUTS: usize = 81;
pub(crate) const PROCESSING_OUTPUTS: usize = 27;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Crafting,
    Processing,
    Smithing,
    Stonecutting,
}

impl Mode {
    pub(crate) const ALL: [Self; 4] = [Self::Crafting, Self::Processing, Self::Smithing, Self::Stonecutting];

    pub(crate) fn item(self) -> &'static str {
        match self {
            Self::Crafting => "ae2:crafting_pattern",
            Self::Processing => "ae2:processing_pattern",
            Self::Smithing => "ae2:smithing_table_pattern",
            Self::Stonecutting => "ae2:stonecutting_pattern",
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Crafting => "crafting",
            Self::Processing => "processing",
            Self::Smithing => "smithing",
            Self::Stonecutting => "stonecutting",
        }
    }

    pub(crate) fn accepts(self, slot: usize) -> bool {
        match self {
            Self::Smithing => (3..6).contains(&slot),
            Self::Stonecutting => slot == 3,
            _ => slot < GRID,
        }
    }

    pub(crate) fn recipe_type(self) -> Option<&'static str> {
        match self {
            Self::Crafting => Some("minecraft:crafting"),
            Self::Smithing => Some("minecraft:smithing"),
            Self::Stonecutting => Some("minecraft:stonecutting"),
            Self::Processing => None,
        }
    }
}

pub(crate) struct Layout {
    pub(crate) mode: Mode,
    pub(crate) recipe: String, pub(crate) substitutions:u8,
    pub(crate) grid: Vec<Option<ItemStack>>,
    pub(crate) outputs: Vec<Option<ItemStack>>,
}

pub(crate) fn read_slots(host: &dyn Host, tag: &Tag, size: usize) -> Option<Vec<Option<ItemStack>>> {
    let Tag::List(slots) = tag else { return None; };
    if slots.len() != size { return None; }
    slots.iter().map(|entry| match entry {
        Tag::Compound(stack) if stack.is_empty() => Some(None),
        Tag::Compound(stack) => ItemStack::from_nbt(host, stack).map(Some),
        _ => None,
    }).collect()
}

/// Processing patterns made before the paginated editor had nine inputs and three outputs.
pub(crate) fn read_processing_slots(host: &dyn Host, tag: &Tag, size: usize, legacy: usize) -> Option<Vec<Option<ItemStack>>> {
    let Tag::List(entries) = tag else { return None; };
    if entries.len() != size && entries.len() != legacy { return None; }
    let mut slots = read_slots(host, tag, entries.len())?;
    slots.resize(size, None);
    Some(slots)
}

pub(crate) fn write_slots(host: &dyn Host, slots: &[Option<ItemStack>]) -> Option<Tag> {
    slots.iter().map(|slot| slot.as_ref().map_or_else(|| Some(Compound::new()), |stack| stack.to_nbt(host)).map(Tag::Compound))
        .collect::<Option<Vec<_>>>().map(Tag::List)
}

/// A slot showing an add-on's resource (`KeyType::Custom`). Its icon has no real amount and
/// `send_processing` can't deliver it, so such a pattern would lose the ingredient.
pub(crate) fn has_custom(host: &dyn Host, slots: &[Option<ItemStack>]) -> bool {
    slots.iter().flatten().filter_map(|stack| storage::display_key(host, stack))
        .any(|key| matches!(key.key_type(), crate::core::KeyType::Custom(_)))
}

pub(crate) fn layout(host: &dyn Host, pattern: &ItemStack) -> Option<Layout> {
    let id = pattern.item().id(host);
    if let Some((read,_))=crate::api::pattern_editor(&id) {
        let crate::api::ProcessingPattern{mut inputs,mut outputs}=read(host,pattern)?;
        if inputs.len()>PROCESSING_INPUTS||outputs.len()>PROCESSING_OUTPUTS
            ||inputs.iter().all(Option::is_none)||outputs.first()?.is_none(){return None;}
        inputs.resize(PROCESSING_INPUTS,None);
        outputs.resize(PROCESSING_OUTPUTS,None);
        return Some(Layout{mode:Mode::Processing,recipe:id,substitutions:0,grid:inputs,outputs});
    }
    let mode = Mode::ALL.into_iter().find(|mode| mode.item() == id)?;
    let components = Tag::Compound(pattern.components()?.into());
    let data = components.get("minecraft:custom_data")?.get(DATA)?;
    let grid = if mode == Mode::Processing {
        read_processing_slots(host, data.get("grid")?, PROCESSING_INPUTS, GRID)?
    } else { read_slots(host, data.get("grid")?, GRID)? };
    let substitutions=if let Some(Tag::Byte(flags))=data.get("substitutions"){*flags as u8 & 3}else{0};
    let mut result = Layout { mode, grid, substitutions, recipe: String::new(), outputs: Vec::new() };
    if mode == Mode::Processing {
        result.outputs = read_processing_slots(host, data.get("outputs")?, PROCESSING_OUTPUTS, 3)?;
        if result.outputs.first()?.is_none() || result.grid.iter().all(Option::is_none) { return None; }
    } else {
        let Tag::String(recipe) = data.get("recipe")? else { return None; };
        result.recipe = recipe.to_string().ok()?;
        if result.grid.iter().enumerate().any(|(slot, stack)| stack.as_ref().is_some_and(|stack| !mode.accepts(slot) || stack.count() != 1)) {
            return None;
        }
    }
    Some(result)
}

pub(crate) fn encode(host: &dyn Host, mode: Mode, recipe: Option<&RecipeMatch>, grid: &[Option<ItemStack>],
    outputs: &[Option<ItemStack>],substitutions:u8,
) -> Option<ItemStack> {
    let mut pattern = storage::item_stack(host, mode.item(), 1)?;
    let mut payload: Compound = [("grid".into(), write_slots(host, grid)?)].into();
    let mut lore = Vec::new();
    if mode == Mode::Processing {
        if grid.iter().all(Option::is_none) || outputs.first()?.is_none() { return None; }
        if has_custom(host, grid) || has_custom(host, outputs) { return None; }
        payload.insert("outputs".into(), write_slots(host, outputs)?);
        for output in outputs.iter().flatten() { lore.push(output_lore(host, output)); }
    } else {
        let recipe = recipe?;
        if substitutions!=0{payload.insert("substitutions".into(),Tag::Byte(substitutions as i8));}
        payload.insert("recipe".into(), Tag::String(recipe.recipe.to_string().as_str().into()));
        lore.push(output_lore(host, &recipe.output));
    }
    let data: Compound = [(DATA.into(), Tag::Compound(payload))].into();
    pattern.set_components([("minecraft:custom_data".into(), Tag::Compound(data))].into()).ok()?;
    let _ = pattern.set_display(host, None, &lore);
    storage::key_for_stack(host, &pattern)?;
    Some(pattern)
}

fn output_lore(host: &dyn Host, output: &ItemStack) -> Text {
    let id = output.item().id(host);
    let name = crate::terminal_view::display_component(host, output).unwrap_or_else(|| {
        let kind = if host.block_key(&id).is_some() { "block" } else { "item" };
        Text::translate(&format!("{kind}.{}", id.replace(':', ".")), Vec::new())
    });
    Text::translate("gui.ae2.horizon.pattern_result", vec![Text::literal(storage::displayed_fluid(output).map_or_else(||output.count().to_string(),|(_,amount)|crate::core::KeyType::Fluids.format_amount(i64::from(amount),crate::core::AmountFormat::Full))), name])
}

pub(crate) fn stonecutting(host: &dyn Host, input: &ItemStack, id: Option<&str>) -> Vec<RecipeMatch> {
    let recipes = host.recipes_of_type("minecraft:stonecutting");
    let item = input.item().id(host);
    let mut results: Vec<_> = recipes.iter().filter_map(|recipe| {
        if id.is_some_and(|id| recipe.id != id) { return None; }
        let Some(RecipeRule::Stonecutting { input: ingredient, result }) = &recipe.rule else { return None; };
        if (!ingredient.items.is_empty() && !ingredient.items.contains(&item)) || !ingredient.test(host, input) { return None; }
        Some(RecipeMatch::new(Identifier::parse(&recipe.id).ok()?, result.clone(), vec![None; GRID], 0.0, 0))
    }).collect();
    results.sort_by_key(|result| result.recipe.to_string());
    results
}

pub(crate) fn recipe(host: &dyn Host, level: LevelRef, mode: Mode, grid: &[Option<ItemStack>], id: Option<&str>) -> Option<RecipeMatch> {
    let matched = match mode {
        Mode::Crafting => crafting_terminal::recipe(host, level, grid)?,
        Mode::Smithing => {
            let kind = Identifier::parse("minecraft:smithing").ok()?;
            let inputs = RecipeInput::Smithing { template: grid.get(3)?.clone(), base: grid.get(4)?.clone(), addition: grid.get(5)?.clone() };
            let mut result = level.recipe_for(host, &kind, &inputs).ok()??;
            let mut remainders = vec![None; GRID];
            for (index, remainder) in result.remainders.into_iter().take(3).enumerate() { remainders[index + 3] = remainder; }
            result.remainders = remainders;
            result
        }
        Mode::Stonecutting => stonecutting(host, grid.get(3)?.as_ref()?, id).into_iter().next()?,
        Mode::Processing => return None,
    };
    id.is_none_or(|id| matched.recipe.to_string() == id).then_some(matched)
}
