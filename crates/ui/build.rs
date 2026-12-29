fn main() {
    let manifest = "../../app/Cargo.toml";
    println!("cargo::rerun-if-changed={manifest}");
    let text = std::fs::read_to_string(manifest).expect("the app's manifest is readable");
    let version = text
        .lines()
        .find_map(|line| line.strip_prefix("version = "))
        .expect("the app has a version")
        .trim_matches('"');
    println!("cargo::rustc-env=APP_VERSION={version}");
}
