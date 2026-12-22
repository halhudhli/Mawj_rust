//! A window on a computer, used to look at the app while building it.
fn main() {
    let dir = std::env::var_os("MAWJ_DATA").map(Into::into).unwrap_or_else(|| std::env::temp_dir().join("mawj-preview"));
    let addons = std::env::var("MAWJ_ADDON").map(|a| a.split(',').map(String::from).collect()).unwrap_or_default();
    let service = std::env::var("MAWJ_SERVICE").ok().map(|s| (s, "preview".to_string()));
    mawj::run(dir, addons, service).expect("the window did not open");
}
