## English

### Upstream sync (ItsPoofy/rynthvx master, 45 commits)

- Voice and synthesis fixes: R3 voice settings and extended vocal modes, independent timing for compatible R3 banks, R2 AI phoneme timing and strength edits, blank R2 AI lyrics rendered as silence, R2 STD decoding with the voicebank Nyquist frequency, embedded pitch models for R2 and legacy banks, R2 STD timing preview, R1 consonant controls and shared language tables, harder rendering and unit selection, zero-frame notes skipped before lyric resolution, blank-lyrics pitch/timing preserved, and stale phoneme offsets no longer failing render groups.
- Pronunciation and timing fixes: Chinese coda timing aligned across score and pitch, cross-language X-SAMPA resolved against older voice tables, Spanish written phonemes split at Spanish syllable boundaries, and remaining syllables kept on the final continuation.
- Voice library and resources: nested Flat singers discovered under library categories, named voice folders resolved with separate NOFS revision identity, Flat shared R2 pitch model discovery and Resources override, shared pitch files managed under Pronunciation Models, and duration model availability restored.
- Editor and UI: global settings search, unified instrument drawing tools, instrument dynamics drawing and editing, freehand curve spacing and stroke reduction, box-select and move parameter points together, repair of recoverable freehand curves, selected arrangement group editing, piano eraser, script shortcuts, volume scrolling, theme colors on voice controls, contextual shortcuts with status bar toggle, SV1 manual pitch markers and unified zoom visibility, installed dictionary import, translation file discovery, VST3 editor hosting on macOS and Linux with window resize, teardown, resource lookup and integer width fixes, Product Manager track type switching, and a project-check private field fix.
- Kept VokalEdit's existing native Rust project converter. Upstream also replaced the Node.js converter with native Rust in this range, but VokalEdit already had its own native converter and tests; the merge conflict kept the VokalEdit implementation, and the unused Node.js assets were removed.
- Skipped the upstream automatic updater and tag-release workflow. The updater points at RynthVX releases and installers, not VokalEdit's zip/tar.gz release flow; VokalEdit keeps its own `build.yml` release flow. No license or activation patch was present in these 45 commits.

### Kept from VokalEdit

- Turkish vocal/phoneme work, separate piano-roll and arrangement snap settings, GPU/Vulkan and compute-device settings, growl, neural tuner, encrypted Flat voicebank decryption on Linux and macOS, voicebank installation, Extract Notes, About version display, bilingual changelog, `build.yml` version stamping and the v0.1.75 `+` split and manual `-` sustain fixes remain in place.
- The Cargo cache path in `build.yml` was corrected to `~/.cargo/git/db`.

### Build and tests

- The merge conflicts kept the VokalEdit side and added the upstream fixes around it. Local `cargo test --lib` passes all 299 tests, including the v0.1.75 pronunciation and manual sustain regressions. Cloud Build produces the Windows zip and Linux tar.gz release packages.

## Türkçe

### Upstream birleştirmesi (ItsPoofy/rynthvx master, 45 commit)

- Ses ve sentez düzeltmeleri: R3 ses ayarları ve genişletilmiş vokal modları, uyumlu R3 bankaları için bağımsız zamanlama, R2 AI fonem zamanlama ve güç düzenlemeleri, boş R2 AI şarkı sözlerinin sessiz olarak işlenmesi, R2 STD çözümlemede ses bankası Nyquist frekansı, R2 ve eski bankalar için gömülü perde modelleri, R2 STD zamanlama önizlemesi, R1 ünsüz kontrolleri ve ortak dil tabloları, daha sağlam render ve birim seçimi, sıfır kareye düşen notaların söz çözümünden önce atlanması, boş sözlerde perde ve zamanlamanın korunması ve eski fonem ofsetlerinin render grubunu artık bozmaması.
- Telaffuz ve zamanlama düzeltmeleri: Çince koda zamanlamasının skor ve perde arasında hizalanması, eski ses tablolarına karşı diller arası X-SAMPA çözümü, İspanyolca yazılı fonemlerin İspanyolca hece sınırlarında bölünmesi ve kalan hecelerin son devam notasında korunması.
- Ses kütüphanesi ve kaynaklar: kütüphane kategorileri altındaki iç içe Flat şarkıcılarının bulunması, adlandırılmış ses klasörlerinin ayrı NOFS revizyon kimliğiyle çözülmesi, Flat ortak R2 perde modelinin bulunması ve Kaynaklar geçersiz kılması, Telaffuz Modelleri altında ortak perde dosyalarının yönetimi ve süre modeli kullanılabilirliğinin geri getirilmesi.
- Düzenleyici ve arayüz: genel ayar araması, birleştirilmiş enstrüman çizim araçları, enstrüman dinamik çizimi ve düzenlemesi, serbest perde eğrisi aralığı ve çizgi azaltma, parametre kontrol noktalarını kutuyla seçip birlikte taşıma, kurtarılabilir serbest eğrilerin onarılması, seçili aranjman gruplarını düzenleme, piyano silgisi, script kısayolları, ses kaydırma, ses kontrollerinde tema renkleri, bağlamsal kısayollar ve durum çubuğu seçeneği, SV1 manuel perde işaretleri ve birleşik yakınlaştırma görünürlüğü, yüklü sözlük içe aktarma, çeviri dosyası keşfi, macOS ve Linux'ta VST3 düzenleyici barındırma ile pencere boyutlandırma, kapanış, kaynak arama ve tamsayı genişliği düzeltmeleri, Ürün Yöneticisi'nde parça türü değiştirme ve proje denetimindeki özel alan düzeltmesi.
- VokalEdit'in mevcut yerel Rust proje dönüştürücüsü korundu. Upstream de bu aralıkta Node.js dönüştürücüsünü yerel Rust ile değiştirdi, ancak VokalEdit'te zaten kendi yerel dönüştürücüsü ve testleri vardı; çakışmada VokalEdit uygulaması korundu ve kullanılmayan Node.js dosyaları kaldırıldı.
- Upstream otomatik güncelleyici ve etiket release iş akışı alınmadı. Güncelleyici RynthVX release ve kurulum dosyalarını gösteriyor; VokalEdit kendi zip/tar.gz release akışını kullanıyor. Bu 45 commit içinde lisans veya aktivasyon yaması yoktu.

### VokalEdit'ten korunanlar

- Türkçe vokal/fonem çalışmaları, ayrı piyano rulosu ve aranjman snap ayarları, GPU/Vulkan ve hesaplama cihazı ayarları, growl, sinirsel tuner, Linux ve macOS'ta şifreli Flat ses bankası çözme, ses bankası yükleme, Extract Notes, Hakkında sürüm gösterimi, çift dilli değişiklik kaydı, `build.yml` sürüm damgası ve v0.1.75 `+` bölme ile elle `-` uzatma düzeltmeleri yerinde kaldı.
- `build.yml` içindeki Cargo önbellek yolu `~/.cargo/git/db` olarak düzeltildi.

### Derleme ve testler

- Çakışmalarda VokalEdit tarafı korundu ve upstream düzeltmeleri çevresine eklendi. Yerel `cargo test --lib` 299 testin tamamını geçti; v0.1.75 telaffuz ve elle uzatma regresyon testleri dahil. Bulut Build Windows zip ve Linux tar.gz release paketlerini üretiyor.
