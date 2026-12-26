<div align="center">

<img src="assets/branding/vokaledit-banner.svg" alt="VokalEdit" width="420">

# VokalEdit

**Windows ve Linux için şarkı sesi editörü — yerel Rust motoru üzerinde SynthV tarzı çalışma akışı.**

[![Sürüm](https://img.shields.io/github/v/release/QuityRolled/VokalEdit?label=s%C3%BCr%C3%BCm&color=FF7AB6&style=flat-square)](https://github.com/QuityRolled/VokalEdit/releases)
[![Lisans](https://img.shields.io/badge/lisans-MIT-1A2033?style=flat-square)](LICENSE)
[![Derleme](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml/badge.svg)](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml)
[![Platformlar](https://img.shields.io/badge/platformlar-Windows%20x64%20%7C%20Linux%20x64-FF9F5A?style=flat-square)](#indirme)
[![Rust](https://img.shields.io/badge/rust-1.99.0-orange?style=flat-square)](rust-toolchain.toml)

[![English](https://img.shields.io/badge/English-read-1A2033?style=flat-square)](README.md) · [İndirme](#indirme) · [Özellikler](#özellikler) · [Değişiklik kaydı](CHANGELOG.md)

</div>

## VokalEdit nedir?

VokalEdit, vokal sentez projeleri için bir şarkı sesi editörüdür. Notaları, şarkı sözlerini, perdeyi ve ifade eğrilerini piyano rulosunda düzenler; ses bankalarını ve kaynakları yönetir; vokalleri yerel Rust sentez motorunda işler. [RynthVX](https://github.com/ItsPoofy/rynthvx) projesinin bir çatalıdır; kendi çalışma akışı, Türkçe dil desteği ve işleme iyileştirmeleriyle gelir.

**Windows x64** ve **Linux x64** üzerinde çalışır. Yayın paketlerini kullanmak için Dreamtonics Studio, Rust veya Visual Studio kurmak gerekmez.

## Özellikler

### Düzenleme ve çalışma akışı

- **Piyano rulosu düzenleme**: notalar, şarkı sözleri, perde ve ifade eğrileri; ayrıca parçalar ve bölümler için aranjman görünümü.
- **Ayrı snap ayarları**: aranjman düzenlemeleri ve piyano rulosu kendi ızgarasına ayrı ayrı yapışır.
- **Notayı Böl** (Split Note): çalma çizgisindeki notayı ve perde eğrilerini özelliklerini kaybetmeden ikiye böler; kısayolu vardır.
- **Keskin ve yuvarlak nota şekilleri**: ayarlanabilir köşe keskinliği veya yuvarlaklığı ve isteğe bağlı nota kenarlığı.
- **Durdururken başa dön** anahtarı (Return to Start on Stop) üst transport çubuğunda. Varsayılan olarak kapalıdır: Durdur çubuk durduğu yerde kalır, Play oradan devam eder. Açıldığında Durdur çubuğu başa alır.
- **Sesten nota çıkarma** (Extract Notes): aynı perdedeki hecelerin bölünmesini denetleyen **Detay oranı** (Detail) kaydırıcısı (0–100), ayrıca deneysel ayarlarda **TIFA + GAME** transkripsiyonu.
- **Ses sürükle-bırak**: WAV, MP3, FLAC, OGG ve AIFF dosyalarını aranjmana enstrümantal parça olarak bırakma.
- **Geri alma geçmişi**, bağlama duyarlı kısayollar, durum çubuğu anahtarları, temalar ve görünüm ayarları.
- **UTAU `.ust` dışa aktarma** ve yerel projeler, SynthV, UTAU, MusicXML, MIDI ve diğer desteklenen biçimler için proje içe aktarma.

### Sesler ve diller

- **Türkçe fonemleştirme**: gerçek Türkçe şarkı sözleri, Türkçe hece bölme, paket içindeki `TurkceTamlar.json` sözlüğü ve schwa, yumuşak ğ, k/g, seslenme, ulama ile açık/kapalı e için bağlama duyarlı telaffuz kuralları.
- **Nota başına otomatik dil seçimi**: Türkçe vokaller ses bankasının desteklediği dilleri izler; elle fonem girmek gerekmez.
- **Dreamtonics Studio olmadan ses bankası kurma**: `.svpk`, `.sfpk`, `.sfpks`, `.zip` paketleri ve açılmış ses bankası klasörleri.
- **Ses kütüphanesi**: klasör taraması, yönetilen kopyalar, ayrı NOFS sürüm kimlikleri ve ortak perde modeli keşfi.
- **R1, R2 ve R3 motorları**: R2 AI Flat bankaları, kütüphane kategorileri altındaki Flat şarkıcılar ve ortak fonem tabloları dahil.
- **Telaffuz ve fonem düzenleme**: sözlükler, elle fonem, X-SAMPA geçersiz kılmaları, ses ön ayarları ve ayar denetimleri.
- **Growl denetimleri** ve diğer deneysel ses denetimleri; parça başına veya devralınan ayarlarla.

### Sentez ve performans

- **Yerel Rust sentez motoru**: yoğun katmanlar, 1B evrişim, ters evrişim, GRU hücreleri ve dikkat için GPU hesaplama.
- **Cihazda kalan katman zincirleri**: ara tensörler GPU'da kalır. GPU bir gölgelendiriciyi reddederse CPU yolu çalışır.
- **Hesaplama cihazı seçimi**: **Ayarlar → Genel → Hesaplama Cihazı** altında Otomatik, yalnızca CPU veya belirli bir bağdaştırıcı.
- **Neural Engine Tuner** karşılaştırması: işlem başına GPU ve CPU süreleri; ayrıca sürümler arası ölçüm için yerleşik sentez karşılaştırması.
- **Gürültü üretimi, uyarım, filtre bankaları ve postfiltre** referans yol olarak CPU'da kalır.

### Arayüz

- **SynthV Studio tarzı yerleşim**: sade transport çubuğu, piyano rulosu, aranjman görünümü ve parça denetimleri.
- **Çeviriler**: `assets/locales` üzerinden; Türkçe arayüz çeviri dosyası dahil.
- **Hakkında penceresi**: VokalEdit banner'ı, sürüm etiketi ve motor durumu.

## İndirme

En son derlemeyi **[GitHub Releases](https://github.com/QuityRolled/VokalEdit/releases/latest)** sayfasından alın.

| Platform | Dosya | Nasıl çalıştırılır | Gereksinimler |
| --- | --- | --- | --- |
| Windows x64 | `VokalEdit-win-x64.zip` | Zip dosyasının tamamını açıp `vokaledit.exe` dosyasını çalıştırın. `std-resources` klasörünü exe'nin yanında tutun. | DirectX 12 GPU |
| Linux x64 | `VokalEdit-linux-x64.tar.gz` | Arşivi açıp `./vokaledit` komutunu çalıştırın. `std-resources` klasörünü çalıştırılabilir dosyanın yanında tutun. | Vulkan veya OpenGL, ALSA aygıtı, XDG portal arka ucu |

Her sürüm `v0.1.<run_number>` etiketiyle işaretlenir ve her yeşil `master` derlemesinde CI tarafından üretilir. Tek başına exe indirmesi yoktur: uygulamanın ihtiyacı olan her şey zip veya tar.gz içindedir. Paketler bulut derlemesinden gelir; yerelde Rust veya Visual Studio kurmak gerekmez.

## Sesleri siz sağlarsınız

Ses bankaları, modeller ve fonem verileri **pakete dahil değildir** ve **bu depoda bulunmaz**.

Bunları **Ayarlar → Kaynaklar** bölümünden veya ilk açılış sihirbazından gösterin. Kaynakları bulundukları klasörde bırakıp o klasörleri ekleyebilir ya da yönetilen kütüphaneye kopyalayabilirsiniz:

- `Library/Voices` — ses bankaları
- `Library/Instruments` — enstrüman kütüphaneleri ve oda paketleri
- `Library/Phonemes` — fonem verileri

Bazı özellikler için depoda olmayan dış model dosyaları da gerekir; örneğin ses-nota dönüştürme için `audio2score.dnni` ve `audio2score-b.bin`. Bu dosyaları uygulamanın yanına koyun veya bu dosyaların zaten bulunduğu bir SynthV Studio kurulumunu kullanın. Diğer şarkı uygulamalarının otomatik algılanması yalnızca Windows'ta çalışır. Linux'ta klasörleri elle ekleyin.

## Ekran görüntüleri

Ekran görüntüleri yakında eklenecek.

<!-- screenshot: main window -->

<!-- screenshot: settings and resources -->

<!-- screenshot: first-run wizard -->

## Kaynaktan derleme

`rust-toolchain.toml` içinde belirtilen **Rust 1.99.0** gerekir.

**Windows** — MSVC derleme araçları, Windows SDK ve DirectX 12 GPU gerekir:

```powershell
cargo build --release --locked
target\release\vokaledit.exe
```

**Linux** — CI'ın kurduğu sistem paketlerini ve çalışma kütüphanelerini kurun:

```sh
sudo apt install build-essential pkg-config libasound2-dev libwayland-dev libxkbcommon-dev \
  libvulkan1 libegl1 libgl1 xdg-desktop-portal xdg-desktop-portal-gtk \
  fontconfig fonts-noto-cjk
cargo build --release --locked
./target/release/vokaledit
```

Derleme ayrıca `std-resources` klasörünü üretir. Uygulamayı başka bir yere kopyalarken bu klasörü ikili dosyanın yanında tutun.

Testleri çalıştırmak için:

```sh
cargo test --release --locked
```

Her şey GitHub Actions (`.github/workflows/build.yml`) üzerinde Windows ve Linux için doğrulanır. Derleme almak için yerelde Rust kurmanız gerekmez: Releases sayfasındaki zip veya tar.gz dosyasını kullanın.

## Mimari

VokalEdit bir Rust çalışma alanıdır.

- Masaüstü arayüzü egui ve eframe ile wgpu kullanır.
- Sentez motoru iç paketlerde yaşar (`rynthvx` kütüphane hedefi, `librnni`, yerel R1/R2/R3 bileşenleri).
- `crates/` yalnızca Windows'ta derlenen VST3 ve ARA2 eklenti paketlerini tutar. Varsayılan derleme kök `vokaledit` paketidir ve eklenti paketlerini derlemez.

### GPU sentezi

Motor; yoğun (affine) katmanları, 1B evrişimi, ters evrişimi, GRU hücrelerini, öğe bazlı etkinleştirmeleri (relu, leaky relu, sigmoid, silu, tanh), gömme toplama, katman normalizasyonu, RMS normalizasyonu, kanal affine, ortalama havuzlama, softmax ve dikkati Windows ve Linux'ta **Ayarlar → Genel → Hesaplama Cihazı** bölümünde seçilen bağdaştırıcı üzerinde wgpu hesaplama gölgelendiricileri (`src/synthesis/gpu.rs`, `src/synthesis/gpu/*.wgsl`) olarak çalıştırır:

- **Otomatik** — en iyi kullanılabilir GPU bağdaştırıcısı, yoksa CPU.
- **Yalnızca CPU** — yalnızca CPU yolu.
- **Belirli bir bağdaştırıcı** — o bağdaştırıcı; açılamazsa CPU yoluna geri döner.

GEMM gölgelendiricisi döşemeli paylaşılan bellek kullanır. Arabellekler ve paketlenmiş ağırlıklar önbelleğe alınır ve işleme boyunca yeniden kullanılır. Bir GRU dizisinin tamamı tek GPU gönderiminde çalışır ve gizli durumunu ve çıktısını tek eşitlemeyle geri okur.

Bir model içindeki durumsuz katman dizileri (affine, öğe bazlı, gömme, normalizasyon, kanal affine) **cihazda kalan zincir** olarak çalışır: girdi bir kez VRAM'e gider, her ara tensör GPU'da kalır ve yalnızca son tensör geri okunur. Durumlu veya dinamik katmanlar (GRU, evrişim, bileşik katmanlar, dikkat) zinciri böler ve normal katman yolunu kullanır. GPU'nun reddettiği gölgelendirici atlanır ve CPU yolu çalışır.

Küçük katmanlar CPU'da kalır. Gürültü üretimi, uyarım, filtre bankaları ve postfiltre hâlâ CPU'da çalışır. CPU yolu referanstır ve yedektir. Ayarlar ve Hakkında penceresi motorun gerçekte kullandığı arka ucu gösterir.

GPU/CPU işlem sayılarını ve aşama sürelerini stderr'e yazdırmak için uygulamayı başlatmadan önce `VOKALEDIT_SYNTH_LOG=1` ayarlayın. Günlük arayüzde görünmez.

Sürümler arası hızı ölçmek için yerleşik karşılaştırmayı çalıştırın (ses modeli gerekmez):

```sh
cargo run --release --locked --bin rynthvx-synth -- bench --runs 3
```

Komut; üç modda (`cpu`, `hybrid_gpu`, `device_chain`) sabit kısa bir sentez grafiğini ve dikkat, gömme, havuzlama ile softmax için ayrı süreleri GPU ve CPU milisaniyesi olarak JSON biçiminde yazar. CI bu karşılaştırmayı her Linux derlemesinde çalıştırır.

## Değişiklik kaydı ve sürüm notları

Her sürüm **iki dilli notlar taşır: önce İngilizce, sonra Türkçe**. Aynı sürüm bölümü hem [CHANGELOG.md](CHANGELOG.md) dosyasına hem GitHub sürüm gövdesine `ci/changelog.rs` tarafından, önceki `v*` etiketinden bu yana gelen commit'lerden üretilerek yazılır. Bir sürüm için `CHANGELOG.md` dosyasını elle düzenlemeyin. Yayımlanan notlar için [Releases](https://github.com/QuityRolled/VokalEdit/releases) sayfasına bakın.

### Commit mesajları

- Commit başlığını İngilizce yazın. Geleneksel önek kullanın: `feat:` (Eklenen), `fix:` (Düzeltilen), `perf:` (Performans) ve `chore:`, `docs:`, `refactor:`, `test:`, `ci:` veya `build:` (Değişen). Öneki olmayanlar Diğer altına gider.
- Türkçe tek satırı commit gövdesine `TR:` satırı olarak ekleyin:

  ```text
  feat(transport): add Return to Start on Stop toggle

  TR: Durdururken başa dön anahtarı eklendi
  ```

- Commit'te `TR:` satırı yoksa üretici İngilizce satırı Türkçe bölüme de koyar ve eksik commit listesiyle uyarı yazar.
- Merge commit'leri ve CI sürüm commit'leri (`Update CHANGELOG for ...`) atlanır.
- `[no-release]` içeren push sürüm işini çalıştırmaz ve `CHANGELOG.md` dosyasını değiştirmez.
- Yerelde kuru çalıştırma: `rustc --edition 2021 -O ci/changelog.rs -o /tmp/vokaledit-changelog && /tmp/vokaledit-changelog --tag v0.1.78 --dry-run --repo .`

## Katkılar ve lisans

VokalEdit [MIT lisansı](LICENSE) ile yayımlanır. Özgün telif hakkı için [NOTICE](NOTICE) dosyasına bakın.

VokalEdit, [RynthVX](https://github.com/ItsPoofy/rynthvx) (MIT) projesinin bir çatalıdır. Sentez motoru, arayüz temeli ve eklenti çalışmaları için RynthVX projesine ve katkıda bulunanlara teşekkürler.
