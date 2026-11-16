//! controller.rdr's layouts as `ctrl::layouts` reads them (bytes as the record's K line).
fn main() {
    let mut f = gamez::files::Files::new(oracle::disc().expect("disc"));
    for l in sim::ctrl::layouts(&mut f).expect("controller.rdr") {
        println!("{:10} {:02x?}", String::from_utf8_lossy(&l.name), l.bytes());
    }
}
