//! The mission's materials (int_material.cpp's `CMaterialExArray`, lane S3): what the SEAL's step
//! reads of a hit polygon's material -- VOLUMETRIC and LIQUID (`PassThrough`, the camera's flag),
//! FOOT_STEP_OFFSET (the slide's and the altitude's ground raise). `ReadMaterials` over
//! materials.rdr's SOILS after `CreateDefaultMaterials`' two (UNKNOWN, PARTICLE_SYSTEM), each listed
//! under its name; `SetDefaultMaterial` (CMission::Open: the world's `DefaultMaterial`, its index by
//! name, 0 for none) copies the default over entry 0.
//!
//! The archive: `zrdr_read` -> `CRdrArchive::FindRdr`, the archives in the order they were added --
//! the run's readerc first, the map's readerm (UpdateMissionArchive) after.

use gamez::files::Files;
use gamez::rdr::{self, Value};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Material {
    pub name: Vec<u8>,
    pub volumetric: bool,
    pub liquid: bool,
    /// `m_foot_step_offset` (0x38).
    pub foot_step_offset: f32,
    /// `m_penetration` (PENETRATION; PARTICLE_SYSTEM's 1).
    pub penetration: f32,
    /// PICKUP.
    pub pickup: bool,
    /// `m_particle` (lane S28: no key sets it, PARTICLE_SYSTEM's default does -- HandleGrenadeExplosion's
    /// walk passes it).
    pub particle: bool,
    /// `m_opacity` (OPACITY; the constructor's and UNKNOWN's 1, PARTICLE_SYSTEM's 0): lane S11, the
    /// line of sight's (func_0060B120).
    pub opacity: f32,
    /// Lane S24, what a projectile's bounce reads: `m_elasticity` (ELASTICITY_COEFF; the
    /// constructor's 0, UNKNOWN's 0.3), UNDERWATER, `m_impact_radius_mod` (IMPACT_RADIUS_MOD; the
    /// constructor's 1 -- the default's copy over the first entry leaves it out).
    pub elasticity: f32,
    pub underwater: bool,
    pub impact_radius_mod: f32,
    /// (lane aibody6) `m_stealth_factor` (0x34: STEALTH_FACTOR; the constructor's 0.5, the defaults' too) --
    /// func_00550A80's footstep soil weight.
    pub stealth_factor: f32,
    /// (lane snd7) The sounds' names (GetSoundByName's when read): STEPSOUND, STEALTH_STEPSOUND, CRAWLSOUND,
    /// LANDSOUND, FALLSOUND.
    pub sounds: [Option<Vec<u8>>; 5],
    /// (lane n37) `m_weaponanim` (WEAPONANIM: ResolveMaterialIndex of the name as the list stands when read, 0 none) --
    /// GetWeaponAnimMaterialEx's: the material whose name a weapon's hit anim takes.
    pub weaponanim: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Materials {
    pub list: Vec<Material>,
    /// `m_defaultMaterial`.
    pub default: usize,
}

impl Materials {
    /// `ReadMaterials` then `SetDefaultMaterial(ResolveMaterialIndex(default_name))`.
    pub fn read(rdr: &Value, default_name: Option<&[u8]>) -> Option<Materials> {
        let soils = rdr::findtag(rdr, b"SOILS")?.value()?;
        let mut list = vec![
            Material {
                name: b"UNKNOWN".to_vec(),
                opacity: 1.0,
                elasticity: 0.3,
                impact_radius_mod: 1.0,
                stealth_factor: 0.5,
                ..Default::default()
            },
            Material {
                name: b"PARTICLE_SYSTEM".to_vec(),
                volumetric: true,
                particle: true,
                penetration: 1.0,
                impact_radius_mod: 1.0,
                stealth_factor: 0.5,
                ..Default::default()
            },
        ];
        for item in soils.items() {
            let Some(Some(name)) = rdr::find_string(item, b"NAME") else {
                continue;
            };
            let mut m = Material {
                name: name.to_vec(),
                opacity: 1.0,
                impact_radius_mod: 1.0,
                stealth_factor: 0.5,
                ..Default::default()
            };
            let mut v = [0f32];
            if rdr::find_real(item, b"STEALTH_FACTOR", &mut v) {
                m.stealth_factor = v[0];
            }
            if rdr::find_real(item, b"OPACITY", &mut v) {
                m.opacity = v[0];
            }
            if rdr::find_real(item, b"FOOT_STEP_OFFSET", &mut v) {
                m.foot_step_offset = v[0];
            }
            if rdr::find_real(item, b"PENETRATION", &mut v) {
                m.penetration = v[0];
            }
            if rdr::find_real(item, b"ELASTICITY_COEFF", &mut v) {
                m.elasticity = v[0];
            }
            if rdr::find_real(item, b"IMPACT_RADIUS_MOD", &mut v) {
                m.impact_radius_mod = v[0];
            }
            for (k, t) in [&b"STEPSOUND"[..], b"STEALTH_STEPSOUND", b"CRAWLSOUND", b"LANDSOUND", b"FALLSOUND"].iter().enumerate() {
                if let Some(Some(n)) = rdr::find_string(item, t) {
                    m.sounds[k] = Some(n.to_vec());
                }
            }
            m.underwater = rdr::findtag(item, b"UNDERWATER").is_some();
            m.pickup = rdr::findtag(item, b"PICKUP").is_some();
            m.volumetric = rdr::findtag(item, b"VOLUMETRIC").is_some();
            m.liquid = rdr::findtag(item, b"LIQUID").is_some();
            if let Some(Some(a)) = rdr::find_string(item, b"WEAPONANIM") {
                m.weaponanim = list.iter().rposition(|x| x.name == a).unwrap_or(0);
            }
            list.push(m);
        }
        // the map keeps the LAST index a name was listed under (Add's map[name] = size)
        let index = |n: &[u8]| list.iter().rposition(|m| m.name == n).unwrap_or(0);
        let default = default_name.map_or(0, index);
        if default != 0 {
            // (CMaterialEx::operator=: every field but the impact radius's modifier)
            let keep = list[0].impact_radius_mod;
            list[0] = list[default].clone();
            list[0].impact_radius_mod = keep;
        }
        Some(Materials { list, default })
    }

    /// materials.rdr from the reader archives (the run's, then the map's).
    pub fn load(files: &mut Files, db: &str, default_name: Option<&[u8]>) -> Option<Materials> {
        let rdr = gamez::chars::read_rdr(files, b"materials.rdr").or_else(|| {
            let db = db.to_ascii_lowercase();
            let dir = if db.starts_with("mp") {
                "mp/"
            } else if db.starts_with('m') {
                "sp/"
            } else {
                ""
            };
            let z = gamez::zar::Zar::open(&files.open(&format!("run/{dir}{db}/readerm.zar"))?, 0, 1)?;
            let k = z.root.find(b"materials.rdr")?;
            rdr::create(z.fetch(k)?)
        })?;
        Materials::read(&rdr, default_name)
    }

    /// `CMaterialExArray::ResolveMaterialIndex(name)`: the last index the name was listed under, 0
    /// for none (lane S24: zwep::personMaterialId, CZWeapon::Open's).
    pub fn resolve(&self, name: &[u8]) -> usize {
        self.list.iter().rposition(|m| m.name == name).unwrap_or(0)
    }

    /// `IntersectStruct::GetMaterial` for a polygon's material byte: 0 is the default's index.
    pub fn of_poly(&self, material: u32) -> usize {
        if material == 0 { self.default } else { material as usize }
    }

    /// (lane n37) `GetWeaponAnimMaterialEx(i)`: the material's WEAPONANIM one where it names one, else itself.
    pub fn weapon_anim(&self, i: usize) -> &Material {
        let m = self.ex(i);
        if m.weaponanim != 0 { self.ex(m.weaponanim) } else { m }
    }

    /// `MaterialEx(i)`: the entry, the first for an index past the list.
    pub fn ex(&self, i: usize) -> &Material {
        self.list.get(i).unwrap_or(&self.list[0])
    }
}
