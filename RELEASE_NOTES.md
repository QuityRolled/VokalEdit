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

### Fixed: GAME GPU extraction no longer fails with DirectML out-of-memory on Large models

- Root cause: ONNX Runtime's DirectML graph fusion compiles the encoder graph into one fused DirectML graph before the first MatMul runs. On an 8 GB Polaris card such as the Radeon RX 580, the fused graph's workspace allocation can exceed the available GPU memory and returns HRESULT `0x8007000E` (`E_OUTOFMEMORY`) on `/encoder/layers.0/attn/attn/MatMul`. The 345 MB Large model weights fit; the fused DirectML workspace is what fails. The old runtime path had no recovery after a session was loaded, so one GPU OOM ended the extraction immediately.
- DirectML graph fusion is now disabled for every GAME DirectML session with `ep.dml.disable_graph_fusion=1`, set before the DirectML execution provider is registered. Memory pattern stays off and execution stays sequential as DirectML requires. This is the known workaround for fused-graph `8007000E` errors.
- Runtime recovery is bounded and never loops. If DirectML still returns `8007000E`, `E_OUTOFMEMORY`, "Not enough memory resources", or another out-of-memory text:
  1. GAME retries once on the GPU with low-memory settings: graph fusion off, `ep.dml.disable_memory_arena=1`, `session.disable_prepacking=1`, and the CPU fallback EP arena disabled. Memory pattern remains off and execution remains sequential.
  2. If the low-memory GPU retry still runs out of memory and the CPU supports AVX2, FMA and BMI2, GAME retries once on the CPU and shows the short notice "GPU ran out of memory, so GAME switched to the CPU for this run."
  3. If the CPU cannot run GAME (for example Ivy Bridge i5-3470), GAME stops with a clear message instead of the raw ONNX Runtime exception: "GPU ran out of memory (0x8007000E) · Large model; try the Medium model or Compute = CPU", followed by the SynthV audio2score guidance on CPUs without AVX2. Medium and Small models get their own smaller-model suggestion, and a Small-model OOM suggests closing other GPU apps.
  - DirectML session load failures now also try the low-memory GPU profile once before falling back to an AVX2 CPU or returning the clear OOM message.
- The model selector shows a short warning when the Large model is selected with DirectML GPU compute: "On 8 GB GPUs the Large model may run out of memory; choose Medium if GPU extraction fails." GPU + Large can still be selected; the warning only points to the fallback path. The warning and the new runtime fallback notice are translated in `assets/locales/tr-tr.txt`.
- Memory planning estimate: a pure helper estimates GPU peak memory from the model archive size for fused and unfused graphs, and unit tests cover the Small < Medium < Large ordering, the 8 GB budget crossing for the fused Large graph, and the unfused estimates. This is a conservative planning heuristic, not a measured GPU profile.
- Tests: OOM error classification (`0x8007000E`, `E_OUTOFMEMORY`, "Not enough memory resources..."), one-retry fallback decisions for AVX2 and non-AVX2 CPUs, clear message text, DirectML session config entries for standard and low-memory profiles, and the model-size memory estimate. `cargo test --offline --lib --features game-onnx` passes (397 tests); `cargo test --offline --lib` passes (390 tests). Existing Small/Medium GPU selection, CPU selection, SynthV fallback, engine comparison, synthesis/vocoder queue and Turkish phoneme paths were not changed.
- Limitation: the real Radeon RX 580, Windows DirectML runtime and GAME model files are not available in this headless build environment, so actual Large, Medium and Small GPU runs could not be executed here. The session option values are verified by unit tests against the ONNX Runtime 1.24.4 DirectML config keys.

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

### Düzeltme: GAME GPU çıkarımı Büyük modelde DirectML bellek hatasıyla artık düşmüyor

- Kök neden: ONNX Runtime'ın DirectML graph fusion özelliği, ilk MatMul çalışmadan önce encoder grafiğini tek bir birleşik DirectML grafiğine derliyor. Radeon RX 580 gibi 8 GB Polaris kartlarda birleşik grafiğin çalışma alanı ayırması kullanılabilir GPU belleğini aşabiliyor ve `/encoder/layers.0/attn/attn/MatMul` düğümünde `0x8007000E` (`E_OUTOFMEMORY`) döndürüyor. 345 MB'lık Büyük model ağırlıkları sığıyor; sığmayan şey birleşik DirectML çalışma alanı. Eski çalışma anı yolunda oturum yüklendikten sonra düşüş yoktu; tek bir GPU OOM çıkarımı hemen bitiriyordu.
- GAME DirectML oturumlarında `ep.dml.disable_graph_fusion=1` artık her zaman açık ve DirectML sağlayıcısı kaydedilmeden önce ayarlanıyor. Bellek deseni kapalı, çalıştırma sıralı kalıyor (DirectML'in istediği gibi). Bu, birleşik grafiklerdeki `8007000E` hatasının bilinen çözümü.
- Çalışma anı kurtarma sınırlı ve döngüsüz. DirectML yine `8007000E`, `E_OUTOFMEMORY`, "Not enough memory resources" veya benzeri bir bellek yetersizliği metni döndürürse:
  1. GAME GPU'da bir kez daha düşük bellek ayarlarıyla dener: graph fusion kapalı, `ep.dml.disable_memory_arena=1`, `session.disable_prepacking=1` ve CPU yedek sağlayıcısının arena'sı kapalı. Bellek deseni kapalı, çalıştırma sıralı kalır.
  2. Düşük bellekli GPU tekrarı da OOM verirse ve CPU AVX2, FMA, BMI2 destekliyorsa GAME CPU'da bir kez daha dener ve kısa bilgiyi gösterir: "GPU belleği yetmedi; GAME bu çalıştırmada CPU'ya geçti."
  3. CPU GAME çalıştıramıyorsa (örneğin Ivy Bridge i5-3470), ham ONNX Runtime istisnası yerine net mesajla durur: "GPU belleği yetmedi (0x8007000E) · Büyük model; Orta modeli dene veya Compute = CPU"; AVX2 olmayan CPU'larda ardından SynthV audio2score yönlendirmesi gelir. Orta ve Küçük modeller için daha küçük model önerisi, Küçük modelde OOM için diğer GPU uygulamalarını kapatma önerisi vardır.
  - DirectML oturum yükleme hataları da artık AVX2 CPU'ya düşmeden veya net OOM mesajı dönmeden önce düşük bellekli GPU profilini bir kez dener.
- Model seçici, DirectML GPU ile Büyük model seçilince kısa bir uyarı gösterir: "8 GB ekran kartlarında Büyük modelde bellek yetmeyebilir; GPU'da hata olursa Orta modeli seç." GPU + Büyük seçili kalabilir; uyarı yalnızca yedek yolu gösterir. Uyarı ve yeni çalışma anı bilgisi `assets/locales/tr-tr.txt` içinde çevrildi.
- Bellek planlama tahmini: saf bir yardımcı, birleşik ve birleşiksiz grafikler için model arşiv boyutundan GPU tepe bellek tahmini yapar; birim testleri Küçük < Orta < Büyük sıralamasını, birleşik Büyük grafiğin 8 GB bütçesini aşmasını ve birleşiksiz tahminleri kapsar. Bu ölçülmüş bir GPU profili değil, temkinli bir planlama kestirmesidir.
- Testler: OOM hata sınıflandırma (`0x8007000E`, `E_OUTOFMEMORY`, "Not enough memory resources..."), AVX2'li ve AVX2'siz CPU'lar için tekrar/düşüş kararları, net mesaj metni, standart ve düşük bellek profillerinin DirectML oturum ayar satırları ve model boyuna göre bellek tahmini. `cargo test --offline --lib --features game-onnx` geçer (397 test); `cargo test --offline --lib` geçer (390 test). Mevcut Küçük/Orta GPU seçimi, CPU seçimi, SynthV düşüşü, motor karşılaştırması, sentez/vocoder kuyruğu ve Türkçe fonem yolları değiştirilmedi.
- Sınırlama: Gerçek Radeon RX 580, Windows DirectML çalışma zamanı ve GAME model dosyaları bu başsız derleme ortamında yok; bu yüzden Büyük, Orta ve Küçük modellerin gerçek GPU çalıştırmaları burada yapılamadı. Oturum ayar değerleri ONNX Runtime 1.24.4 DirectML ayar anahtarlarına karşı birim testleriyle doğrulandı.

---
© 2027-2028 QuityRolled
