# v0.2.14

## English

### Added: Open UTAU .uar project archives

- `.uar` files are accepted by File > Open and by drag-and-drop. The archive's first `.ust` (case-insensitive name order when there are several) is imported with all existing UST fields: flags, envelope, volume, pan, velocity and modulation.
- The `wav/` folder inside the archive is extracted into a private temporary working folder. UST audio paths are resolved against that folder in session-only metadata; saving or exporting strips the temporary metadata so temporary paths never appear in the saved RVP or exported UST.
- A short Turkish/English status note says the project was opened from a `.uar` archive. The same ZIP safety rules apply: absolute paths, drive-letter paths and `..` entries are rejected, total uncompressed size is limited to 4 GiB, and Shift-JIS names are decoded. `.rar` and damaged ZIP files show clear errors, and an archive without a `.ust` reports that it has no UST and leaves no partial folder behind.
- Installing a bank from a `.uar` under Settings > Sound Banks still shows the existing "not supported, use zip" warning. Tests cover recognition, `wav/` extraction and path resolution, preserved UST fields, save/export path hygiene, multiple UST selection, unsafe paths, the size limit, missing UST cleanup, Shift-JIS names and `.rar`/broken ZIP errors.
- Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged. UI appearance was not checked visually in this environment.

### Added: UST note flags

- UST import reads each note's `Flags` string in source order and keeps unknown letters. For example `gB10Y0H40hX99F4L-2` stays exactly as written; unknown letters are not removed.
- The note panel has a "Flags" text row. Recognized flags (`g`, `B`, `Y`, `H`, `h`, `F`, `L`, `b`, `t`) show short Turkish/English hints, and unrecognized letters are marked "Not recognized / Tanınmıyor".
- Recognized flags shape the UTAU render with clamped values: `F` pitch shift in semitones (-24..24), `L` length scale in percent (0.25x-2x), `g` approximate gender/formant shift (-100..100), `B` approximate pitch-curve slope and attack emphasis, `Y` tail curve (-100..100), `H` start curve, `h` tail silence, `b` breath/noise (0..100), `t` tail transition (0..250 ms). Unsupported flags only stay in the saved string and do not change audio.
- UST export writes the flags string back unchanged. A project-level `[#SETTING] Flags` value is used when a note has no flags, and the note's own flags override it. Effective flags are part of the per-note render cache key, so changing a note's flags re-renders only that note.
- Tests cover ordered parsing and unknown-letter preservation, `F` and `L` effects, clamping, project fallback/override, export roundtrip and per-note cache invalidation. `cargo test --lib --features game-onnx --locked` passes (600 tests). Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged. UI appearance was not checked visually in this environment.

### Added: UST note envelope

- UST import reads each note's `Envelope` line in both the UTF/standard `%` form (`p1,p2,p3,v1,v2,v3,v4,%,p4,p5,v5`, with the short p5/v5-omitted forms) and the legacy space-separated ten-number form. Invalid or incomplete envelopes use the UTAU default (`0,5,35,0,100,100,0,%,0`; `v5` defaults to 100) and never break import.
- Export keeps the original `Envelope` line exactly when the envelope is untouched and writes edited values in the original style (legacy spaces or `%` form).
- The envelope shapes note audio through timing points `p1..p5` and levels `v1..v5`; `v5=0` silences the note, and the envelope combines multiplicatively with volume and velocity without overriding them. Envelope values are in the per-note render cache key, so only the changed note re-renders.
- The note panel has a new "Envelope" section with editable p1..p5 and v1..v5 fields, `*` for mixed multi-selection values, a reset button returning to the UTAU default and a small curve preview. Turkish and English labels are included.
- Tests cover `%` and legacy parsing, invalid/missing defaults, verbatim and style-preserving export roundtrips, `v5=0` silence, envelope+velocity composition, editor clamping/reset and cache key invalidation. `cargo test --lib --features game-onnx --locked` passes (594 tests). Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged. UI appearance was not checked visually in this environment.

### Added: UST per-note volume, pan, velocity and modulation

- UST import reads `Volume` (or `Intensity`), `Pan`, `Velocity` and `Modulation`/`Moduration` for each note. `0` stays `0` (shown as `%0`), and missing fields use defaults: volume 100, pan 0, velocity 100, modulation 100.
- The note panel has a new "UTAU Note Properties" section with editable Volume (%), Pan, Velocity and Modulation rows. Volume scales the rendered note audio. Pan places the note left or right in stereo; pan 0 keeps the existing mono output.
- Velocity now shapes sound: it slightly scales the note level and changes consonant/start emphasis (100 neutral, 200 stronger, 0 softer; values clamp to 0-200 without distortion). Modulation multiplies the note pitch curve/tuner vibration amount (0 turns vibration off, 100 keeps current behavior, 200 doubles it; values clamp to 0-200) and does not change the vibrato setting. Both values are in the UTAU note render cache key, so editing one value re-renders only that note.
- UST export writes the four values back. Import then export keeps the values the same, including zero values. Unreadable lines and unknown UTAU fields (`Envelope`, `VBR`, `StartPoint`, `Label`, pitch lines and so on) are kept, and imported `PreUtterance`, `VoiceOverlap`, prefix and suffix values win over bank defaults.
- Tests cover parsing, zero values, missing-field defaults, import/export roundtrip, extra-field preservation, volume scaling, stereo pan, velocity endpoints and clipping, modulation multiplier and zero vibration, and cache keys. Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged. UI appearance was not checked visually in this environment.

### Added: Install UTAU banks from ZIP archives

- Settings > Sound Banks now has an "Install bank from ZIP..." button. The ZIP is scanned for the top-most folder with `oto.ini` and that folder is extracted into the UTAU install folder (configurable in Settings; the UTAU scan folder is used when unset). The bank is added to the list right away with its type (CV/VCV/CVVC) and alias count.
- A folder with the same name asks you to overwrite it, rename the new folder, or cancel. Shift-JIS folder and file names in classic UTAU ZIPs are kept intact. `.rar` and `.uar` show a Turkish/English "not supported, use zip" warning.
- Unsafe ZIP paths (absolute paths, drive paths, `..`) are rejected, total uncompressed size is limited, and a cancelled or failed install removes the partial staging folder.
- Tests cover ZIP recognition, duplicate folder decisions, path safety, the size limit, Shift-JIS names and cancel cleanup. Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged.

### Fixed: Window dragging and resizing use a lightweight skeleton frame

- Window dragging and resizing now draw a cheap skeleton frame that skips the piano roll, waveforms, analysis layers, text shaping and full layout until the gesture ends, then the content is redrawn once. Interactive redraws follow the monitor refresh rate (for example 200 Hz) instead of fixed 30/60 Hz timers, and playback resumes cleanly after the gesture.

### Fixed: Offline STD renderer handles stream progress events

- The offline `rynthvx-std` renderer now handles stream progress events from the standard engine, so release builds of all binaries compile and run.

## Türkçe

### Eklenen: UTAU .uar proje arşivlerini açma

- `.uar` dosyaları Dosya > Aç ve sürükle-bırak tarafından kabul edilir. Arşivdeki ilk `.ust` (birden fazlaysa büyük/küçük harf duyarsız isim sırasına göre ilki) tüm mevcut UST alanlarıyla içe aktarılır: bayraklar, zarf, ses seviyesi, pan, velocity ve modulation.
- Arşivdeki `wav/` klasörü özel bir geçici çalışma klasörüne çıkarılır. UST ses yolları bu klasöre göre yalnızca oturumluk meta veride çözülür; kaydetme veya dışa aktarma sırasında geçici meta veri silinir, böylece geçici yollar kaydedilen RVP'de ya da dışa aktarılan UST'de görünmez.
- Kısa Türkçe/İngilizce durum notu projenin `.uar` arşivinden açıldığını söyler. Aynı zip güvenlik kuralları uygulanır: mutlak yollar, sürücü harfli yollar ve `..` girişleri reddedilir, toplam açılmış boyut 4 GiB ile sınırlanır ve Shift-JIS adlar çözülür. `.rar` ve bozuk ZIP dosyaları net hata verir; içinde `.ust` olmayan arşiv "bu arşivde UST yok" der ve yarım kalan klasör bırakmaz.
- Ayarlar > Ses Bankaları altında `.uar` kurulumu mevcut "desteklenmiyor, zip kullan" uyarısını göstermeye devam eder. Testler tanıma, `wav/` çıkarma ve yol çözme, korunan UST alanları, kaydetme/dışa aktarma yol temizliği, birden fazla UST seçimi, güvensiz yollar, boyut sınırı, UST'siz arşiv temizliği, Shift-JIS adlar ve `.rar`/bozuk ZIP hatalarını kapsar.
- Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi. Arayüz görünümü bu ortamda görsel olarak kontrol edilmedi.

### Eklenen: UST nota bayrakları

- UST içe aktarımı her notanın `Flags` metnini özgün sırayla okur ve bilinmeyen harfleri korur. Örneğin `gB10Y0H40hX99F4L-2` yazıldığı gibi kalır; bilinmeyen harfler silinmez.
- Nota panelinde bir "Bayraklar" metin satırı var. Tanınan bayraklar (`g`, `B`, `Y`, `H`, `h`, `F`, `L`, `b`, `t`) için kısa Türkçe/İngilizce ipuçları gösterilir, tanınmayan harfler "Tanınmıyor / Not recognized" olarak işaretlenir.
- Tanınan bayraklar UTAU render'ını kırpılmış değerlerle etkiler: `F` yarım ton perde kaydırma (-24..24), `L` yüzde uzunluk ölçeği (0.25x-2x), `g` yaklaşık cinsiyet/formant kaydırması (-100..100), `B` yaklaşık perde eğrisi eğimi ve başlangıç vurgusu, `Y` kuyruk eğrisi (-100..100), `H` başlangıç eğrisi, `h` kuyruk sessizliği, `b` nefes/pürüz (0..100), `t` kuyruk geçişi (0..250 ms). Desteklenmeyen bayraklar yalnızca kayıtlı metinde kalır ve sesi değiştirmez.
- UST dışa aktarımı bayrak metnini birebir geri yazar. Notada bayrak yoksa proje geneli `[#SETTING] Flags` değeri kullanılır, notanın kendi bayrakları bu ayarı geçersiz kılar. Geçerli bayraklar nota başına render önbellek anahtarına dahildir; bir notanın bayrağı değişince yalnızca o nota yeniden sentezlenir.
- Testler sıralı ayrıştırma ve bilinmeyen harf korumayı, `F` ve `L` etkisini, kırpmayı, proje yedeği/geçersiz kılmayı, dışa aktarım gidiş-dönüşünü ve nota başına önbellek geçersizleşmesini kapsar. `cargo test --lib --features game-onnx --locked` geçiyor (600 test). Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi. Arayüz görünümü bu ortamda görsel olarak kontrol edilmedi.

### Eklenen: UST nota zarfı

- UST içe aktarımı her notanın `Envelope` satırını hem UTF/standart `%` biçiminde (`p1,p2,p3,v1,v2,v3,v4,%,p4,p5,v5`, p5/v5 kısaltılmış biçimler dahil) hem de eski boşlukla ayrılmış on sayılık biçimde okuyor. Geçersiz veya eksik zarflar UTAU varsayılanına düşüyor (`0,5,35,0,100,100,0,%,0`; `v5` varsayılanı 100) ve içe aktarımı bozmuyor.
- Dışa aktarım, zarfa dokunulmadıysa özgün `Envelope` satırını birebir koruyor; düzenlenen değerleri özgün biçimde (eski boşluklu ya da `%` biçimi) yazıyor.
- Zarf sese `p1..p5` zaman noktaları ve `v1..v5` seviyeleriyle uygulanıyor; `v5=0` notayı sessizleştiriyor ve zarf ses düzeyi ile velocity üzerine yazmadan çarpımsal birleşiyor. Zarf değerleri nota başına render önbellek anahtarına dahil; yalnızca değişen nota yeniden sentezleniyor.
- Nota panelinde düzenlenebilir p1..p5 ve v1..v5 alanları, çoklu seçimde farklı değerler için `*`, UTAU varsayılanına dönen sıfırlama düğmesi ve küçük bir eğri önizlemesi olan yeni "Zarf" bölümü var. Türkçe ve İngilizce etiketler eklendi.
- Testler `%` ve eski biçim ayrıştırmayı, geçersiz/eksik varsayılanını, birebir ve biçim koruyan dışa aktarım gidiş-dönüşünü, `v5=0` sessizliğini, zarf+velocity birleşimini, düzenleyici kırpma/sıfırlamayı ve önbellek anahtarı geçersizleşmesini kapsıyor. `cargo test --lib --features game-onnx --locked` geçiyor (594 test). Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi. Arayüz görünümü bu ortamda görsel olarak kontrol edilmedi.

### Eklenen: UST nota başına ses seviyesi, pan, velocity ve modulation

- UST içe aktarımı her nota için `Volume` (veya `Intensity`), `Pan`, `Velocity` ve `Modulation`/`Moduration` okur. `0` değeri `0` olarak korunur (`%0` gösterilir); eksik alanlarda varsayılan kullanılır: ses seviyesi 100, pan 0, velocity 100, modulation 100.
- Nota panelinde düzenlenebilir Ses düzeyi (%), Pan, Hız (Velocity) ve Modülasyon satırlarıyla yeni "UTAU Nota Özellikleri" bölümü var. Ses seviyesi render edilen nota sesini ölçekler. Pan notayı stereo alanda sola veya sağa yerleştirir; pan 0 mevcut mono çıktıyı korur.
- Velocity artık sese uygulanıyor: nota ses seviyesini hafifçe ölçekler ve konsonant/başlangıç vurgusunu değiştirir (100 nötr, 200 daha vurgulu, 0 daha yumuşak; değerler bozulma olmadan 0-200 aralığına kırpılır). Modulation nota perde eğrisi/tuner titreşim miktarını çarpan olarak ölçekler (0 titreşimi kapatır, 100 mevcut davranışı korur, 200 iki katına çıkarır; değerler 0-200 aralığına kırpılır) ve vibrato ayarını değiştirmez. İki değer de UTAU nota render önbelleği anahtarındadır; bir değer düzenlenince yalnızca o nota yeniden sentezlenir.
- UST dışa aktarımı bu dört değeri geri yazar. İçe alıp dışa verme sıfır değerler dahil değerleri aynı korur. Okunamayan satırlar ve bilinmeyen UTAU alanları (`Envelope`, `VBR`, `StartPoint`, `Label`, perde satırları vb.) korunur; içe aktarılan `PreUtterance`, `VoiceOverlap`, prefix ve suffix değerleri banka varsayılanlarına göre öncelik alır.
- Testler ayrıştırmayı, sıfır değerleri, eksik alan varsayılanlarını, içe/dışa aktarım gidiş-dönüşünü, ek alan korumayı, ses seviyesi ölçeklemeyi, stereo panı, velocity uçlarını ve kırpmayı, modulation çarpanını ve sıfırda titreşimin kapanmasını ve önbellek anahtarlarını kapsar. Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi. Arayüz görünümü bu ortamda görsel olarak kontrol edilmedi.

### Eklenen: ZIP arşivlerinden UTAU bankası kurulumu

- Ayarlar > Ses Bankaları bölümüne "Zip'ten banka kur..." düğmesi eklendi. Zip içinde `oto.ini` bulunan en üstteki klasör bulunur ve o klasör UTAU kurulum klasörüne çıkarılır (Ayarlar'da seçilebilir; seçilmemişse UTAU tarama klasörü kullanılır). Banka türü (CV/VCV/CVVC) ve alias sayısıyla birlikte hemen listeye eklenir.
- Aynı ada sahip klasör varsa üzerine yazma, yeni klasörü yeniden adlandırma ya da iptal etme sorulur. Klasik UTAU zip dosyalarındaki Shift-JIS klasör ve dosya adları korunur. `.rar` ve `.uar` için Türkçe/İngilizce "desteklenmiyor, zip kullan" uyarısı gösterilir.
- Güvensiz zip yolları (mutlak yollar, sürücü yolları, `..`) reddedilir, toplam açılmış boyut sınırı uygulanır; iptal veya hata durumunda yarım kalan geçici klasör silinir.
- Testler zip tanıma, yinelenen klasör kararları, yol güvenliği, boyut sınırı, Shift-JIS adlar ve iptal temizliğini kapsar. Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi.

### Düzeltme: Pencere sürükleme ve boyutlandırma hafif iskelet karesi kullanıyor

- Pencere sürükleme ve boyutlandırma artık ucuz bir iskelet karesi çiziyor; hareket sırasında piano roll, dalga formları, ölçüm katmanları, metin şekillendirme ve tam yerleşim atlanıyor, hareket bitince içerik bir kez yeniden çiziliyor. Etkileşimli yeniden çizimler sabit 30/60 Hz zamanlayıcılar yerine monitörün yenileme hızını (örneğin 200 Hz) izliyor ve hareket sonrası oynatma düzgün devam ediyor.

### Düzeltme: Çevrimdışı STD renderer akış ilerleme olaylarını işliyor

- Çevrimdışı `rynthvx-std` aracı standart motordan gelen akış ilerleme olaylarını artık işliyor; böylece tüm ikili dosyaların sürüm derlemeleri derlenip çalışıyor.

---
© 2027-2028 QuityRolled
