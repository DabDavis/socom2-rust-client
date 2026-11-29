//! SEALs in the viewer: spawned in front of the camera as a mission makes them (`client::seals`:
//! op 25's make, the creation pose or a motion script's, the character set in the texture
//! manager), their type and animation cycled, the animation's time scrubbed or played.
//!
//! Keys: N spawns a SEAL of the current type 40 units ahead, 10 below the eye, facing the camera;
//! T / Shift+T the next / previous type (the types whose model the map's world holds); M / Shift+M
//! the next / previous animation of the last SEAL spawned (the first entry is the creation pose:
//! the anim set's bind); `,` / `.` its time back / forward a frame's worth; K plays / pauses it.

use client::camera::Fly;
use client::pipeline::Pipeline;
use client::seals::Placed;

pub struct Chars {
    pub cast: gamez::chars::Cast,
    /// The types the world holds a model of.
    held: Vec<usize>,
    ty: usize,
    /// The scripts with more than one frame (both archives), the creation pose as `None` first.
    anims: Vec<Option<Vec<u8>>>,
    pub seals: Vec<(Placed, usize, f32)>,
    pub playing: bool,
}

impl Chars {
    /// The characters of a loaded world: character.rdr's types, the motion archives, animset.rdr.
    pub fn new(files: &mut gamez::files::Files, ovl: &overlay::Overlays, assets: &gamez::world::Assets, db: &str) -> Option<Chars> {
        let rdr = gamez::chars::read_rdr(files, b"character.rdr")?;
        let mut cast = gamez::chars::Cast::open(&rdr);
        cast.motion = gamez::motion::Motion::load(files, db);
        let builtin = client::seals::anim_type_names(ovl)?;
        cast.animsets = gamez::animset::AnimSets::load(files, &builtin, cast.motion.as_ref()?);
        let held: Vec<usize> = (0..cast.chars.types.len())
            .filter(|&i| {
                cast.chars.types[i]
                    .model_name
                    .as_deref()
                    .is_some_and(|n| assets.find_model(n).is_some())
            })
            .collect();
        let m = cast.motion.as_ref()?;
        let mut anims: Vec<Option<Vec<u8>>> = vec![None];
        for a in std::iter::once(&m.common).chain(m.map.as_ref()) {
            anims.extend(a.commons.iter().filter(|c| c.frames > 1).map(|c| Some(c.name.clone())));
        }
        Some(Chars {
            cast,
            held,
            ty: 0,
            anims,
            seals: vec![],
            playing: false,
        })
    }

    /// The character type `N` would spawn.
    pub fn current_type(&self) -> Option<usize> {
        self.held.get(self.ty).copied()
    }

    pub fn type_name(&self) -> String {
        self.held
            .get(self.ty)
            .map(|&t| String::from_utf8_lossy(&self.cast.chars.types[t].name).into_owned())
            .unwrap_or_default()
    }

    fn anim_name(&self, i: usize) -> String {
        match &self.anims[i] {
            None => "the creation pose".into(),
            Some(n) => String::from_utf8_lossy(n).into_owned(),
        }
    }

    /// T / Shift+T.
    pub fn cycle_type(&mut self, d: i32) {
        let n = self.held.len() as i32;
        if n > 0 {
            self.ty = ((self.ty as i32 + d) % n + n) as usize % n as usize;
            eprintln!("SEAL type {} ({} of {n})", self.type_name(), self.ty + 1);
        }
    }

    /// N: a SEAL of the current type ahead of the camera, facing it.
    pub fn spawn(&mut self, assets: &mut gamez::world::Assets, world: &mut gamez::world::World, pipe: &mut Pipeline, cam: &Fly) {
        let Some(&ty) = self.held.get(self.ty) else {
            eprintln!("no character type's model in this world");
            return;
        };
        let f = cam.forward();
        let h = (f[0] * f[0] + f[2] * f[2]).sqrt().max(1e-6);
        let (fx, fz) = (f[0] / h, f[2] / h);
        let mut m = gamez::chars::IDENTITY;
        // the model's +z away from the camera, +x to its left (up x forward)
        m[0] = fz;
        m[2] = -fx;
        m[8] = fx;
        m[10] = fz;
        m[12] = cam.eye[0] + 40.0 * fx;
        m[13] = cam.eye[1] - 10.0;
        m[14] = cam.eye[2] + 40.0 * fz;
        let name = format!("viewer_seal{}", self.seals.len());
        pipe.settle();
        match client::seals::spawn(
            &mut self.cast,
            assets,
            world,
            &mut [pipe],
            ty,
            name.as_bytes(),
            gamez::chars::Control::Ai,
            &m,
            None,
        ) {
            Ok(p) => {
                eprintln!("{} at {:?}: {}", self.type_name(), &m[12..15], self.anim_name(0));
                self.seals.push((p, 0, 0.0));
            }
            Err(e) => eprintln!("{}: not made: {e}", self.type_name()),
        }
    }

    /// The first type whose model is `model` (character.rdr's order).
    pub fn type_by_model(&self, model: &str) -> Option<usize> {
        (0..self.cast.chars.types.len()).find(|&i| {
            self.cast.chars.types[i]
                .model_name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(model.as_bytes()))
        })
    }

    /// Type `ty` made at `m` as `name` with its controller, in its creation pose; its world child.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_at(
        &mut self,
        assets: &mut gamez::world::Assets,
        world: &mut gamez::world::World,
        pipe: &mut Pipeline,
        ty: usize,
        name: &str,
        control: gamez::chars::Control,
        m: &[f32; 16],
    ) -> Result<usize, String> {
        let p = client::seals::spawn(&mut self.cast, assets, world, &mut [pipe], ty, name.as_bytes(), control, m, None)?;
        let c = p.child;
        self.seals.push((p, 0, 0.0));
        Ok(c)
    }

    /// The last SEAL's animation `i` at `t` (its root's x and z left to movement).
    fn pose(&mut self, world: &mut gamez::world::World, pipe: &mut Pipeline) {
        let Some((p, i, t)) = self.seals.last_mut() else { return };
        pipe.settle();
        let r = match &self.anims[*i] {
            None => {
                let m = self.cast.motion.as_ref().unwrap();
                p.seal.orient_bind(m, true).ok_or("the bind is not known".to_string()).map(|_| {
                    world.tree.children[p.child] = p.seal.node.clone();
                    for (k, m) in p.seal.palette().into_iter().enumerate() {
                        pipe.chars.palettes.insert((p.child, k as u32), m);
                    }
                })
            }
            Some(n) => match client::seals::script(&self.cast, n) {
                Some(c) => client::seals::repose(world, &mut [pipe], p, c, *t),
                None => Err("no such script".into()),
            },
        };
        if let Err(e) = r {
            eprintln!("the pose: {e}");
        }
    }

    /// M / Shift+M.
    pub fn cycle_anim(&mut self, d: i32, world: &mut gamez::world::World, pipe: &mut Pipeline) {
        let n = self.anims.len() as i32;
        let Some(s) = self.seals.last_mut() else { return };
        s.1 = ((s.1 as i32 + d) % n + n) as usize % n as usize;
        s.2 = 0.0;
        let i = s.1;
        eprintln!("animation {} ({} of {n})", self.anim_name(i), i + 1);
        self.pose(world, pipe);
    }

    /// `,` / `.` (a frame's worth), or the play's step (`dt` seconds at 30 frames a second).
    pub fn scrub(&mut self, frames: f32, world: &mut gamez::world::World, pipe: &mut Pipeline) {
        let Some(s) = self.seals.last_mut() else { return };
        let Some(n) = &self.anims[s.1] else { return };
        let Some(c) = client::seals::script(&self.cast, n) else { return };
        let len = c.frames.max(1) as f32;
        s.2 = (s.2 + frames / len).rem_euclid(1.0);
        self.pose(world, pipe);
    }

    /// `--seal TYPE[:ANIM[:T]]`: the type picked by name, a SEAL spawned, its animation set.
    pub fn spawn_named(
        &mut self,
        spec: &str,
        assets: &mut gamez::world::Assets,
        world: &mut gamez::world::World,
        pipe: &mut Pipeline,
        cam: &Fly,
    ) {
        let mut it = spec.split(':');
        let ty = it.next().unwrap_or("");
        match self
            .held
            .iter()
            .position(|&t| self.cast.chars.types[t].name.eq_ignore_ascii_case(ty.as_bytes()))
        {
            Some(i) => self.ty = i,
            None => {
                eprintln!("--seal: no type {ty} held by this world");
                return;
            }
        }
        self.spawn(assets, world, pipe, cam);
        if let Some(a) = it.next() {
            let t: f32 = it.next().and_then(|t| t.parse().ok()).unwrap_or(0.0);
            match self.anims.iter().position(|n| n.as_deref() == Some(a.as_bytes())) {
                Some(i) => {
                    if let Some(s) = self.seals.last_mut() {
                        s.1 = i;
                        s.2 = t;
                    }
                    self.pose(world, pipe);
                }
                None => eprintln!("--seal: no animation {a}"),
            }
        }
    }
}
