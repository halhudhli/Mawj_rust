# موج

تطبيق أفلام ومسلسلات للتابلت، مكتوب بلغة Rust وواجهة Slint. هذه إعادة بناء من الصفر لتطبيق موج.

- `crates/core`: الإضافات والشبكة والتخزين وتجهيز الصور، بلا أي ارتباط بالواجهة.
- `crates/app`: الواجهة وربطها بما خلفها.
- `android`: تغليف التطبيق في ملف APK.
- `ci`: الفحص والبناء في GitHub.

للمعاينة على الكمبيوتر: `cargo run -p mawj-app --bin mawj-preview`

الرخصة GPL-3.0. موج الأصلي مبني على Nuvio Enhanced. الخطوط: Amiri وIBM Plex Sans Arabic (رخصة OFL)، والأيقونات المتحركة من Gentleface (رخصة MIT)، ونصوص الرخص في `licenses`.
