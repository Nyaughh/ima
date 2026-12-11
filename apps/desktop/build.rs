//! Puts an application manifest in the Windows exe. Without one, Windows
//! stretches the first-run window on scaled screens and gives it the controls
//! of twenty years ago.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest::embed_manifest(embed_manifest::new_manifest("dev.lh3k.ima")).expect("could not embed the manifest");
    }
}
