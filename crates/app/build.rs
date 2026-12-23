fn main() {
    slint_build::compile("ui/main.slint").expect("the interface did not compile");

    // The two fonts that are locked in this repository. A build without the owner's key goes without them.
    println!("cargo:rerun-if-env-changed=MAWJ_SEALED");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("sealed");
    let mut data = std::env::var("MAWJ_SEALED").ok().filter(|p| !p.is_empty()).map(|p| std::fs::read(p).expect("MAWJ_SEALED")).unwrap_or_default();
    // Their licence asks that nobody can lift them out of the app as font files.
    lock(&mut data);
    std::fs::write(out, data).unwrap();

    // The translation's key, so that it does not lie readable in the app. This hides it; it is no safe.
    println!("cargo:rerun-if-env-changed=MAWJ_GEMINI_KEY");
    let mut key = std::env::var("MAWJ_GEMINI_KEY").unwrap_or_default().trim().to_string().into_bytes();
    lock(&mut key);
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("word"), key).unwrap();
}

/// The same again unlocks; see `faces::unlocked`.
fn lock(data: &mut [u8]) {
    let mut k = 0x9e37_79b9_7f4a_7c15u64;
    for b in data {
        k ^= k << 13;
        k ^= k >> 7;
        k ^= k << 17;
        *b ^= k as u8;
    }
}
