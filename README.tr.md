<div align="center">

<img src="assets/branding/vokaledit-banner.png" alt="VokalEdit" width="420">

# VokalEdit

**Açık kaynaklı vokal sentez proje editörü — Windows ve Linux için Rust ve egui ile yazıldı.**

[![Sürüm](https://img.shields.io/github/v/release/QuityRolled/VokalEdit?label=s%C3%BCr%C3%BCm&color=FF7AB6&style=flat-square)](https://github.com/QuityRolled/VokalEdit/releases)
[![Lisans](https://img.shields.io/badge/lisans-MIT-1A2033?style=flat-square)](LICENSE)
[![Derleme](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml/badge.svg)](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml)
[![Platformlar](https://img.shields.io/badge/platformlar-Windows%20x64%20%7C%20Linux%20x64-FF9F5A?style=flat-square)](#indirme)
[![Rust](https://img.shields.io/badge/rust-1.99.0-orange?style=flat-square)](rust-toolchain.toml)
[![English](https://img.shields.io/badge/README-English-FF7AB6?style=flat-square)](README.md)

[İndirme](#indirme) · [Özellikler](#özellikler) · [Değişiklik kaydı](CHANGELOG.md)

</div>

## Genel bakış

VokalEdit, vokal sentezi projeleri hazırlamak için bir editördür. Şarkı sözlerini, notaları, perdeyi ve ifadeyi tek bir çalışma alanında toplar; sesi kendi Rust motoruyla üretir ve Windows x64 ile Linux x64 üzerinde çalışır. Kaynak kodu MIT lisansıyla açıktır.

## Özellikler

### Düzenleme

- Synthesizer V ailesine (1, 2 ve Flat) benzer bir çalışma alanı: piyano rulosu, aranjman, parça denetimleri ve transport bir arada.
- Çalma çizgisinde notayı ikiye bölme, notaları keskin veya yuvarlak gösterme, köşe yumuşaklığını ya da nota kenarlığını ayarlama.
- Aranjman ve piyano rulosu için ayrı yapışma ızgaraları; her görünüm kendi zaman ızgarasını izler.
- audio2score ile sesten nota çıkarma; WAV, MP3, FLAC, OGG ve AIFF dosyalarını aranjmana eşlik sesi olarak bırakma.
- Geri alma geçmişi, kısayollar, temalar ve görünüm ayarları.

### Sesler ve Türkçe

- Türkçe şarkı sözleri Türkçe karakterlerle (ç, ş, ğ, ı, ö, ü) yazılır. Metni normal Türkçe yazarsınız; editör Türkçe hece kurallarını uygular ve fonemleri kendisi oluşturur.
- Dreamtonics Studio gerekmeden ses bankası kurma: `.svpk`, `.sfpk`, `.sfpks` ve `.zip` paketleri ile açılmış ses bankası klasörleri.
- Ses bankalarını ve modelleri internetten uygulamanın içinden indirme.
- R1, R2, R3 ve Flat bankaları aynı kütüphanede; telaffuz sözlükleri, elle fonem düzenleme, hazır ayarlar ve growl denetimleri de yanında.
- Arayüz çevirileri; Türkçe dahil.

### Sentez

- Vulkan ve WGSL ile GPU sentezi, ayrıca CPU sentezi.
- GPU gölgelendiricisi kabul edilmezse motor CPU yoluna döner. Hesaplama aygıtını ayarlardan seçebilirsiniz.
- Neural Engine Tuner, bu bilgisayarda gerçek sentez adımlarını ölçer ve hızlı arka uç, iş parçacığı sayısı ile döşeme profili seçmeye yardım eder.
- Arka planda render: iş sürerken düzenleme ve çalma akıcı kalır.
- Discord Rich Presence (RPC) desteği.

### Projeler ve araçlar

- Synthesizer V (`.svp`), UTAU (`.ust`), VOCALOID, VoiSona ve diğer yaygın biçimleri açma. Dönüştürme Rust içinde yapılır; Node.js kurmak gerekmez.
- Etkin parçaları UTAU `.ust` biçiminde dışa aktarma.
- Ses bankası kurucusu paketleri, demetleri ve klasörleri tek yerden işler.

## İndirme

Derlemeleri [GitHub Releases](https://github.com/QuityRolled/VokalEdit/releases/latest) sayfasından alın. Her sürüm iki masaüstü paketi sunar:

| Platform | Paket | Başlatma |
| --- | --- | --- |
| Windows x64 (ana) | `VokalEdit-win-x64.zip` | Zip'i açın ve `vokaledit.exe` dosyasını çalıştırın. `std-resources` klasörünü exe'nin yanında tutun. |
| Linux x64 | `VokalEdit-linux-x64.tar.gz` | Arşivi açın ve `./vokaledit` komutunu çalıştırın. `std-resources` klasörünü uygulamanın yanında tutun. |

Gerekli tüm dosyalar arşivin içindedir. Rust veya Visual Studio kurmanız gerekmez. Ses bankaları, modeller ve fonem verileri pakete dahil değildir.

## İlk adımlar

1. Sisteminize uygun arşivi Releases sayfasından indirin ve açın.
2. Bir ses bankası kurun: `.svpk`, `.sfpk`, `.sfpks`, `.zip` veya açılmış bir ses bankası klasörünü kurucuya verin ya da ayarlardan bir kütüphane klasörü ekleyin. Ses bankası ve model indirmeleri de uygulama içinden yapılabilir.
3. Bir proje açın (örneğin Synthesizer V `.svp` dosyası), bir ses seçin, ardından render alın veya çalın.

## Katkı ve lisans

Hata bildirimleri, düzeltmeler, çeviriler ve öneriler issue ve pull request yoluyla memnuniyetle karşılanır. Değişiklikleri dar tutun ve pull request açmadan önce derlemeyi deneyin.

VokalEdit MIT lisansıyla yayınlanır; ayrıntılar için LICENSE ve NOTICE dosyalarına bakın.

Proje, özgün RynthVX projesine dayanır. Temel için ItsPoofy'ye ve RynthVX katkıcılarına çok teşekkürler.
