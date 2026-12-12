// Tests that need the game data are ignored without it: data/original is not in git, everyone makes it from their own
// copy of the game with tools/gen-data.sh (docs/port/datapack.md).
fn main() {
    println!("cargo::rustc-check-cfg=cfg(game_data)");
    println!("cargo::rerun-if-changed=../../data");
    if std::path::Path::new("../../data/original/modes.ron").is_file() {
        println!("cargo::rustc-cfg=game_data");
    }
}
