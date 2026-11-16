//! The menu's node tree (`ui::menu`) from the disc's designs: every front-end dialog built as
//! LoadFromDesign builds it, each object's node under the node its CHILDOF names (else the
//! backplane), placed at its parent's place plus its own, the fader last but the pop-up on the
//! foreplane. The packets the walk makes are held to the port's recorded fields by
//! `examples/fe_frames.rs`. SKIPs (passes, saying so) without the disc.

use ui::assets::RdrArchives;
use ui::design::Design;
use ui::menu::{MAX_Z, Menu};

#[test]
fn menu_trees() {
    let Some(disc) = oracle::disc() else {
        println!("SKIP: no disc");
        return;
    };
    let mut files = gamez::files::Files::new(disc);
    let arch = RdrArchives::front_end(&mut files);
    let mut names: Vec<String> = vec![];
    for (_, z) in &arch.archives {
        if let Some(z) = z {
            for k in &z.root.children {
                let Some(n) = &k.name else { continue };
                let n = String::from_utf8_lossy(n).to_string();
                if n.to_ascii_lowercase().starts_with("dlg") && n.to_ascii_lowercase().ends_with(".rdr") && !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    let (mut menus, mut nodes, mut nested, mut forward) = (0, 0, 0, 0);
    for n in &names {
        let Some(d) = arch.read(n).and_then(|r| Design::load(&r)) else {
            continue;
        };
        let m = Menu::load_from_design(&d, &|_| true);
        menus += 1;
        let fore = &m.nodes[m.fore];
        assert_eq!(fore.matrix[14], MAX_Z - 1.0);
        let k = fore.children.len();
        assert_eq!(fore.children[k - 2], m.fader.unwrap(), "{n}: the fader before the pop-up");
        assert_eq!(fore.children[k - 1], m.popup.unwrap());
        assert!(!m.nodes[m.popup.unwrap()].active);
        for o in &m.objs {
            let Some(obj) = &o.obj else { continue };
            nodes += 1;
            let node = &m.nodes[o.node];
            let parent = node.parent.unwrap();
            // the search runs as the object is added: a CHILDOF naming a node made later finds
            // nothing then (the backplane)
            let named_earlier = m.nodes[..o.node].iter().any(|x| x.name == obj.child_of);
            if obj.child_of.is_empty() || !named_earlier {
                assert_eq!(parent, m.back, "{n} {:?}", String::from_utf8_lossy(&obj.name));
                if !obj.child_of.is_empty() {
                    forward += 1;
                }
            } else {
                nested += 1;
                assert_eq!(m.nodes[parent].name, obj.child_of);
            }
            let w = m.world(o.node);
            let pw = m.world(parent);
            assert_eq!((w[12], w[13]), (pw[12] + obj.x as f32, pw[13] + obj.y as f32));
        }
    }
    println!("{menus} menus, {nodes} objects' nodes, {nested} under another object, {forward} naming a node made later");
    assert!(menus > 90);
}
