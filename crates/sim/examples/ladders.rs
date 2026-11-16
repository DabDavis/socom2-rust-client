//! The world's ladders as CMission::CreateLadderTable finds them: every node with a polygon whose
//! app flags (the DI head's flags word, bits 20-22) are 2, its polygons' points through the node's
//! matrices up the tree (row vectors: p * leaf * ... * the world's child). `ladders [map]`.
fn mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    std::array::from_fn(|i| (0..4).map(|k| a[i / 4 * 4 + k] * b[k * 4 + i % 4]).sum())
}
fn walk(n: &gamez::node::Node, chain: &mut Vec<[f32; 16]>, depth: usize) {
    chain.push(n.matrix());
    let lad: Vec<_> = n
        .dis
        .iter()
        .filter(|d| (u32::from_le_bytes(d.head[8..12].try_into().unwrap()) >> 20) & 7 == 2)
        .collect();
    if !lad.is_empty() {
        let mut m = [1.0, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
        for x in chain.iter().skip(1).rev() {
            m = mul(&m, x);
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for d in &lad {
            for p in &d.points {
                for i in 0..3 {
                    let w = p[0] * m[i] + p[1] * m[4 + i] + p[2] * m[8 + i] + m[12 + i];
                    lo[i] = lo[i].min(w);
                    hi[i] = hi[i].max(w);
                }
            }
        }
        println!(
            "{} depth {depth}: {} ladder polygons, world box {lo:?} .. {hi:?}",
            String::from_utf8_lossy(&n.name),
            lad.len()
        );
    }
    for c in &n.children {
        walk(c, chain, depth + 1);
    }
    chain.pop();
}
fn main() {
    let map = std::env::args().nth(1).unwrap_or("m51".into());
    let disc = oracle::disc().expect("disc");
    let game = disc
        .entries()
        .iter()
        .map(|e| e.path.to_ascii_lowercase())
        .find(|p| p.ends_with(&format!("/{map}.zdb")))
        .expect("zdb");
    let mut files = gamez::files::Files::new(disc);
    files.mount(Some(&game)).expect("the package");
    let mut eng = gamez::world::Engine::new();
    let world = eng.load_world(&mut files, &map).flatten().expect("LoadWorld");
    walk(&world.tree, &mut vec![], 0);
}
