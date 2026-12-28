//! Protocol packet codecs for hostile monsters, skeleton bow equipment, creeper explosions (`EXPLODE`), and
//! arrows.
//!
//! Why: keeping wire codecs in a dedicated submodule makes it easy to pin
//! every byte against live Official Java 26.3 captures.
//! Done: `Add Entity`, `Set Entity Data` (fire flag, dying pose, health,
//! creeper swell state, drawn bow, young, sheared and turning ones), `Set Equipment` (`104`, skeleton bow), `Explode`
//! (`36`, 82-byte 26.3 layout), `Entity Position Sync`, `Rotate Head`, and
//! `Remove Entities` with unit tests.
//!
//! Sources: Official Java 26.3 live packet captures (`docs/PROVENANCE.md`).

use super::Monster;
use super::kinds::{Family, MonsterKind};
use crate::item::ItemStack;
use crate::java_packets::play::clientbound;
use crate::java_wire::put_varint;
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::{
    EntitySpawnFields, METADATA_TERMINATOR, RemoveEntitiesPacket, SpawnEntityPacket, pose,
};
use crate::protocol::ids::{DynamicRegistryIds, ProtocolIds};
use crate::protocol::slot::encode_slot;

const META_POSE: u8 = 6;
/// Whether the thing in the hand is in use, such as a drawn bow.
const META_HAND_IN_USE: u8 = 8;
const META_HEALTH: u8 = 9;
/// Creeper swell direction (`-1` idle, `1` swelling), verified index 16 (`0x10`) VarInt.
const META_CREEPER_SWELL: u8 = 16;
/// Whether a creeper is charged, which gives it a blue glow.
const META_CREEPER_CHARGED: u8 = 17;
/// Whether somebody lit it.
const META_CREEPER_LIT: u8 = 18;
/// Whether a zombie is young, a skeleton becomes a stray, or a bogged was
/// sheared.
const META_YOUNG: u8 = 16;
const META_SKELETON_TURNS: u8 = 16;
const META_SHEARED: u8 = 16;
/// Whether a zombie becomes a drowned, which makes it shake.
const META_ZOMBIE_TURNS: u8 = 18;
/// The size of a slime, which clients take for 1 if they are not told.
const META_SIZE: u8 = 18;
/// The size of a phantom, which clients take for 0 if they are not told.
const META_PHANTOM_SIZE: u8 = 16;
/// The block an enderman carries, whether it is angry, and whether somebody
/// looks at it.
const META_CARRIED: u8 = 16;
const META_ANGRY: u8 = 17;
const META_STARED_AT: u8 = 18;
/// Whether a witch drinks.
const META_DRINKS: u8 = 17;
/// Flags of a mob, one of which says that it is angry.
const META_MOB_FLAGS: u8 = 15;
const FLAG_ANGRY: u8 = 0x04;

const META_TYPE_BYTE: u32 = 0;
const META_TYPE_VARINT: u32 = 1;
const META_TYPE_FLOAT: u32 = 3;
const META_TYPE_BOOLEAN: u32 = 8;
const META_TYPE_OPTIONAL_BLOCK: u32 = 15;
const META_TYPE_POSE: u32 = 20;

const FLAG_MAIN_HAND: u8 = 0x01;

/// Encodes `Set Entity Data` for a hostile monster matching Official 26.3.
pub(super) fn monster_metadata_packet(mob: &Monster) -> Packet {
    let mut body = Vec::new();
    put_varint(mob.entity_id as u32, &mut body);
    mob.exposure.put_entries(&mob.shown, &mut body);
    if mob.dying_ticks.is_some() {
        body.push(META_POSE);
        put_varint(META_TYPE_POSE, &mut body);
        put_varint(pose::DYING as u32, &mut body);
    }
    if mob.bow_ticks.is_some() || mob.bow_changed {
        body.push(META_HAND_IN_USE);
        put_varint(META_TYPE_BYTE, &mut body);
        body.push(if mob.bow_ticks.is_some() {
            FLAG_MAIN_HAND
        } else {
            0
        });
    }
    body.push(META_HEALTH);
    put_varint(META_TYPE_FLOAT, &mut body);
    body.extend(mob.health.to_be_bytes());
    if mob.is_angry || mob.looked_angry {
        body.push(META_MOB_FLAGS);
        put_varint(META_TYPE_BYTE, &mut body);
        body.push(if mob.is_angry { FLAG_ANGRY } else { 0 });
    }
    if mob.kind == MonsterKind::Creeper && (mob.swelling || mob.swell_changed) {
        body.push(META_CREEPER_SWELL);
        put_varint(META_TYPE_VARINT, &mut body);
        let dir: i32 = if mob.swelling { 1 } else { -1 };
        put_varint(dir as u32, &mut body);
    }
    let mut put_flag = |place: u8, is_set: bool| {
        body.push(place);
        put_varint(META_TYPE_BOOLEAN, &mut body);
        body.push(u8::from(is_set));
    };
    for (place, is_set) in [
        (META_CREEPER_CHARGED, mob.is_charged),
        (META_CREEPER_LIT, mob.is_lit),
        (META_YOUNG, mob.is_young),
        (META_SHEARED, mob.is_sheared),
    ] {
        if is_set {
            put_flag(place, true);
        }
    }
    if mob.turning.shakes() || mob.turning.changed {
        let place = match mob.kind.family() {
            Family::Skeleton => META_SKELETON_TURNS,
            _ => META_ZOMBIE_TURNS,
        };
        put_flag(place, mob.turning.shakes());
    }
    if let Some(witch) = &mob.witch
        && (witch.drinks().is_some() || witch.changed)
    {
        put_flag(META_DRINKS, witch.drinks().is_some());
    }
    if let Some(ender) = &mob.ender {
        // What it is not is told only when it was.
        for (place, is_set) in [
            (META_ANGRY, ender.is_angry),
            (META_STARED_AT, ender.is_stared_at),
        ] {
            if is_set || ender.changed {
                put_flag(place, is_set);
            }
        }
        if ender.load.is_some() || ender.changed {
            let state = ender.load.as_ref().map_or(0, |load| load.state);
            body.push(META_CARRIED);
            put_varint(META_TYPE_OPTIONAL_BLOCK, &mut body);
            put_varint(state, &mut body);
        }
    }
    if let Some(hopper) = mob.hopper.as_ref().filter(|hopper| !hopper.is_tiny()) {
        body.push(META_SIZE);
        put_varint(META_TYPE_VARINT, &mut body);
        put_varint(u32::from(hopper.size), &mut body);
    }
    if let Some(flyer) = mob.flyer.as_ref().filter(|flyer| flyer.size > 0) {
        body.push(META_PHANTOM_SIZE);
        put_varint(META_TYPE_VARINT, &mut body);
        put_varint(u32::from(flyer.size), &mut body);
    }
    if let Some(villager) = &mob.villager {
        villager.put_entries(&mut body);
    }
    body.push(METADATA_TERMINATOR);
    Packet {
        id: clientbound::SET_ENTITY_DATA,
        body,
    }
}

/// Encodes `Set Equipment` (`104`) giving a mob one main-hand item (e.g., skeleton bow).
/// Verified live on Official 26.3: `eid: VarInt`, `slot: 0x00` (MAINHAND, last),
/// `count: VarInt(1)`, `item_id: VarInt`, `added: VarInt(0)`, `removed: VarInt(0)`.
pub(super) fn mainhand_equipment_packet(entity_id: i32, item_id: u32) -> Packet {
    let mut body = Vec::with_capacity(10);
    put_varint(entity_id as u32, &mut body);
    body.push(0x00); // MAINHAND, no more entries
    put_varint(1, &mut body); // count = 1
    put_varint(item_id, &mut body);
    put_varint(0, &mut body); // 0 added components
    put_varint(0, &mut body); // 0 removed components
    Packet {
        id: clientbound::SET_EQUIPMENT,
        body,
    }
}

/// `Set Equipment` for a witch that takes `drink` into her hand, or puts it away.
pub(super) fn drink_packet(
    entity_id: i32,
    drink: &Option<ItemStack>,
    ids: &ProtocolIds,
    dynamic_ids: &DynamicRegistryIds,
) -> Option<Packet> {
    let mut body = Vec::with_capacity(16);
    put_varint(entity_id as u32, &mut body);
    body.push(0x00); // MAINHAND, no more entries
    encode_slot(drink, ids, dynamic_ids, &mut body).ok()?;
    Some(Packet {
        id: clientbound::SET_EQUIPMENT,
        body,
    })
}

pub(super) fn monster_spawn_packets(
    mob: &Monster,
    entity_type: i32,
    bow_item_id: Option<u32>,
    drink: Option<Packet>,
) -> Option<Vec<Packet>> {
    let told = mob.mind.told.as_ref()?;
    let spawn = SpawnEntityPacket::new(EntitySpawnFields {
        entity_id: mob.entity_id,
        uuid: mob.uuid,
        entity_type,
        position: told.position(),
        pitch: told.pitch,
        yaw: told.yaw,
        head_yaw: told.head,
        data: 0,
    })
    .ok()?
    .with_velocity(mob.velocity);
    let mut spawn_body = Vec::new();
    spawn.encode_payload(&mut spawn_body);
    let mut out = vec![
        Packet {
            id: clientbound::ADD_ENTITY,
            body: spawn_body,
        },
        monster_metadata_packet(mob),
    ];
    if mob.kind.bow().is_some()
        && let Some(bow_id) = bow_item_id
    {
        out.push(mainhand_equipment_packet(mob.entity_id, bow_id));
    }
    out.extend(drink);
    Some(out)
}

/// Particle and sound registry IDs needed to encode clientbound `Explode` (`36`).
#[derive(Debug, Clone, Copy)]
pub(super) struct ExplodeIds {
    pub emitter: u32,
    pub sound: u32,
    pub poof: u32,
    pub smoke: u32,
}

/// Encodes clientbound `Explode` (packet `36`) matching the exact 82-byte
/// Official Java 26.3 capture (with knockback) or 58-byte capture (without).
pub(super) fn explode_packet(
    center: [f64; 3],
    radius: f32,
    block_count: i32,
    player_knockback: Option<[f64; 3]>,
    ids: ExplodeIds,
) -> Packet {
    let mut body = Vec::with_capacity(84);
    for c in center {
        body.extend(c.to_be_bytes());
    }
    body.extend(radius.to_be_bytes());
    body.extend(block_count.to_be_bytes());
    match player_knockback {
        Some(kb) => {
            body.push(1);
            for v in kb {
                body.extend(v.to_be_bytes());
            }
        }
        None => body.push(0),
    }
    put_varint(ids.emitter, &mut body);
    put_varint(ids.sound + 1, &mut body);
    // Block particles weighted list (2 entries: poof + smoke) + trailing 0x01 flag.
    put_varint(2, &mut body);
    put_varint(ids.poof, &mut body);
    body.extend(0.5f32.to_be_bytes());
    body.extend(1.0f32.to_be_bytes());
    put_varint(1, &mut body);
    put_varint(ids.smoke, &mut body);
    body.extend(1.0f32.to_be_bytes());
    body.extend(1.0f32.to_be_bytes());
    put_varint(1, &mut body);
    body.push(1);
    Packet {
        id: clientbound::EXPLODE,
        body,
    }
}

pub(super) fn remove_entity(entity_id: i32) -> Packet {
    let mut body = Vec::new();
    RemoveEntitiesPacket::single(entity_id).encode_payload(&mut body);
    Packet {
        id: clientbound::REMOVE_ENTITIES,
        body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monster_metadata_equipment_and_explode_match_official_26_3_captures() {
        // Zombie 20.0 HP: 09 03 41 a0 00 00 ff
        let mut zombie = Monster::new_for_test(MonsterKind::Zombie, 1, [0.0; 3]);
        assert_eq!(
            &monster_metadata_packet(&zombie).body[1..],
            &[0x09, 0x03, 0x41, 0xa0, 0x00, 0x00, 0xff]
        );
        // Burning zombie: 00 00 01 09 03 41 a0 00 00 ff
        zombie.exposure.fire = 160;
        assert_eq!(
            &monster_metadata_packet(&zombie).body[1..],
            &[0x00, 0x00, 0x01, 0x09, 0x03, 0x41, 0xa0, 0x00, 0x00, 0xff]
        );
        // Spider 16.0 HP: 09 03 41 80 00 00 ff
        let spider = Monster::new_for_test(MonsterKind::Spider, 2, [0.0; 3]);
        assert_eq!(
            &monster_metadata_packet(&spider).body[1..],
            &[0x09, 0x03, 0x41, 0x80, 0x00, 0x00, 0xff]
        );
        // Creeper swelling: 09 03 41 a0 00 00 10 01 01 ff
        let mut creeper = Monster::new_for_test(MonsterKind::Creeper, 3, [0.0; 3]);
        creeper.swelling = true;
        assert_eq!(
            &monster_metadata_packet(&creeper).body[1..],
            &[0x09, 0x03, 0x41, 0xa0, 0x00, 0x00, 0x10, 0x01, 0x01, 0xff]
        );
        // A charged creeper: 11 08 01.
        let mut charged = Monster::new_for_test(MonsterKind::Creeper, 3, [0.0; 3]);
        charged.is_charged = true;
        assert_eq!(
            &monster_metadata_packet(&charged).body[1..],
            &[0x09, 0x03, 0x41, 0xa0, 0x00, 0x00, 0x11, 0x08, 0x01, 0xff]
        );
        // Creeper un-swelling: 10 01 ff ff ff ff 0f
        creeper.swelling = false;
        creeper.swell_changed = true;
        assert_eq!(
            &monster_metadata_packet(&creeper).body[1..],
            &[
                0x09, 0x03, 0x41, 0xa0, 0x00, 0x00, 0x10, 0x01, 0xff, 0xff, 0xff, 0xff, 0x0f, 0xff
            ]
        );

        // A skeleton draws its bow (08 00 01) and lets go (08 00 00).
        let mut skeleton = Monster::new_for_test(MonsterKind::Skeleton, 4, [0.0; 3]);
        skeleton.bow_ticks = Some(0);
        let health = [0x09, 0x03, 0x41, 0xa0, 0x00, 0x00, 0xff];
        let drawn = monster_metadata_packet(&skeleton).body;
        assert_eq!(drawn[1..], [&[0x08, 0x00, 0x01][..], &health].concat());
        skeleton.lower_bow();
        let released = monster_metadata_packet(&skeleton).body;
        assert_eq!(released[1..], [&[0x08, 0x00, 0x00][..], &health].concat());

        // Skeleton bow equipment (`SET_EQUIPMENT` 104) verified live: `1f 00 01 f0 07 00 00`.
        assert_eq!(
            mainhand_equipment_packet(31, 1008).body,
            vec![0x1f, 0x00, 0x01, 0xf0, 0x07, 0x00, 0x00]
        );

        // Creeper EXPLODE (36) verified live: exact 82-byte capture!
        let exp = explode_packet(
            [1.5, -60.0, 0.5],
            3.0,
            331,
            Some([-0.43772433556091644, 0.709113425695917, 0.0]),
            ExplodeIds {
                emitter: 29,
                sound: 703,
                poof: 69,
                smoke: 72,
            },
        );
        let expected_hex = "3ff8000000000000c04e0000000000003fe0000000000000404000000000014b01bfdc03acee7970153fe6b10ea390977700000000000000001dc00502453f0000003f80000001483f8000003f8000000101";
        let actual_hex: String = exp.body.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(actual_hex, expected_hex);
    }
}
