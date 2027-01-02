<div align="center">

<img src="assets/branding/vokaledit-banner.png" alt="VokalEdit" width="420">

<img src="docs/assets/ve-256.png" alt="VokalEdit logosu" width="96" height="96">

# VokalEdit

© 2027-2028 QuityRolled

**Bağımsız açık kaynaklı vokal sentez editörü — Windows ve Linux için Rust ve egui ile yazıldı.**

[![Sürüm](https://img.shields.io/github/v/release/QuityRolled/VokalEdit?label=s%C3%BCr%C3%BCm&color=FF7AB6&style=flat-square)](https://github.com/QuityRolled/VokalEdit/releases)
[![Lisans](https://img.shields.io/badge/lisans-MIT-1A2033?style=flat-square)](LICENSE)
[![Derleme](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml/badge.svg)](https://github.com/QuityRolled/VokalEdit/actions/workflows/build.yml)
[![Platformlar](https://img.shields.io/badge/platformlar-Windows%20x64%20%7C%20Linux%20x64-FF9F5A?style=flat-square)](#indirme)
[![Rust](https://img.shields.io/badge/rust-1.99.0-orange?style=flat-square)](rust-toolchain.toml)
[![English](https://img.shields.io/badge/README-English-FF7AB6?style=flat-square)](README.md)

[İndirme](#indirme) · [Özellikler](#özellikler) · [Değişiklik kaydı](CHANGELOG.md)

**Site:** [quityrolled.github.io/VokalEdit/tr/](https://quityrolled.github.io/VokalEdit/tr/) · [English](https://quityrolled.github.io/VokalEdit/)

</div>

## Genel bakış

VokalEdit bağımsız bir vokal sentez editörüdür. Şarkı söyleyen sesleri ayarlayan ve render alan insanlar için ücretsiz, açık kaynak bir uygulamadır. Sözleri, notaları, perdeyi ve ifadeyi tek bir editör penceresinde toplarsınız; uygulama sesi kendi Rust motoruyla üretir. Windows x64 ve Linux x64 üzerinde çalışır, tamamen çevrimdışı kullanılır ve hesap, bulut ya da telemetri gerektirmez. Kaynak kodu MIT lisansıyla açıktır.

## Özellikler

### Düzenleme

- Piyano rulosu, aranjman görünümü ve parça denetimleri tek pencerede; modern şarkı sentezleyicilerin iş akışına uygun bir düzen.
- Çalma çizgisinde notayı ikiye bölme, keskin veya yuvarlak nota biçimi seçme, köşe yumuşaklığını ya da nota kenarlığını ayarlama.
- Aranjman ve piyano rulosu için ayrı yapışma ızgaraları; her görünüm kendi zaman ızgarasını izler.
- AI nota çıkarımı köprüsüyle sesten nota alma; WAV, MP3, FLAC, OGG ve AIFF dosyalarını aranjmana eşlik sesi olarak bırakma.
- Perde, vibrato, growl, akort, nota zamanlaması ve zaman germeyi doğrudan editörde düzenleme.
- Geri alma geçmişi, kısayollar, temalar ve görünüm ayarları.

### Sesler

- Tam UTAU ses bankası desteği: bir banka klasöründen başlayın; VokalEdit CV, VCV ve CVVC bankalarını algılar.
- Yerleşik `oto.ini` düzenleyici ve kayıtları hizada tutan VCV/CVVC takma ad (alias) eşleme.
- UTAU dizi dosyalarını (`.ust`) UTF-8 veya Shift-JIS kodlamasıyla içe ve dışa aktarma; perde büküm (pitch bend) verisi dahil.
- UTAU bayrakları: `g`, `B`, `Y`, `H` ve `h` okunur ve uygulanır.
- Banka tarama, bir bankayı eksik dosya ve bozuk kayıtlar için denetler; teşhis paneli sonuçları sade bir dille gösterir.
- Ek araç gerekmeden ses bankası kurma: `.svpk`, `.sfpk`, `.sfpks` ve `.zip` paketleri ile açılmış ses bankası klasörleri.
- Ses bankalarını ve modelleri internetten uygulamanın içinden indirme.
- R1, R2, R3 ve Flat bankaları aynı kütüphanede; telaffuz sözlükleri, elle fonem düzenleme, hazır ayarlar ve growl denetimleri de yanında.
- İngilizce ve Japonca bankalarda Türkçe fonem eşleme; yalnızca Türkçe seçiliyken çalışır.
- Tam İngilizce ve Türkçe arayüz.

### Sentez

- Linux'ta Vulkan ve WGSL, Windows'ta DirectML ile GPU sentezi; ayrıca CPU yolu.
- GPU gölgelendiricisi kabul edilmezse motor CPU yoluna döner. Hesaplama aygıtını ayarlardan seçebilirsiniz.
- Paralel render, birkaç ses grubunu aynı anda çalıştırır; render önbelleği değişmeyen işi yeniden kullanır.
- Neural Engine Tuner, bu bilgisayarda gerçek sentez adımlarını ölçer ve hızlı arka uç, iş parçacığı sayısı ile döşeme profili seçmeye yardım eder.
- Arka planda render: iş sürerken düzenleme ve çalma akıcı kalır.
- Render aşama sürelerini (model yükleme, akustik çıkarım, vocoder, son işleme, dosya yazma) stderr'e yazmak için `VOKALEDIT_RENDER_PROFILE=1` ayarlayın. Günlük varsayılan olarak sessizdir.
- Discord Rich Presence (RPC) entegrasyonu.

### Projeler ve araçlar

- Synthesizer V (`.svp`), UTAU (`.ust`), VOCALOID, VoiSona ve diğer yaygın biçimleri açma. Dönüştürmeyi yerel Rust dönüştürücüler yapar; Node.js kurmak gerekmez.
- Etkin parçaları UTAU `.ust` veya USTX biçiminde dışa aktarma.
- UTS (`.uts`) projelerini içe ve dışa aktarma.
- Ses bankası kurucusu paketleri, demetleri ve klasörleri tek yerden işler.
- VokalEdit'in kendi güncelleyicisi vardır. GitHub Releases ve sağlama toplamı dosyasını okur; indirmeden veya kurmadan önce sorar.

## İndirme

Derlemeleri [GitHub Releases](https://github.com/QuityRolled/VokalEdit/releases/latest) sayfasından alın. Her sürüm iki masaüstü paketi sunar:

| Platform | Paket | Başlatma |
| --- | --- | --- |
| Windows x64 (ana) | `VokalEdit-win-x64.zip` | Zip'i açın ve `vokaledit.exe` dosyasını çalıştırın. `std-resources` klasörünü exe'nin yanında tutun. |
| Linux x64 | `VokalEdit-linux-x64.tar.gz` | Arşivi açın ve `./vokaledit` komutunu çalıştırın. `std-resources` klasörünü uygulamanın yanında tutun. |

Gerekli tüm dosyalar arşivin içindedir. Rust veya Visual Studio kurmanız gerekmez. Ses bankaları, modeller ve fonem verileri pakete dahil değildir.

## İlk adımlar

1. Sisteminize uygun arşivi Releases sayfasından indirin ve açın.
2. Bir ses bankası ekleyin: `.svpk`, `.sfpk`, `.sfpks`, `.zip` veya açılmış bir ses bankası klasörünü kurucuya verin, UTAU banka taramasını bir `oto.ini` klasörüne yöneltin ya da ayarlardan bir kütüphane klasörü ekleyin. Ses bankası ve model indirmeleri de uygulama içinden yapılabilir.
3. Bir proje açın (örneğin Synthesizer V `.svp` veya UTAU `.ust` dosyası), bir ses seçin, ardından render alın veya çalın.

## Katkı ve lisans

Hata bildirimleri, düzeltmeler, çeviriler ve öneriler issue ve pull request yoluyla memnuniyetle karşılanır. Değişiklikleri dar tutun ve pull request açmadan önce derlemeyi deneyin. İngilizce ve Türkçe metni eşit tutun.

VokalEdit MIT lisansıyla yayınlanır; ayrıntılar için LICENSE ve NOTICE dosyalarına bakın. İsteğe bağlı OpenUtau'dan alınan (MIT) UTAU motoru OpenUtau (MIT), Copyright (c) 2014 StAkira temel alır; tam bildirim için NOTICE dosyasına bakın.

VokalEdit, özgün RynthVX projesinin bir çatalıdır. Temel için ItsPoofy'ye ve RynthVX katkıcılarına çok teşekkürler. RynthVX çatal bildirimi ve NOTICE dosyası bu deponun parçası olarak kalır.

© 2027-2028 QuityRolled
