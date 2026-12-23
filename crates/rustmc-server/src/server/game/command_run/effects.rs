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
use super::{Outcome, Sender};
use crate::commands::TargetSelector;
use crate::server::connection::ConnectionId;

impl Game {
    /// `Farmer`, or `2 targets`.
    fn those(&self, targets: &[ConnectionId]) -> String {
        match targets {
            [one] => self.name_of(Sender::Player(*one)),
            many => format!("{} targets", many.len()),
        }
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
                let targets = self.resolve_targets(sender, &targets)?;
                let mut had = false;
                for &id in &targets {
                    had |= match kind {
                        Some(kind) => self.take_effect(id, kind),
                        None => self.take_all_effects(id),
                    };
                }
                let those = self.those(&targets);
                match (had, kind) {
                    (true, Some(kind)) => {
                        Ok(format!("Removed effect {} from {those}", kind.title()))
                    }
                    (true, None) => Ok(format!("Removed every effect from {those}")),
                    (false, Some(_)) => Err("Target doesn't have the requested effect".to_owned()),
                    (false, None) => Err("Target has no effects to remove".to_owned()),
                }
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
        let targets = self.resolve_targets(sender, targets)?;
        let mut given = 0;
        for &id in &targets {
            given += u32::from(self.give_effect(id, kind, effect));
        }
        if given == 0 {
            return Err(
                "Unable to apply this effect (target is either immune to effects, or has something stronger)"
                    .to_owned(),
            );
        }
        let those = self.those(&targets);
        Ok(format!("Applied effect {} to {those}", kind.title()))
    }

    pub(super) fn attribute_command(
        &mut self,
        sender: Sender,
        target: &TargetSelector,
        attribute: Attribute,
        action: AttributeAction,
    ) -> Outcome {
        let [id] = self.resolve_targets(sender, target)?[..] else {
            return Err("Only one entity is allowed".to_owned());
        };
        let Some(player) = self.players.get_mut(&id) else {
            return Err("No player was found".to_owned());
        };
        let name = player.profile.name.clone();
        let title = attribute.title();
        let attributes = &mut player.attributes;
        let outcome = match action {
            AttributeAction::Get(scale) => Ok(format!(
                "The value of attribute {title} for entity {name} is {:?}",
                attributes.value(attribute) * scale
            )),
            AttributeAction::BaseGet(scale) => Ok(format!(
                "The base value of attribute {title} for entity {name} is {:?}",
                attributes.base(attribute) * scale
            )),
            AttributeAction::BaseSet(base) => {
                attributes.set_base(attribute, Some(base));
                Ok(format!(
                    "The base value for attribute {title} for entity {name} set to {base:?}"
                ))
            }
            AttributeAction::BaseReset => {
                attributes.set_base(attribute, None);
                Ok(format!(
                    "The base value for attribute {title} for entity {name} reset to default {:?}",
                    attributes.base(attribute)
                ))
            }
            AttributeAction::Add {
                id,
                amount,
                operation,
            } => {
                if attributes.modifier(attribute, &id).is_some() {
                    Err(format!(
                        "Modifier {id} is already present on attribute {title} for entity {name}"
                    ))
                } else {
                    let modifier = Modifier {
                        id: id.clone().into(),
                        amount,
                        operation,
                        passing: false,
                    };
                    if attributes.set(attribute, modifier) {
                        Ok(format!(
                            "Added modifier {id} to attribute {title} for entity {name}"
                        ))
                    } else {
                        Err(format!(
                            "Attribute {title} for entity {name} has too many modifiers"
                        ))
                    }
                }
            }
            AttributeAction::Remove(id) => {
                if attributes.remove(attribute, &id) {
                    Ok(format!(
                        "Removed modifier {id} from attribute {title} for entity {name}"
                    ))
                } else {
                    Err(format!(
                        "Attribute {title} for entity {name} has no modifier {id}"
                    ))
                }
            }
            AttributeAction::ModifierGet(id, scale) => match attributes.modifier(attribute, &id) {
                Some(modifier) => Ok(format!(
                    "The value of modifier {id} on attribute {title} for entity {name} is {:?}",
                    modifier.amount * scale
                )),
                None => Err(format!(
                    "Attribute {title} for entity {name} has no modifier {id}"
                )),
            },
        };
        player.refresh_health();
        if player.health.needs_health_sync() {
            self.send_health(id);
        }
        outcome
    }
}
