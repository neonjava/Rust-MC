//! Running the `effect` and `attribute` commands.
//!
//! Why: operators and maps set effects and numbers of players by hand, and it is
//! how both are compared with the official server.
//! Done: both commands with all their forms for players, with the official
//! texts.
//! TODO: mobs as targets, once selectors can name them.
//!
//! Sources: replies of the official Java 26.3 server
//! (docs/provenance/effects.md).

use super::super::Game;
use super::super::attributes::{Attribute, Modifier};
use super::super::commands::{AttributeAction, EffectAction};
use super::super::effects::{Effect, EffectKind};
use super::super::texts::{Mistake, text, translated};
use super::{Outcome, Sender};
use crate::commands::TargetSelector;
use crate::server::connection::ConnectionId;
use crate::storage::nbt::Tag;

impl Game {
    /// The answer `key` for one target or for many: `first`, then a name or their number, then
    /// `last`.
    fn told_of(&self, key: &str, targets: &[ConnectionId], first: Vec<Tag>, last: Vec<Tag>) -> Tag {
        let (number, those) = match targets {
            [one] => ("single", self.shown(*one)),
            many => ("multiple", Tag::Int(many.len() as i32)),
        };
        let with = first.into_iter().chain([those]).chain(last).collect();
        translated(&format!("{key}.{number}"), with)
    }

    pub(super) fn effect_command(&mut self, sender: Sender, action: EffectAction) -> Outcome {
        match action {
            EffectAction::Give {
                targets,
                kind,
                effect,
            } => self.give_command(sender, &targets, kind, effect),
            EffectAction::Clear { targets, kind } => {
                let targets = targets.unwrap_or(TargetSelector::Self_);
                let mut targets = self.resolve_entities(sender, &targets)?;
                targets.retain(|&id| match kind {
                    Some(kind) => self.take_effect(id, kind),
                    None => self.take_all_effects(id),
                });
                let what = match kind {
                    Some(_) => "commands.effect.clear.specific",
                    None => "commands.effect.clear.everything",
                };
                if targets.is_empty() {
                    return Err(Mistake::new(&format!("{what}.failed"), vec![]));
                }
                let name = kind.map(effect_name).into_iter().collect();
                let answer = self.told_of(&format!("{what}.success"), &targets, name, vec![]);
                self.done(sender, answer);
                Ok(())
            }
        }
    }

    fn give_command(
        &mut self,
        sender: Sender,
        targets: &TargetSelector,
        kind: EffectKind,
        effect: Effect,
    ) -> Outcome {
        const TICKS_PER_SECOND: u32 = 20;
        let mut targets = self.resolve_entities(sender, targets)?;
        targets.retain(|&id| self.give_effect(id, kind, effect));
        if targets.is_empty() {
            return Err(Mistake::new("commands.effect.give.failed", vec![]));
        }
        // Endless ones have no seconds.
        let seconds = effect.left.unwrap_or_default() / TICKS_PER_SECOND;
        let seconds = vec![Tag::Int(seconds as i32)];
        let key = "commands.effect.give.success";
        let answer = self.told_of(key, &targets, vec![effect_name(kind)], seconds);
        self.done(sender, answer);
        Ok(())
    }

    /// Only the sender is told; the official server does not show it to operators either.
    pub(super) fn attribute_command(
        &mut self,
        sender: Sender,
        target: &TargetSelector,
        attribute: Attribute,
        action: AttributeAction,
    ) -> Outcome {
        let [id] = self.resolve_entities(sender, target)?[..] else {
            return Err(Mistake::new("argument.entity.toomany", vec![]));
        };
        let owner = self.shown(id);
        let Some(player) = self.players.get_mut(&id) else {
            return Ok(());
        };
        let title = translated(&path("attribute.name", attribute.name()), vec![]);
        let attributes = &mut player.attributes;
        let of_value = |key: &str, value: f64| {
            let with = vec![title.clone(), owner.clone(), Tag::Double(value)];
            translated(&format!("commands.attribute.{key}.success"), with)
        };
        let of_modifier = |key: &str, id: &str, value: Option<f64>| {
            let mut with = vec![text(id), title.clone(), owner.clone()];
            with.extend(value.map(Tag::Double));
            translated(&format!("commands.attribute.modifier.{key}.success"), with)
        };
        let unknown = |id: &str| {
            let with = vec![title.clone(), owner.clone(), text(id)];
            Mistake::new("commands.attribute.failed.no_modifier", with)
        };
        let outcome = match action {
            AttributeAction::Get => Ok(of_value("value.get", attributes.value(attribute))),
            AttributeAction::BaseGet => Ok(of_value("base_value.get", attributes.base(attribute))),
            AttributeAction::BaseSet(base) => {
                attributes.set_base(attribute, Some(base));
                Ok(of_value("base_value.set", base))
            }
            AttributeAction::BaseReset => {
                attributes.set_base(attribute, None);
                Ok(of_value("base_value.reset", attributes.base(attribute)))
            }
            AttributeAction::Add {
                id,
                amount,
                operation,
            } => {
                let modifier = Modifier {
                    id: id.clone().into(),
                    amount,
                    operation,
                    passing: false,
                };
                if attributes.modifier(attribute, &id).is_some() {
                    let key = "commands.attribute.failed.modifier_already_present";
                    Err(Mistake::new(key, vec![text(&id), title, owner]))
                } else if attributes.set(attribute, modifier) {
                    Ok(of_modifier("add", &id, None))
                } else {
                    Err("This attribute has too many modifiers".into())
                }
            }
            AttributeAction::Remove(id) => {
                if attributes.remove(attribute, &id) {
                    Ok(of_modifier("remove", &id, None))
                } else {
                    Err(unknown(&id))
                }
            }
            AttributeAction::ModifierGet(id) => attributes
                .modifier(attribute, &id)
                .map(|modifier| of_modifier("value.get", &id, Some(modifier.amount)))
                .ok_or_else(|| unknown(&id)),
        };
        player.refresh_health();
        if player.health.needs_health_sync() {
            self.send_health(id);
        }
        self.answer(sender, &outcome?);
        Ok(())
    }
}

/// The key of a name: `effect.minecraft` and `minecraft:speed` give `effect.minecraft.speed`.
fn path(group: &str, id: &str) -> String {
    format!("{group}.{}", id.strip_prefix("minecraft:").unwrap_or(id))
}

fn effect_name(kind: EffectKind) -> Tag {
    translated(&path("effect.minecraft", kind.name()), vec![])
}
