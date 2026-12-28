//! Protocol packet codecs for passive animals (cow, pig, sheep, chicken):
//! `Add Entity`, `Set Entity Data`, `Entity Position Sync`, `Rotate Head`,
//! `Remove Entities`, `serverbound::INTERACT`, and `serverbound::ATTACK`.
//!
//! Why: keeping wire codecs separate from animal AI and physics keeps both
//! files focused and easy to test against captured Official 26.3 packets.
//! Done: spawn, adult/baby/dying/sheep-wool metadata, position sync, head
//! rotation, removal, and 26.3 interact/attack decoders with unit tests.
//! How a mob moves is told by `mobs::show`.
//!
//! Sources: Official Java 26.3 packet captures (`docs/PROVENANCE.md`).

use super::cats::{Cat, PLAIN_COAT};
use super::foxes::Fox;
use super::goats::Goat;
use super::pets::PLAIN_COLLAR;
use super::wolves::{self, Wolf};
use super::{Animal, AnimalKind, VoiceType};
use crate::java_packets::play::clientbound;
use crate::java_wire::{put_varint, put_varlong, read_varint};
use crate::net::framing::Packet;
use crate::protocol::entity_spawn::velocity::read_velocity;
use crate::protocol::entity_spawn::{
    EntitySpawnFields, METADATA_TERMINATOR, RemoveEntitiesPacket, SpawnEntityPacket, pose,
};

/// Entity metadata indices & serializer IDs verified live on Official 26.3.
const META_POSE: u8 = 6;
const META_HEALTH: u8 = 9;
/// Flags of a mob, one of which says that it goes at a foe.
const META_MOB_FLAGS: u8 = 15;
const FLAG_CHARGES: u8 = 4;
const META_IS_BABY: u8 = 16;
/// Sheep wool flags byte (`(sheared << 4) | (color & 0x0F)`), verified index 18 (`0x12`).
const META_SHEEP_WOOL: u8 = 18;
/// The voice type, with the index and the type of each kind.
const META_COW_VOICE: (u8, u32) = (19, 0x18);
const META_PIG_VOICE: (u8, u32) = (20, 0x1d);
const META_CHICKEN_VOICE: (u8, u32) = (19, 0x1f);
const META_CAT_VOICE: (u8, u32) = (24, 0x16);
/// Whether a cat sits and is tame, whose it is, its coat and its collar.
const META_TAME: u8 = 18;
const META_OWNER: u8 = 19;
const META_COAT: u8 = 20;
/// Whether it lies beside its owner, and whether it is about to.
const META_LIES: u8 = 21;
const META_SETTLES: u8 = 22;
const META_COLLAR: u8 = 23;
/// Whether a wolf begs, its collar, until when it is angry, its coat and its voice.
const META_BEGS: u8 = 20;
const META_WOLF_COLLAR: u8 = 21;
const META_ANGRY_UNTIL: u8 = 22;
const META_WOLF_COAT: u8 = 23;
const META_WOLF_VOICE: (u8, u32) = (24, 0x1a);
/// The coat of a fox, what it does, and the first of the two whom it trusts.
const META_FOX_COAT: u8 = 18;
const META_FOX_FLAGS: u8 = 19;
const META_FRIENDS: u8 = 20;
/// Whether a goat screams, and the first of its horns.
const META_SCREAMS: u8 = 18;
const META_HORNS: u8 = 19;
/// How far an armadillo is rolled up.
const META_ROLLED_UP: (u8, u32) = (18, 0x24);
/// The coat of a rabbit.
const META_RABBIT_COAT: u8 = 18;
const META_TYPE_LONG: u32 = 2;
const META_TYPE_WOLF_COAT: u32 = 0x19;
const FLAG_SITS: u8 = 1;
const FLAG_TAME: u8 = 4;
/// Whether an ocelot trusts players.
const META_TRUSTS: u8 = 18;
const META_TYPE_VARINT: u32 = 1;
const META_TYPE_OPTIONAL_UUID: u32 = 13;
const META_TYPE_COAT: u32 = 21;
const META_TYPE_BYTE: u32 = 0;
const META_TYPE_FLOAT: u32 = 3;
const META_TYPE_BOOLEAN: u32 = 8;
const META_TYPE_POSE: u32 = 20;

/// Decoded `serverbound::INTERACT` (Java 26.3 packet 26):
/// `entity_id: VarInt`, `hand: VarInt`, `location: LpVec3`, `secondary: bool`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteractPacket {
    pub entity_id: i32,
    pub hand: u32,
    pub location: [f64; 3],
    pub using_secondary: bool,
}

pub fn decode_interact(body: &[u8]) -> Option<InteractPacket> {
    let (entity_id, n1) = read_varint(body).ok()??;
    let rest = &body[n1..];
    let (hand, n2) = read_varint(rest).ok()??;
    let rest = &rest[n2..];
    let (location, n3) = read_velocity(rest).ok()?;
    let rest = &rest[n3..];
    let &[sec] = rest else {
        return None;
    };
    Some(InteractPacket {
        entity_id: entity_id as i32,
        hand,
        location,
        using_secondary: sec != 0,
    })
}

/// Decoded `serverbound::ATTACK` (Java 26.3 packet 1): `entity_id: VarInt`.
pub fn decode_attack(body: &[u8]) -> Option<i32> {
    let (entity_id, n) = read_varint(body).ok()??;
    (n == body.len()).then_some(entity_id as i32)
}

/// Exact Official 26.3 `Set Entity Data` payload for a passive animal:
/// - Dying pose (index 6, serializer 20 = 7) when dead
/// - Health (index 9, serializer 3 = f32)
/// - `is_baby` (index 16, serializer 8 = bool) when baby or changed
/// - Sheep wool byte (index 18, serializer 0 = `(sheared << 4) | color`)
pub(super) fn animal_metadata_packet(animal: &Animal) -> Packet {
    let mut body = Vec::new();
    put_varint(animal.entity_id as u32, &mut body);
    if animal.dying_ticks.is_some() {
        body.push(META_POSE);
        put_varint(META_TYPE_POSE, &mut body);
        put_varint(pose::DYING as u32, &mut body);
    } else if let Some(cat) = animal.cat.as_ref().filter(|cat| cat.crept) {
        let pose = if cat.creeps {
            pose::CROUCHING
        } else {
            pose::STANDING
        };
        body.push(META_POSE);
        put_varint(META_TYPE_POSE, &mut body);
        put_varint(pose as u32, &mut body);
    } else if let Some(goat) = animal.goat.as_ref().filter(|goat| goat.was_in_the_air) {
        let pose = if goat.is_in_the_air() {
            pose::LONG_JUMPING
        } else {
            pose::STANDING
        };
        body.push(META_POSE);
        put_varint(META_TYPE_POSE, &mut body);
        put_varint(pose as u32, &mut body);
    }
    animal.exposure.put_entries(&animal.shown, &mut body);
    body.push(META_HEALTH);
    put_varint(META_TYPE_FLOAT, &mut body);
    body.extend(animal.health.to_be_bytes());
    if animal.charged {
        body.push(META_MOB_FLAGS);
        put_varint(META_TYPE_BYTE, &mut body);
        body.push(if animal.charges { FLAG_CHARGES } else { 0 });
    }
    if animal.is_baby() {
        body.push(META_IS_BABY);
        put_varint(META_TYPE_BOOLEAN, &mut body);
        body.push(1);
    } else if animal.grew_up {
        body.push(META_IS_BABY);
        put_varint(META_TYPE_BOOLEAN, &mut body);
        body.push(0);
    }
    if animal.kind == AnimalKind::Sheep {
        let wool_byte = (u8::from(animal.sheared) << 4) | (animal.wool_color & 0x0F);
        if wool_byte != 0 || animal.meta_dirty {
            body.push(META_SHEEP_WOOL);
            put_varint(META_TYPE_BYTE, &mut body);
            body.push(wool_byte);
        }
    }
    if let Some(cat) = &animal.cat {
        put_cat(animal.kind, cat, &mut body);
    }
    if let Some(wolf) = &animal.wolf {
        put_wolf(wolf, &mut body);
    }
    if let Some(rabbit) = animal.rabbit.as_ref().filter(|rabbit| rabbit.coat != 0) {
        body.push(META_RABBIT_COAT);
        put_varint(META_TYPE_VARINT, &mut body);
        put_varint(rabbit.coat as u32, &mut body);
    }
    if let Some(fox) = &animal.fox {
        put_fox(fox, &mut body);
    }
    if let Some(goat) = &animal.goat {
        put_goat(goat, animal.voice_type, &mut body);
    }
    if let Some(armadillo) = animal.armadillo.as_ref().filter(|one| one.was_rolled_up) {
        body.push(META_ROLLED_UP.0);
        put_varint(META_ROLLED_UP.1, &mut body);
        put_varint(armadillo.state as u32, &mut body);
    }
    animal.climate.put_entry(animal.kind, &mut body);
    let voice = match animal.kind {
        AnimalKind::Cow => Some(META_COW_VOICE),
        AnimalKind::Pig => Some(META_PIG_VOICE),
        AnimalKind::Chicken => Some(META_CHICKEN_VOICE),
        AnimalKind::Cat => Some(META_CAT_VOICE),
        AnimalKind::Wolf => Some(META_WOLF_VOICE),
        AnimalKind::Sheep
        | AnimalKind::Ocelot
        | AnimalKind::Rabbit
        | AnimalKind::Fox
        | AnimalKind::Goat
        | AnimalKind::Armadillo => None,
    };
    let types = animal.kind.voice_types();
    if animal.voice_type != VoiceType::Classic
        && let Some((index, kind)) = voice
        && let Some(id) = types.iter().position(|voice| *voice == animal.voice_type)
    {
        body.push(index);
        put_varint(kind, &mut body);
        put_varint(id as u32, &mut body);
    }
    body.push(METADATA_TERMINATOR);
    Packet {
        id: clientbound::SET_ENTITY_DATA,
        body,
    }
}

/// What only cats and ocelots have.
fn put_cat(kind: AnimalKind, cat: &Cat, body: &mut Vec<u8>) {
    let mut put = |index: u8, kind: u32, value: &[u8]| {
        body.push(index);
        put_varint(kind, body);
        body.extend(value);
    };
    if kind == AnimalKind::Ocelot {
        if cat.trusts {
            put(META_TRUSTS, META_TYPE_BOOLEAN, &[1]);
        }
        return;
    }
    if let Some(owner) = cat.pet.owner {
        let sits = cat.pet.sits || cat.rest.is_there;
        let flags = FLAG_TAME | if sits { FLAG_SITS } else { 0 };
        put(META_TAME, META_TYPE_BYTE, &[flags]);
        // There is an owner, and who.
        put(
            META_OWNER,
            META_TYPE_OPTIONAL_UUID,
            &[&[1], &owner[..]].concat(),
        );
    }
    // Both numbers are below 128, which is one byte.
    if cat.coat != PLAIN_COAT {
        put(META_COAT, META_TYPE_COAT, &[cat.coat]);
    }
    if cat.rested {
        put(META_LIES, META_TYPE_BOOLEAN, &[u8::from(cat.rest.lies())]);
        put(
            META_SETTLES,
            META_TYPE_BOOLEAN,
            &[u8::from(cat.rest.settles())],
        );
    }
    if cat.pet.collar != PLAIN_COLLAR {
        put(META_COLLAR, META_TYPE_VARINT, &[cat.pet.collar]);
    }
}

/// What only wolves have.
fn put_wolf(wolf: &Wolf, body: &mut Vec<u8>) {
    let mut put = |index: u8, kind: u32, value: &[u8]| {
        body.push(index);
        put_varint(kind, body);
        body.extend(value);
    };
    if let Some(owner) = wolf.pet.owner {
        let flags = FLAG_TAME | if wolf.pet.sits { FLAG_SITS } else { 0 };
        put(META_TAME, META_TYPE_BYTE, &[flags]);
        put(
            META_OWNER,
            META_TYPE_OPTIONAL_UUID,
            &[&[1], &owner[..]].concat(),
        );
    }
    if wolf.begged || wolf.begs {
        put(META_BEGS, META_TYPE_BOOLEAN, &[u8::from(wolf.begs)]);
    }
    if wolf.pet.collar != PLAIN_COLLAR {
        put(META_WOLF_COLLAR, META_TYPE_VARINT, &[wolf.pet.collar]);
    }
    if wolf.was_angry || wolf.angry_until.is_some() {
        let mut until = Vec::with_capacity(10);
        put_varlong(wolf.anger_end(), &mut until);
        put(META_ANGRY_UNTIL, META_TYPE_LONG, &until);
    }
    if wolf.coat != wolves::PLAIN_COAT {
        put(META_WOLF_COAT, META_TYPE_WOLF_COAT, &[wolf.coat]);
    }
}

/// What only goats have.
fn put_goat(goat: &Goat, voice: VoiceType, body: &mut Vec<u8>) {
    let screams = (META_SCREAMS, voice == VoiceType::Screaming, false);
    let [left, right] = goat.horns;
    // Clients know what most goats are like.
    for (index, is, usual) in [
        screams,
        (META_HORNS, left, true),
        (META_HORNS + 1, right, true),
    ] {
        if is != usual {
            body.push(index);
            put_varint(META_TYPE_BOOLEAN, body);
            body.push(u8::from(is));
        }
    }
}

/// What only foxes have.
fn put_fox(fox: &Fox, body: &mut Vec<u8>) {
    let mut put = |index: u8, kind: u32, value: &[u8]| {
        body.push(index);
        put_varint(kind, body);
        body.extend(value);
    };
    if fox.is_snowy {
        put(META_FOX_COAT, META_TYPE_VARINT, &[1]);
    }
    if fox.was_flagged || fox.flags() != 0 {
        put(META_FOX_FLAGS, META_TYPE_BYTE, &[fox.flags()]);
    }
    for (index, friend) in (META_FRIENDS..).zip(fox.friends()) {
        let value = [&[1], &friend[..]].concat();
        put(index, META_TYPE_OPTIONAL_UUID, &value);
    }
}

pub(super) fn animal_spawn_packets(animal: &Animal, entity_type: i32) -> Option<[Packet; 2]> {
    let told = animal.mind.told.as_ref()?;
    let spawn = SpawnEntityPacket::new(EntitySpawnFields {
        entity_id: animal.entity_id,
        uuid: animal.uuid,
        entity_type,
        position: told.position(),
        pitch: told.pitch,
        yaw: told.yaw,
        head_yaw: told.head,
        data: 0,
    })
    .ok()?
    .with_velocity(animal.velocity);
    let mut spawn_body = Vec::new();
    spawn.encode_payload(&mut spawn_body);
    Some([
        Packet {
            id: clientbound::ADD_ENTITY,
            body: spawn_body,
        },
        animal_metadata_packet(animal),
    ])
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
    use crate::server::game::animals::BABY_AGE_TICKS;

    #[test]
    fn animal_metadata_bytes_match_official_26_3_captures() {
        // Adult cow & pig (10.0 HP): 09 03 41 20 00 00 ff
        let mut cow = Animal::new_for_test(AnimalKind::Cow, 1, [0.0; 3], 0, 0, false);
        assert_eq!(
            &animal_metadata_packet(&cow).body[1..],
            &[0x09, 0x03, 0x41, 0x20, 0x00, 0x00, 0xff]
        );
        // Baby cow (10.0 HP, is_baby=true): 09 03 41 20 00 00 10 08 01 ff
        cow.age = BABY_AGE_TICKS;
        assert_eq!(
            &animal_metadata_packet(&cow).body[1..],
            &[0x09, 0x03, 0x41, 0x20, 0x00, 0x00, 0x10, 0x08, 0x01, 0xff]
        );
        // Dying cow: 06 14 07 09 03 00 00 00 00 ff
        cow.age = 0;
        cow.health = 0.0;
        cow.dying_ticks = Some(20);
        assert_eq!(
            &animal_metadata_packet(&cow).body[1..],
            &[0x06, 0x14, 0x07, 0x09, 0x03, 0x00, 0x00, 0x00, 0x00, 0xff]
        );

        // A moody cow, a mini pig, a big one and a picky chicken.
        let voiced = |kind, voice| {
            let mut animal = Animal::new_for_test(kind, 1, [0.0; 3], 0, 0, false);
            animal.voice_type = voice;
            animal_metadata_packet(&animal).body[7..].to_vec()
        };
        let moody = voiced(AnimalKind::Cow, VoiceType::Moody);
        assert_eq!(moody, [0x13, 0x18, 0x01, 0xff]);
        let mini = voiced(AnimalKind::Pig, VoiceType::Mini);
        assert_eq!(mini, [0x14, 0x1d, 0x02, 0xff]);
        let big = voiced(AnimalKind::Pig, VoiceType::Big);
        assert_eq!(big, [0x14, 0x1d, 0x00, 0xff]);
        let picky = voiced(AnimalKind::Chicken, VoiceType::Picky);
        assert_eq!(picky, [0x13, 0x1f, 0x01, 0xff]);

        // Sheep white (8.0 HP): 09 03 41 00 00 00 ff
        let sheep_white = Animal::new_for_test(AnimalKind::Sheep, 2, [0.0; 3], 0, 0, false);
        assert_eq!(
            &animal_metadata_packet(&sheep_white).body[1..],
            &[0x09, 0x03, 0x41, 0x00, 0x00, 0x00, 0xff]
        );
        // Sheep red unsheared (Color 14 = 0x0e): 09 03 41 00 00 00 12 00 0e ff
        let sheep_red = Animal::new_for_test(AnimalKind::Sheep, 3, [0.0; 3], 0, 14, false);
        assert_eq!(
            &animal_metadata_packet(&sheep_red).body[1..],
            &[0x09, 0x03, 0x41, 0x00, 0x00, 0x00, 0x12, 0x00, 0x0e, 0xff]
        );
        // Sheep red sheared (0x10 | 0x0e = 0x1e): 09 03 41 00 00 00 12 00 1e ff
        let sheep_sheared = Animal::new_for_test(AnimalKind::Sheep, 4, [0.0; 3], 0, 14, true);
        assert_eq!(
            &animal_metadata_packet(&sheep_sheared).body[1..],
            &[0x09, 0x03, 0x41, 0x00, 0x00, 0x00, 0x12, 0x00, 0x1e, 0xff]
        );
        // Chicken adult (4.0 HP): 09 03 40 80 00 00 ff
        let chicken = Animal::new_for_test(AnimalKind::Chicken, 5, [0.0; 3], 0, 0, false);
        assert_eq!(
            &animal_metadata_packet(&chicken).body[1..],
            &[0x09, 0x03, 0x40, 0x80, 0x00, 0x00, 0xff]
        );
    }

    #[test]
    fn decode_interact_and_attack_match_26_3() {
        let mut buf = Vec::new();
        put_varint(42, &mut buf);
        put_varint(1, &mut buf);
        buf.push(0x00);
        buf.push(0x00);
        let parsed = decode_interact(&buf).expect("interact");
        assert_eq!(parsed.entity_id, 42);
        assert_eq!(parsed.hand, 1);

        let mut atk = Vec::new();
        put_varint(99, &mut atk);
        assert_eq!(decode_attack(&atk), Some(99));
    }
}
