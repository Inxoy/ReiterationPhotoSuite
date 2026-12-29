//! Things and people that come with the app: which there are, and how they
//! are set down in a picture. The files are in assets/, with their sources.

use super::{
    load,
    mesh::{Mesh, Model},
    procedural::{glow, Rng},
    props::{few, Lamp},
    rig::{Rest, JOINTS},
    Cloud, Splat,
};
use glam::Vec3;

pub struct Scan {
    /// Also the name in saved projects. Never change one.
    pub key: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    /// Scale when added. Small things are shown larger, big ones smaller.
    pub scale: f32,
    /// Height above the floor when added.
    pub lift: f32,
    /// Flames and bulbs: where, and the radius of the ball that glows.
    pub flames: &'static [[f32; 4]],
    bytes: &'static [u8],
    mesh: &'static [u8],
}

macro_rules! scan {
    ($group:literal, $key:literal, $name:literal, $scale:literal) => {
        scan!($group, $key, $name, $scale, 0.0, [])
    };
    ($group:literal, $key:literal, $name:literal, $scale:literal, $lift:literal, $flames:expr) => {
        Scan { key: $key, name: $name, group: $group, scale: $scale, lift: $lift, flames: &$flames, bytes: include_bytes!(concat!("../../assets/", $key, ".spz")), mesh: include_bytes!(concat!("../../assets/", $key, ".mesh")) }
    };
}

// Not const: that would put the files into the program once per use.
pub static SCANS: &[Scan] = &[
    scan!("Sculptures", "horse_statue", "Rearing horse", 4.0),
    scan!("Sculptures", "horse_head", "Horse's head", 2.0),
    scan!("Sculptures", "lion_head", "Lion's head", 2.0),
    scan!("Sculptures", "bull_head", "Bull's head", 2.0),
    scan!("Sculptures", "whale", "Whale", 1.0),
    scan!("Sculptures", "shark", "Shark", 2.0),
    scan!("Sculptures", "ray", "Ray", 2.0),
    scan!("Sculptures", "cat", "Stone cat", 2.5),
    scan!("Sculptures", "elephant", "Wooden elephant", 8.0),
    scan!("Sculptures", "gnome", "Garden gnome", 1.0),
    scan!("Furniture", "arm_chair", "Armchair", 1.0),
    scan!("Furniture", "high_chair", "Carved throne", 1.0),
    scan!("Furniture", "chair", "Painted chair", 1.0),
    scan!("Furniture", "sofa", "Sofa", 1.0),
    scan!("Furniture", "day_bed", "Day bed", 1.0),
    scan!("Furniture", "bed", "Gothic bed", 1.0),
    scan!("Furniture", "cabinet", "Gothic cabinet", 1.0),
    scan!("Furniture", "round_table", "Round table", 1.0),
    scan!("Furniture", "folding_screen", "Folding screen", 1.0),
    scan!("Furniture", "barber_chair", "Barber's chair", 1.0),
    scan!("Furniture", "wheelchair", "Wheelchair", 1.0),
    scan!("Furniture", "castle_door", "Castle door", 1.0),
    scan!("Furniture", "iron_gate", "Iron gate", 1.0),
    scan!("Furniture", "ladder", "Ladder", 1.0),
    scan!("Objects", "spinning_wheel", "Spinning wheel", 1.0),
    scan!("Objects", "treasure_chest", "Treasure chest", 1.0),
    scan!("Objects", "suitcase", "Suitcase", 1.0),
    scan!("Objects", "camera", "Old camera", 5.0),
    scan!("Objects", "projector", "Film projector", 1.5),
    scan!("Objects", "television", "Television", 1.0),
    scan!("Objects", "boombox", "Boombox", 1.0),
    scan!("Objects", "payphone", "Pay phone", 1.0),
    scan!("Objects", "mantel_clock", "Mantel clock", 2.5),
    scan!("Objects", "ukulele", "Ukulele", 1.5),
    scan!("Objects", "chess_set", "Chess set", 2.0),
    scan!("Objects", "cannon", "Cannon", 1.0),
    scan!("Objects", "shield", "Shield", 1.0),
    scan!("Objects", "gas_mask", "Gas mask", 1.0),
    scan!("Objects", "duck", "Rubber duck", 2.5),
    scan!("Objects", "buoy", "Sea buoy", 1.0),
    scan!("Objects", "ship", "Sailing ship", 0.11),
    scan!("Nature", "island_tree", "Old tree", 0.6),
    scan!("Nature", "fir", "Young fir", 1.0),
    scan!("Nature", "tall_quiver", "Tall quiver tree", 1.0),
    scan!("Nature", "shrub", "Bush", 1.0),
    scan!("Nature", "potted_plant", "Potted plant", 1.0),
    scan!("Nature", "fern", "Fern", 1.5),
    scan!("Nature", "dead_trunk", "Fallen trunk", 1.0),
    scan!("Nature", "boulder", "Boulder", 0.6),
    scan!("Nature", "shell", "Sea shell", 8.0),
    scan!("Lamps", "chandelier", "Chandelier", 1.0, 1.35, [[-0.268, 0.352, 0.141, 0.02], [-0.257, 0.352, -0.16, 0.02], [-0.001, 0.352, 0.302, 0.02], [0.011, 0.352, -0.302, 0.02], [0.259, 0.352, 0.155, 0.02], [0.27, 0.352, -0.145, 0.02]]),
    scan!("Lamps", "crystal_chandelier", "Candle chandelier", 1.0, 1.3, [[0.106, 0.443, 0.205, 0.012], [-0.113, 0.443, 0.204, 0.012], [-0.235, 0.443, -0.004, 0.012], [0.231, 0.443, 0.01, 0.012], [-0.116, 0.443, -0.204, 0.012], [0.116, 0.443, -0.202, 0.012], [-0.247, 0.365, 0.251, 0.012], [-0.078, 0.365, 0.342, 0.012], [0.07, 0.365, 0.344, 0.012], [0.24, 0.365, 0.254, 0.012], [-0.339, 0.365, -0.102, 0.012], [0.34, 0.365, -0.082, 0.012], [-0.341, 0.365, 0.091, 0.012], [0.332, 0.365, 0.11, 0.012], [-0.252, 0.365, -0.248, 0.012], [-0.085, 0.365, -0.343, 0.012], [0.085, 0.365, -0.342, 0.012], [0.252, 0.365, -0.245, 0.012]]),
    scan!("Lamps", "lantern_chandelier", "Hanging lantern", 1.0, 1.35, [[-0.004, 0.345, 0.0, 0.035]]),
    scan!("Lamps", "hanging_lamp", "Factory lamp", 1.0, 1.2, [[0.0, 0.13, 0.0, 0.035]]),
    scan!("Lamps", "candelabra", "Candelabra", 1.0, 0.0, [[-0.172, 0.734, 0.0, 0.012], [-0.088, 0.739, -0.149, 0.012], [-0.088, 0.741, 0.147, 0.012], [0.0, 0.818, 0.0, 0.012], [0.086, 0.739, -0.151, 0.012], [0.088, 0.739, 0.149, 0.012], [0.172, 0.734, 0.0, 0.012]]),
    scan!("Lamps", "candlestick", "Candlestick", 1.0, 0.0, [[0.0, 0.234, 0.0, 0.012]]),
    scan!("Lamps", "oil_lamp", "Oil lamp", 1.0, 0.0, [[0.0, 0.497, 0.0, 0.014]]),
    scan!("Lamps", "hand_lantern", "Storm lantern", 1.0, 0.0, [[0.0, 0.115, 0.0, 0.012]]),
    scan!("Lamps", "diya", "Hanging oil light", 1.0, 1.4, [[0.001, 0.07, 0.002, 0.012]]),
    scan!("Lamps", "desk_lamp", "Desk lamp", 1.0, 0.0, [[0.013, 0.784, -0.187, 0.03]]),
    scan!("Lamps", "park_lamp", "Park lamp", 1.3, 0.0, [[0.0, 1.069, 0.21, 0.035]]),
    scan!("Rooms", "rooms/chapel", "Chapel", 1.0),
    scan!("Rooms", "rooms/hall_church", "Hall church", 1.0),
    scan!("Rooms", "rooms/cathedral", "Cathedral", 1.0, 0.0, [[-17.8, 20.0, -20.0, 0.6], [17.8, 20.0, -20.0, 0.6], [-12.3, 6.2, -4.4, 0.3], [12.3, 6.2, -4.4, 0.3]]),
    scan!("Rooms", "rooms/crypt", "Crypt", 1.0),
    scan!("Rooms", "rooms/cloister", "Cloister", 1.0),
    scan!("Rooms", "rooms/rotunda", "Rotunda", 1.0),
    scan!("Rooms", "rooms/stair_tower", "Stair tower", 1.0),
    scan!("Rooms", "rooms/philips_pavilion", "Philips Pavilion", 1.0),
    scan!("Rooms", "rooms/red_room", "Red room", 1.0, 0.0, [[-4.55, 1.85, 4.2, 0.045], [4.55, 1.85, 4.2, 0.045], [-4.55, 1.85, -5.1, 0.045], [4.55, 1.85, -5.1, 0.045], [0.85, 1.85, -9.0, 0.045]]),
];

pub struct Person {
    pub key: &'static str,
    pub name: &'static str,
    bytes: &'static [u8],
    mesh: &'static [u8],
    joints: &'static str,
}

macro_rules! person {
    ($key:literal, $name:literal) => {
        Person {
            key: $key,
            name: $name,
            bytes: include_bytes!(concat!("../../assets/people/", $key, ".spz")),
            mesh: include_bytes!(concat!("../../assets/people/", $key, ".mesh")),
            joints: include_str!(concat!("../../assets/people/", $key, ".joints")),
        }
    };
}

pub static PEOPLE: &[Person] = &[
    person!("woman_dress", "Woman in a knitted dress"),
    person!("woman_skirt", "Woman in a skirt"),
    person!("woman_suit", "Woman in a suit"),
    person!("woman_jacket", "Woman in a cardigan"),
    person!("woman_boots", "Woman in boots"),
    person!("dancer", "Dancer in a vest top"),
    person!("cook", "Cook"),
    person!("man_suit", "Man in a suit"),
    person!("man_vest", "Man in a waistcoat"),
    person!("man_hood", "Man in a hood"),
    person!("man_denim", "Man in denim"),
    person!("old_man", "Older man"),
    person!("pilot", "Pilot"),
    person!("firefighter", "Firefighter"),
];

pub fn scan(key: &str) -> Option<&'static Scan> {
    SCANS.iter().find(|s| s.key == key)
}

pub fn person(key: &str) -> Option<&'static Person> {
    PEOPLE.iter().find(|p| p.key == key)
}

impl Scan {
    /// Stands around the camera, in place of the stage.
    pub fn is_room(&self) -> bool {
        self.group == "Rooms"
    }

    pub fn cloud(&self) -> Cloud {
        let mut splats = load::built_in(self.bytes);
        if self.is_room() {
            // Its windows and lampshades glow by themselves.
            for s in splats.iter_mut().filter(|s| s.shade > 0.0) {
                // Light reaches ceilings too in a closed room.
                let soft = 0.5 + 0.5 * s.shade;
                s.color *= soft / s.shade;
                s.shade = soft;
            }
            return Cloud { splats };
        }
        splats.extend(self.flames());
        Cloud { splats }
    }

    pub fn model(&self) -> Model {
        // Light reaches ceilings too in a closed room.
        let mesh = Some(Mesh::built_in(self.mesh, if self.is_room() { 0.5 } else { 0.0 }));
        // The lamps in rooms are part of the model.
        Model { splats: Cloud { splats: if self.is_room() { vec![] } else { self.flames() } }, mesh }
    }

    fn flames(&self) -> Vec<Splat> {
        let (mut splats, mut rng) = (Vec::new(), Rng::new(900));
        for &[x, y, z, r] in self.flames {
            // Small ones are flames, larger ones bulbs.
            let shape = if r < 0.016 { Vec3::new(0.0055, 0.016, 0.0055) } else { Vec3::splat(r * 0.8) };
            glow(&mut splats, &mut rng, Vec3::new(x, y, z), shape, 200);
        }
        splats
    }

    pub fn lamps(&self) -> Vec<Lamp> {
        let all: Vec<_> = self.flames.iter().map(|&[x, y, z, r]| (Vec3::new(x, y, z), r)).collect();
        if self.is_room() { all } else { few(&all) }
    }
}

impl Person {
    pub fn cloud(&self) -> Cloud {
        Cloud { splats: load::built_in(self.bytes) }
    }

    pub fn model(&self) -> Model {
        Mesh::built_in(self.mesh, 0.0).into()
    }

    /// The skeleton the figure was made with.
    pub fn rest(&self) -> Rest {
        let mut rest = [Vec3::ZERO; JOINTS];
        for (joint, line) in rest.iter_mut().zip(self.joints.lines()) {
            let mut v = line.split_whitespace().map(|n| n.parse().expect("built-in skeletons are sound"));
            *joint = Vec3::from_array(std::array::from_fn(|_| v.next().expect("three numbers for each joint")));
        }
        rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::splat::rig::*;

    #[test]
    fn every_scan_loads() {
        for (i, s) in SCANS.iter().enumerate() {
            assert!(SCANS[..i].iter().all(|o| o.key != s.key), "{} is there twice", s.key);
            let cloud = s.cloud();
            assert!(cloud.splats.len() > 10_000, "{}", s.key);
            let (lo, hi) = cloud.bounds();
            assert!(lo.y.abs() < 0.2 && (hi - lo).max_element() * s.scale > 0.2, "{} stands at {lo} to {hi}", s.key);
            for &[x, y, z, _] in s.flames {
                assert!(Vec3::new(x, y, z).cmpge(lo - 0.1).all() && Vec3::new(x, y, z).cmple(hi + 0.1).all(), "{}", s.key);
            }
            assert_eq!(s.lamps().is_empty(), !cloud.splats.iter().any(|s| s.shade < 0.0), "{}", s.key);
            assert!(s.group != "Lamps" || !s.lamps().is_empty(), "{}", s.key);
        }
    }

    #[test]
    fn people_fit_their_skeletons() {
        for p in PEOPLE {
            assert_eq!(p.joints.lines().count(), JOINTS, "{}", p.key);
            let (cloud, rest) = (p.cloud(), p.rest());
            assert!((1.5..2.0).contains(&height(&rest)), "{} is {} m tall", p.key, height(&rest));
            assert!(rest[L_SHOULDER].x > 0.1 && rest[R_SHOULDER].x < -0.1 && rest[20].z > rest[13].z, "{} faces the wrong way", p.key);
            // The body is wrapped around the bones, not beside them.
            let loose = bind(&cloud, &rest).iter().filter(|s| s.loose > 0.5).count();
            assert!(loose < cloud.splats.len() / 10, "{}: {loose} loose splats", p.key);
        }
    }
}
