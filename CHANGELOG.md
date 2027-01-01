# Değişiklik Kaydı

© 2027-2028 QuityRolled

Bu dosya VokalEdit sürümlerindeki değişiklikleri listeler. Biçim [Keep a Changelog](https://keepachangelog.com/tr/1.1.0/) temel alır.
Sürüm numaraları Build çalıştırma numarasına göre ilerler. Bu yüzden bazı numaralar atlanır; o çalıştırmalarda release yayınlanmadı.

## [Unreleased]

## [v0.2.14] - 2027-01-01

Release: [v0.2.14](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.14)

### English

#### Added

- UTAU `.uar` project archives can now be opened from File > Open and by drag-and-drop. A `.uar` is a ZIP archive: the first `.ust` inside (sorted case-insensitively when there are several) is imported with all existing UST fields (flags, envelope, volume, pan, velocity, modulation), and the archive's `wav/` folder is extracted into a private temporary working folder. Paths written in the UST are resolved against that folder in session-only metadata, and saving or exporting strips the temporary metadata so temp paths are never written into an RVP or exported UST. A short Turkish/English status note says the project was opened from a `.uar` archive. The same ZIP safety rules apply: absolute paths, drive-letter paths and `..` entries are rejected, total uncompressed size is limited to 4 GiB, entry limits apply, and Shift-JIS names are decoded. `.rar` archives and damaged ZIPs show clear bilingual errors; a `.uar` without any `.ust` reports "no UST in this archive" and leaves no partial temporary folder. Installing a bank from a `.uar` under Settings > Sound Banks still shows the existing "not supported, use zip" warning. Tests cover `.uar` recognition, `wav/` extraction and UST path resolution, preserved UST fields, save/export path hygiene, multiple UST selection, unsafe paths, the size limit, missing UST cleanup, Shift-JIS names and `.rar`/broken ZIP errors. Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged.
- UST note flags are now a full per-note feature. Import reads `Flags` in its original order and keeps unknown letters (for example `gB10Y0H40hX99F4L-2` stays intact). The note panel has a "Flags" text row, shows short Turkish/English hints for recognized flags (`g`, `B`, `Y`, `H`, `h`, `F`, `L`, `b`, `t`) and marks unrecognized letters as "Not recognized". Recognized flags affect the UTAU render with clamped values: `F` pitch shift in semitones (-24..24), `L` length scale in percent (0.25x-2x), `g` approximate gender/formant shift (-100..100), `B` approximate pitch-curve slope and attack emphasis, `Y` tail curve (-100..100), `H` start curve, `h` tail silence, `b` breath/noise (0..100) and `t` tail transition (0..250 ms); unsupported flags never change the audio. UST export writes the flags string back unchanged. A project-level `[#SETTING] Flags` value is used when a note has no flags, and a note's own flags override it. Effective flags are part of the per-note render cache key, so changing flags re-renders only that note. Tests cover ordered parsing and unknown preservation, `F` and `L` effects, clamping, project fallback/override, export roundtrip and per-note cache invalidation (`cargo test --lib --features game-onnx --locked`: 600 passed). Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged.
- UST imports now read the per-note `Envelope` line: UTF/standard values separated by `%` (`p1..p5` times in ms and `v1..v5` levels in percent, including short forms) and legacy space-separated ten-number envelopes. Invalid or incomplete envelopes fall back to the UTAU default (`0,5,35,0,100,100,0,%,0` with `v5` defaulting to 100), and import never fails because of a bad envelope. UST export preserves the original `Envelope` line verbatim when the envelope was not edited, and writes edits in the original style (space-separated legacy form or `%` form). The envelope shapes note audio: timing points use `p1..p5` (pre-gap, body, tail) and levels use `v1..v5`; `v5=0` silences the note, and the envelope multiplies with volume and velocity without overriding them. The note panel has a new "Envelope" section with editable `p1..p5`/`v1..v5` values, `*` for mixed selections, a reset button returning the UTAU default and a small curve preview; labels are translated in Turkish and English. Envelope values are part of the UTAU note render cache key, so editing an envelope re-renders only that note. Tests cover `%` and legacy space parsing, invalid/missing defaults, verbatim and style-preserving export roundtrips, `v5=0` silence, envelope+velocity composition, editor clamping/reset and per-note cache invalidation. Existing tests pass (`cargo test --lib --features game-onnx --locked`: 594 passed). Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged.
- UST imports now read per-note volume (`Volume`/`Intensity` in percent), pan (`Pan`), `Velocity` and `Modulation`/`Moduration` from note sections. A value of `0` is kept as `%0`, and missing fields use defaults (volume 100, pan 0, velocity 100, modulation 100). The values appear and can be edited in the new "UTAU Note Properties" section of the note panel. Volume scales note audio and pan places notes in the stereo field (center keeps the existing mono output). Velocity now also shapes sound: it slightly scales the note level and changes the consonant/start emphasis (100 neutral, 200 stronger, 0 softer; values clamp to 0-200, with no clipping). Modulation multiplies the note pitch curve/tuner vibration amount (0 turns vibration off, 100 keeps the current behavior, 200 doubles it; values clamp to 0-200) and stays independent from the vibrato setting. Both values are part of the UTAU note render cache key, so changing either value re-renders only that note. UST export writes these values back so import/export roundtrips keep them exactly. Unknown note fields and unreadable lines (for example `Envelope`, `VBR`, `StartPoint`, `Label`, `PitchBend`, and raw Mode2 pitch lines while the pitch curve is unchanged) are preserved, and imported `PreUtterance`/`VoiceOverlap`/prefix/suffix values now take priority over bank defaults on export. Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged.
- Added "Install bank from ZIP..." under Settings > Sound Banks. The selected `.zip` is inspected for `oto.ini`, the top-most bank folder is extracted into the chosen target folder (the target defaults to the configured UTAU install folder, or the UTAU scan folder when none is set), and the installed bank is added to the list with its type (CV/VCV/CVVC) and alias count right away. When a folder with the same name exists, a prompt lets you overwrite, rename the new folder, or cancel the install. Shift-JIS folder and file names in classic UTAU ZIPs are decoded without corruption. `.rar` and `.uar` archives show a Turkish/English "not supported, use zip" warning. Absolute paths, drive paths and `..` entries in the ZIP are rejected, a total uncompressed size limit is enforced, and the install runs on a cancellable background thread with progress; cancelling or failing removes the partial staging folder and leaves an existing folder untouched. Brand, installer, update window, chorus, SV1/SV2/Flat paths and Android are unchanged.
- UTAU notes now render in parallel through the existing note-group thread pool; results are merged in plan order and flat notes reuse a per-note PCM cache keyed by bank file fingerprint, alias, raw flags, quality and offset/cutoff, so editing one note only re-renders the changed notes. Changing oto.ini, flags or quality invalidates the cache. UTAU renders report note progress and can be cancelled without playing partial audio, and bank samples are decoded to 32-bit float once per bank.
- Added UTAU bank scanning and a persistent bank library under Settings > Sound Banks. "Scan UTAU folder" walks the selected folder and its subfolders on a cancellable background thread with progress, lists every folder that contains `oto.ini` with its name, type (CV/VCV/CVVC), `.wav` count, alias count, detected languages and folder path, skips broken or empty `oto.ini` files and reports them as skipped. Found banks are saved with their paths and stay in the list after restart without rescanning; "Rescan" refreshes them and "Remove from list" drops an entry. Duplicate folder paths are ignored. The last selected UTAU bank is remembered and selected again in the Voice Library when a project opens; projects store their UTAU bank path and show a bilingual Turkish/English warning with a "Select another UTAU bank..." suggestion when that path is invalid. Existing SV1/SV2/Flat paths, installer, updater, chorus and Android are unchanged.
- AI tuning data from Extract Notes (the pitch deviation curve and per-note detune/timing offsets) now also drives UTAU notes. UTAU pitch priority is: user pitch curve (UST pitch bend or hand-drawn pitch) > AI tuner data > flat note. Undo removes the extracted tuning and Reset Pitch / Reset Detuned Notes clear it back to the flat note without writing tuner data into the user curve. The tuner curve is kept as the applied `pitchDelta` curve in the project, so it survives save and open; SV1, SV2 and Flat paths are unchanged.
- Settings now include a UTAU resampler quality option under Synthesis: `Fast` uses linear interpolation and `High quality` uses Lanczos windowed-sinc resampling. The default is `High quality`, the choice is saved between launches, and changing it while a project is open invalidates the in-memory and disk render caches for UTAU voices. SV1, SV2 and Flat renders are unchanged.
- Projects can now be saved or exported as OpenUtau `.ustx` files. The Save As dialog lists `OpenUtau (*.ustx)`, and the Vocal Project export writes the current USTX schema (`ustx_version: 0.10`) with tempo, time signature, track names, notes, pitch curve points (if present) and UTAU flags stored as OpenUtau expressions. Empty projects produce a valid file, and empty optional fields are omitted.
- UTAU rendering now uses a Lanczos windowed-sinc resampler with anti-alias filtering instead of linear interpolation. Note flags from UST `Flags` fields are read, kept in their original order (including unknown letters) and applied to the render with clamping; see the UST note flags entry above for the current flag meanings. Flags do not change oto.ini cuts or alias scoring.
- UST imports now read pitch bend data (`PBS`, `PBW`, `PBY`, `PBM` and Mode1 `PitchBend`/`PBStart`) and keep it as project pitch curves. The UTAU renderer follows those curves for sample pitch, and `oto.ini` preutterance and overlap values shape the playback start and crossfade fade-in. Banks without pitch bend data render flat as before.
- UTAU banks now read `presamp.ini`, `wordlist.txt` and `prefix.map` (UTF-8 and Shift-JIS/CP932). Lyric aliases resolve through presamp/wordlist mappings and pitch-based prefix/suffix entries, so multi-sample banks pick the right layer. Missing mappings fall back to the plain oto.ini alias.
- Added project UST export under Export > UST with UTF-8 (default) and Shift-JIS (classic UTAU) encoding choices. The `.ust` writer includes tempo changes, project/song title fields, note rows (`Length`, `Lyric`, `NoteNum`, `PreUtterance`, `VoiceOverlap`, `Flags`), per-note flags and Mode2 pitch bend rows (`PBS`/`PBW`/`PBY`/`PBM`) from user pitch curves. When a UTAU bank is loaded, oto.ini preutterance/overlap and prefix/suffix affixes are written to the note fields. Re-importing the exported file keeps tempo, notes and pitch curves, including Shift-JIS files.
- Added an UTAU Bank Info panel (bank name, folder, `.wav` count, oto.ini alias count, presence of `presamp.ini`/`wordlist.txt`/`prefix.map`, single/multi sample type and supported languages) and a read-only UTAU Render Diagnosis panel for the selected note (lyric → alias → sample file, applied flags, resampler quality, and warnings for missing alias, missing file, invalid/silent sample, or offset+cutoff selecting no audio). Existing silent-note warnings such as `Vocoder LF source inputs ...` show a short explanation in the project language. Diagnosis data does not change render behavior.
- Added an in-app oto.ini editor next to UTAU Bank Info. It shows alias, file name, offset, consonant (fixed), cutoff, preutterance and overlap rows in an editable table with search, sorting by alias or file name, row add/delete, undo/redo and row-level validation (invalid numbers, empty ranges, duplicate aliases, missing .wav files). Saving requires a confirmation checkbox, writes a copy of the original to `oto.ini.bak`, keeps the original encoding (UTF-8, UTF-8 BOM or Shift-JIS), reloads the voice and invalidates the cached standard renderer so the renderer reads the saved file.
- Added VCV and CVVC alias mapping for UTAU banks. The bank type (`CV`, `VCV` or `CVVC`) is detected from the majority of oto.ini aliases and shown in UTAU Bank Info. VCV banks use the previous note's last vowel (or `-` at the start and `N`/`n` after ん), fall back to the CV alias when no VCV alias exists; CVVC banks use the previous note's last consonant plus the current vowel/mora transition alias and apply the offset/cutoff of a matching note-end VC alias. The render diagnosis panel shows which mapping was used (for example `VCV: a か → a.wav` or `CV fallback`). CV banks and Turkish/English lyrics keep the existing behavior.

#### Fixed

- Window dragging and resizing now use a cheap skeleton frame that skips the piano roll, waveforms, analysis layers, text shaping and full layout until the gesture ends, then redraws the content once. Interactive redraws follow the monitor refresh rate (for example 200 Hz) instead of fixed 30/60 Hz timers; playback resumes cleanly after the gesture.
- The offline `rynthvx-std` renderer now handles standard engine stream progress events, so release builds of all binaries compile.

### Türkçe

#### Eklenen

- UTAU `.uar` proje arşivleri artık Dosya > Aç ve sürükle-bırak ile açılabiliyor. `.uar` bir zip arşividir: içindeki ilk `.ust` (birden fazlaysa büyük/küçük harf duyarsız isim sırasına göre ilki) tüm mevcut UST alanlarıyla (bayraklar, zarf, ses seviyesi, pan, velocity, modulation) içe aktarılır ve arşivdeki `wav/` klasörü özel bir geçici çalışma klasörüne çıkarılır. UST içinde yazılan yollar bu klasöre göre yalnızca oturumluk meta veride çözülür; kaydetme veya dışa aktarma sırasında geçici meta veri silinir, böylece geçici yollar RVP dosyasına ya da dışa aktarılan UST'ye hiç yazılmaz. Kısa Türkçe/İngilizce durum notu projenin `.uar` arşivinden açıldığını bildirir. Aynı zip güvenlik kuralları uygulanır: mutlak yollar, sürücü harfli yollar ve `..` girişleri reddedilir, toplam açılmış boyut 4 GiB ile sınırlanır, giriş sayısı sınırı uygulanır ve Shift-JIS adlar çözülür. `.rar` arşivleri ve bozuk ZIP dosyaları net Türkçe/İngilizce hata verir; içinde `.ust` olmayan `.uar` için "bu arşivde UST yok" denir ve yarım kalan geçici klasör bırakılmaz. Ayarlar > Ses Bankaları altında `.uar` kurulumu mevcut "desteklenmiyor, zip kullan" uyarısını göstermeye devam eder. Testler `.uar` tanımayı, `wav/` çıkarma ve UST yol çözümünü, korunan UST alanlarını, kaydetme/dışa aktarmada yol temizliğini, birden fazla UST seçimini, güvensiz yolları, boyut sınırını, UST'siz arşiv temizliğini, Shift-JIS adları ve `.rar`/bozuk ZIP hatalarını kapsar. Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi.
- UST nota bayrakları artık tam bir nota özelliği. İçe aktarım `Flags` alanını özgün sırasıyla okur ve bilinmeyen harfleri korur (örneğin `gB10Y0H40hX99F4L-2` olduğu gibi kalır). Nota panelinde bir "Bayraklar" metin satırı var; tanınan bayraklar (`g`, `B`, `Y`, `H`, `h`, `F`, `L`, `b`, `t`) için kısa Türkçe/İngilizce ipuçları gösterilir ve tanınmayan harfler "Tanınmıyor" olarak işaretlenir. Tanınan bayraklar UTAU render'ını kırpılmış değerlerle etkiler: `F` yarım ton perde kaydırma (-24..24), `L` yüzde uzunluk ölçeği (0.25x-2x), `g` yaklaşık cinsiyet/formant kaydırması (-100..100), `B` yaklaşık perde eğrisi eğimi ve başlangıç vurgusu, `Y` kuyruk eğrisi (-100..100), `H` başlangıç eğrisi, `h` kuyruk sessizliği, `b` nefes/pürüz (0..100) ve `t` kuyruk geçişi (0..250 ms); desteklenmeyen bayraklar sesi değiştirmez. UST dışa aktarımı bayrak metnini birebir geri yazar. Notada bayrak yoksa proje geneli `[#SETTING] Flags` değeri kullanılır, notanın kendi bayrakları bu ayarı geçersiz kılar. Geçerli bayraklar nota başına render önbellek anahtarına dahildir; bayrağı değişen yalnızca o nota yeniden sentezlenir. Testler sıralı ayrıştırma ve bilinmeyen korumayı, `F` ve `L` etkisini, kırpmayı, proje yedeği/geçersiz kılmayı, dışa aktarım gidiş-dönüşünü ve nota başına önbellek geçersizleşmesini kapsar (`cargo test --lib --features game-onnx --locked`: 600 geçti). Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi.
- UST içe aktarımı artık nota başına `Envelope` satırını okuyor: UTF/standart biçimde `%` ile ayrılmış değerler (`p1..p5` ms zamanları ve `v1..v5` yüzde seviyeleri, kısa biçimler dahil) ve eski boşlukla ayrılmış on sayılık zarflar. Geçersiz veya eksik zarflar UTAU varsayılanına düşüyor (`0,5,35,0,100,100,0,%,0`; `v5` varsayılanı 100), bozuk zarf içe aktarımı bozmuyor. UST dışa aktarımı zarf düzenlenmediyse özgün `Envelope` satırını birebir koruyor, düzenlendiyse değerleri özgün biçimde (boşluklu eski biçim veya `%` biçimi) yazıyor. Zarf sese uygulanıyor: zaman noktaları `p1..p5` (ön boşluk, gövde, kuyruk), seviyeler `v1..v5`; `v5=0` notayı sessizleştiriyor ve zarf ses düzeyi/hız ile çakışmadan çarpımsal birleşiyor. Nota panelinde düzenlenebilir `p1..p5`/`v1..v5` değerleri, çoklu seçimde farklı değerler için `*`, UTAU varsayılanına dönen sıfırlama düğmesi ve küçük bir eğri önizlemesi olan yeni "Zarf" bölümü var; etiketler Türkçe ve İngilizce. Zarf değerleri UTAU nota render önbellek anahtarına dahil; zarfı değişen yalnızca o nota yeniden sentezleniyor. Testler `%` ve eski boşluklu ayrıştırmayı, geçersiz/eksik varsayılanını, birebir ve biçim koruyan dışa aktarım gidiş-dönüşünü, `v5=0` sessizliğini, zarf+velocity birleşimini, düzenleyici kırpma/sıfırlamayı ve nota başına önbellek geçersizleşmesini kapsıyor. Mevcut testler geçiyor (`cargo test --lib --features game-onnx --locked`: 594 geçti). Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi.
- UST içe aktarımı artık nota bölümlerinden ses seviyesi (`Volume`/`Intensity`, yüzde), pan (`Pan`), `Velocity` ve `Modulation`/`Moduration` değerlerini okuyor. `0` değeri `%0` olarak korunuyor; eksik alanlar varsayılan kabul ediliyor (ses seviyesi 100, pan 0, velocity 100, modulation 100). Bu değerler nota panelindeki yeni "UTAU Nota Özellikleri" bölümünde görünüyor ve düzenlenebiliyor. Ses seviyesi nota sesini ölçekliyor, pan notayı stereo alanda sola/sağa yerleştiriyor (merkez mevcut mono çıktıyı koruyor). Velocity artık sese de uygulanıyor: nota ses seviyesini hafifçe ölçekliyor ve konsonant/başlangıç vurgusunu değiştiriyor (100 nötr, 200 daha vurgulu, 0 daha yumuşak; değerler 0-200 aralığına kırpılıyor, bozulma yok). Modulation nota perde eğrisi/tuner titreşim miktarını çarpan olarak ölçekliyor (0 titreşimi kapatıyor, 100 mevcut davranışı koruyor, 200 iki katına çıkarıyor; değerler 0-200 aralığına kırpılıyor) ve vibrato ayarından bağımsız kalıyor. İki değer de UTAU nota render önbelleği anahtarına dahil; bir değer değişince yalnızca o nota yeniden sentezleniyor. UST dışa aktarımı bu değerleri aynı biçimde geri yazıyor; içe alıp dışa verme değerleri birebir koruyor. Bilinmeyen nota alanları ve okunamayan satırlar (örneğin `Envelope`, `VBR`, `StartPoint`, `Label`, `PitchBend` ve perde eğrisi değişmediyse ham Mode2 perde satırları) korunuyor; içe aktarılan `PreUtterance`/`VoiceOverlap`/prefix/suffix değerleri dışa aktarımda banka varsayılanlarına göre öncelik alıyor. Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi.
- Ayarlar > Ses Bankaları bölümüne "Zip'ten banka kur..." düğmesi eklendi. Seçilen `.zip` içinde `oto.ini` aranır, en üstteki banka klasörü seçilen hedef klasöre çıkarılır (hedef varsayılan olarak Ayarlar'da seçilen UTAU kurulum klasörüdür; seçilmemişse UTAU tarama klasörü kullanılır) ve kurulan banka türü (CV/VCV/CVVC) ile alias sayısıyla birlikte hemen listeye eklenir. Aynı ada sahip klasör varsa üzerine yazma, yeni klasörü yeniden adlandırma ya da kurulumu iptal etme seçeneği sorulur. Klasik UTAU zip dosyalarındaki Shift-JIS klasör ve dosya adları bozulmadan çıkarılır. `.rar` ve `.uar` arşivleri için Türkçe/İngilizce "desteklenmiyor, zip kullan" uyarısı gösterilir. Zip içindeki mutlak yollar, sürücü yolları ve `..` içeren yollar reddedilir, toplam açılmış boyut üst sınırı uygulanır ve kurulum iptal edilebilir bir arka plan iş parçacığında ilerlemeyle çalışır; iptal veya hata durumunda yarım kalan geçici klasör silinir ve mevcut klasöre dokunulmaz. Marka, installer, güncelleme penceresi, koro, SV1/SV2/Flat yolları ve Android değişmedi.
- UTAU notaları artık mevcut nota grubu iş parçacığı havuzunda paralel render ediliyor; sonuçlar plan sırasıyla birleştiriliyor ve düz notalar banka dosya parmak izi, alias, ham bayraklar, kalite ve offset/cutoff ile anahtarlanan nota başına PCM önbelleğini yeniden kullanıyor; böylece tek nota düzenlenince yalnızca değişen notalar yeniden üretiliyor. oto.ini, bayrak veya kalite değişince önbellek geçersizleşiyor. UTAU render not ilerlemesini gösteriyor ve yarım ses çalmadan iptal edilebiliyor; banka örnekleri banka başına bir kez 32 bit float olarak çözülüyor.
- UTAU banka taraması ve kalıcı banka kitaplığı eklendi (Ayarlar > Ses Bankaları). "UTAU klasörünü tara" seçilen klasörü ve alt klasörlerini iptal edilebilir bir arka plan iş parçacığında ilerleme göstererek tarar; `oto.ini` içeren klasörleri ad, tür (CV/VCV/CVVC), `.wav` sayısı, alias sayısı, algılanan diller ve klasör yoluyla listeler, bozuk veya boş `oto.ini` dosyalarını atlayıp "atlandı" olarak sayar. Bulunan bankalar yollarıyla birlikte saklanır ve uygulama kapanıp açılınca yeniden taranmadan listede kalır; "Yeniden tara" bilgileri tazeler, "Listeden çıkar" kaydı siler. Aynı klasör yolu iki kez eklenmez. Son seçilen UTAU bankası hatırlanır ve proje açılınca Voice Library'de seçili gelir; projeler UTAU banka yolunu saklar ve bu yol geçersizse Türkçe + İngilizce uyarı ile "Başka bir UTAU bankası seç..." önerisi gösterilir. SV1/SV2/Flat yolları, installer, güncelleme penceresi, koro ve Android değişmedi.
- Sesten Nota Çıkar AI ayar verisi (perde sapma eğrisi ve nota başına detune/zamanlama ofsetleri) artık UTAU notalarına da uygulanıyor. UTAU perde önceliği: kullanıcı perde eğrisi (UST perde bendi veya elle çizilen perde) > AI tuner verisi > düz nota. Geri alma (undo) çıkarılan ayarı kaldırır; Perdeyi Sıfırla / Ayarlı Notaları Sıfırla tuner verisini kullanıcı eğrisine yazmadan düz notaya döndürür. Tuner eğrisi projede uygulanmış `pitchDelta` eğrisi olarak saklanır ve kaydet-aç sonrası korunur; SV1, SV2 ve Flat yolları değişmez.
- Ayarlar'daki Sentez bölümüne UTAU yeniden örnekleyici kalitesi seçeneği eklendi: `Hızlı` doğrusal ara değerleme, `Yüksek kalite` Lanczos pencereli-sinc yeniden örnekleme kullanır. Varsayılan `Yüksek kalite`dir; seçim uygulama yeniden açılınca korunur ve açık proje varken değiştirilince UTAU sesleri için bellek içi ve disk render önbelleği geçersiz olur. SV1, SV2 ve Flat render sonuçları değişmez.
- Projeler artık OpenUtau `.ustx` dosyası olarak kaydedilebilir veya dışa aktarılabilir. Farklı Kaydet penceresinde `OpenUtau (*.ustx)` seçeneği listelenir; Vokal Projesi dışa aktarımı güncel USTX şemasıyla (`ustx_version: 0.10`) tempo, zaman imzası, track adları, notalar, varsa perde eğrisi noktaları ve OpenUtau ifadeleri olarak saklanan UTAU bayraklarını yazar. Boş projeler geçerli dosya üretir ve boş isteğe bağlı alanlar yazılmaz.
- UTAU render yolu artık doğrusal ara değerleme yerine örtüşmeli sinc (Lanczos) yeniden örnekleme ve anti-alias filtreleme kullanıyor. UST `Flags` alanındaki nota bayrakları özgün sırasıyla (bilinmeyen harfler dahil) okunuyor ve kırpılmış değerlerle render'a uygulanıyor; güncel bayrak anlamları için yukarıdaki UST nota bayrakları maddesine bakın. Bayraklar oto.ini kesimlerini ve alias puanlamasını değiştirmiyor.
- UST içe aktarımı artık perde eğrisi verisini (`PBS`, `PBW`, `PBY`, `PBM` ve Mode1 `PitchBend`/`PBStart`) okuyup proje perde eğrileri olarak saklıyor. UTAU render yolu bu eğrileri örnek perdesine uyguluyor; `oto.ini` preutterance ve overlap değerleri çalma başlangıcını ve örtüşme yumuşatmasını belirliyor. Perde verisi olmayan bankalar eskisi gibi düz ses veriyor.
- UTAU bankaları artık `presamp.ini`, `wordlist.txt` ve `prefix.map` dosyalarını da okuyor (UTF-8 ve Shift-JIS/CP932). Nota lirikleri presamp/wordlist eşlemeleri ve nota perdesine göre prefix/suffix satırları üzerinden doğru örneğe çözümleniyor; böylece çok örnekli bankalarda doğru ses katmanı seçiliyor. Eşleme yoksa mevcut oto.ini alias'ına geri dönülüyor.
- Dışa Aktar > UST menüsüne proje UST dışa aktarma eklendi: varsayılan UTF-8 ve isteğe bağlı Shift-JIS (klasik UTAU) kodlaması. `.ust` yazıcısı tempo değişimlerini, proje/şarkı başlık alanlarını, nota satırlarını (`Length`, `Lyric`, `NoteNum`, `PreUtterance`, `VoiceOverlap`, `Flags`), nota bazında bayrakları ve kullanıcı perde eğrisinden Mode2 perde bendi satırlarını (`PBS`/`PBW`/`PBY`/`PBM`) yazar. UTAU bankası yüklüyse oto.ini preutterance/overlap değerleri ile prefix/suffix ekleri nota alanlarına yazılır. Dışa aktarılan dosya tekrar içe aktarıldığında tempo, notalar ve perde eğrisi korunur; Shift-JIS dosyalar dahil.
- UTAU Banka Bilgisi paneli (banka adı, klasör, `.wav` sayısı, oto.ini alias sayısı, `presamp.ini`/`wordlist.txt`/`prefix.map` dosyalarının varlığı, tek/çok örnekli banka türü ve desteklenen diller) ile seçili nota için salt okunur UTAU Render Teşhisi paneli eklendi (lirik → alias → örnek dosyası, uygulanan bayraklar, yeniden örnekleyici kalitesi ve alias yok, dosya yok, örnek bozuk/sessiz veya offset+cutoff ses seçmiyor uyarıları). `Vocoder LF source inputs ...` gibi mevcut sessiz-nota uyarıları proje dilinde kısa açıklamayla gösterilir. Teşhis verisi render davranışını değiştirmez.
- UTAU Banka Bilgisi yanına uygulama içi oto.ini düzenleyicisi eklendi. Alias, dosya adı, offset, consonant (sabit), cutoff, preutterance ve overlap satırları düzenlenebilir tabloda gösterilir; alias/dosya adına göre arama, sıralama, satır ekleme/silme, geri alma/yineleme ve satır bazında doğrulama (geçersiz sayılar, ses bırakmayan aralık, yinelenen alias, eksik .wav dosyası) vardır. Kaydetmek için onay kutusu gerekir; orijinal dosyanın kopyası `oto.ini.bak` olarak yazılır, kodlama korunur (UTF-8, UTF-8 BOM veya Shift-JIS), ses bankası yeniden yüklenir ve önbellekteki standart renderer geçersizleştirilir; böylece render kaydedilen dosyayı okur.
- UTAU bankaları için VCV ve CVVC alias eşlemesi eklendi. Banka türü (`CV`, `VCV` veya `CVVC`) oto.ini alias'larının çoğunluğuna göre algılanır ve UTAU Banka Bilgisi panelinde gösterilir. VCV bankaları önceki notanın son sesli harfini (başlangıçta `-`, ん sonrasında `N`/`n`) kullanır; VCV alias yoksa CV alias'a düşer. CVVC bankaları önceki notanın son ünsüzü ile geçerli sesli harf/mora geçiş alias'ını kullanır ve nota sonunda eşleşen VC alias varsa onun offset/cutoff değerlerini uygular. Render teşhisi panelinde hangi eşlemenin kullanıldığı yazılır (örneğin `VCV: a か → a.wav` veya `CV'ye düştü`). CV bankaları ile Türkçe/İngilizce lirikler mevcut davranışı korur.

#### Düzeltmeler

- Pencere sürükleme ve boyutlandırma artık ucuz bir iskelet karesi kullanıyor; hareket sırasında piano roll, dalga formları, ölçüm katmanları, metin şekillendirme ve tam yerleşim atlanıyor, hareket bitince içerik bir kez yeniden çiziliyor. Etkileşimli yeniden çizimler sabit 30/60 Hz zamanlayıcılar yerine monitörün yenileme hızını (örneğin 200 Hz) izliyor; hareket sonrası oynatma düzgün devam ediyor.
- Çevrimdışı `rynthvx-std` aracı standart motordan gelen akış ilerleme olaylarını artık işliyor; böylece tüm ikili dosyaların sürüm derlemeleri derleniyor.

## [v0.2.13] - 2026-12-31

Release: [v0.2.13](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.13)

### English

#### Added

- Add UTAU bank support with oto.ini parsing, resampling renderer and import checks

#### Changed

- Rewrite README.md and README.tr.md for UTAU support and the live site
- Update footer copyright year to 2027-2028 on licence pages
- Update footer copyright year to 2027-2028
- Update footer copyright year to 2027-2028
- Update footer copyright year to 2027-2028
- Remove secondary Linux build button from hero on EN and TR home pages
- Point the Turkish hero screenshot at assets/hero.jpg
- Point the hero screenshot at assets/hero.jpg
- Set the hero screenshot corner radius to 12px
- Mention UTAU bank folders in the formats card
- Add the UTAU banks question to the Turkish FAQ
- Mention UTAU bank folders in the Turkish formats card
- Add the UTAU banks card to the voicebanks page
- Add the UTAU banks question to the FAQ
- Add the UTAU banks card to the Turkish voicebanks page
- Apply the live release data on the home page as well
- Show live release notes for releases newer than the v0.2.12 fallback
- Add the website link to README
- Add download pages with live release data and v0.2.12 fallback
- Add developers and licence pages in English and Turkish
- Add voicebanks and FAQ pages in English and Turkish
- Add English and Turkish home pages for the website
- Add approved VE logo and VokalEdit wordmark to website assets
- Add website stylesheet, script and voicebank pages
- Set v0.2.13 release tag

#### Other

- Geçici hero yükleme iş akışı kaldırıldı
- Hero aura daha belirgin (tasarımdaki pembe-turuncu parıltı)
- Hero görseli eklendi
- Hero görselini repoya alacak geçici iş akışı

### Türkçe

#### Eklenen

- oto.ini içeren UTAU klasörleri artık ses bankası listesinde ve Model Yükle klasör akışında tanınıyor. Ayrıştırıcı UTF-8 ve Shift-JIS/CP932 oto.ini dosyalarını okuyor. Nota başına tek WAV örneği offset, cutoff ve preutterance ile doğrusal ara değerleme kullanılarak yeniden örnekleniyor; eksik alias çökme yerine nota hatası oluyor. Mevcut .ust/.ustx içe aktarma değişmedi ve artık içe aktarma testiyle doğrulanıyor. Türkçe alias dönüşümü yalnızca Türkçe seçiliyken çalışıyor.

#### Değişenler

- Rewrite README.md and README.tr.md for UTAU support and the live site
- Update footer copyright year to 2027-2028 on licence pages
- Update footer copyright year to 2027-2028
- Update footer copyright year to 2027-2028
- Update footer copyright year to 2027-2028
- Remove secondary Linux build button from hero on EN and TR home pages
- Point the Turkish hero screenshot at assets/hero.jpg
- Point the hero screenshot at assets/hero.jpg
- Set the hero screenshot corner radius to 12px
- Mention UTAU bank folders in the formats card
- Add the UTAU banks question to the Turkish FAQ
- Mention UTAU bank folders in the Turkish formats card
- Add the UTAU banks card to the voicebanks page
- Add the UTAU banks question to the FAQ
- Add the UTAU banks card to the Turkish voicebanks page
- Apply the live release data on the home page as well
- Show live release notes for releases newer than the v0.2.12 fallback
- Add the website link to README
- Add download pages with live release data and v0.2.12 fallback
- Add developers and licence pages in English and Turkish
- Add voicebanks and FAQ pages in English and Turkish
- Add English and Turkish home pages for the website
- Add approved VE logo and VokalEdit wordmark to website assets
- Add website stylesheet, script and voicebank pages
- v0.2.13 sürüm etiketini ayarla

#### Diğer

- Geçici hero yükleme iş akışı kaldırıldı
- Hero aura daha belirgin (tasarımdaki pembe-turuncu parıltı)
- Hero görseli eklendi
- Hero görselini repoya alacak geçici iş akışı

## [v0.2.12] - 2026-12-30

Release: [v0.2.12](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.12)

### English

#### Changed

- Set v0.2.12 release tag

#### Fixed

- Parallelize choir preparation, stabilize queue, show real stage and log timings

### Türkçe

#### Değişenler

- v0.2.12 sürüm etiketini ayarla

#### Düzeltmeler

- Akustik hazırlık artık hesaplama havuzu boyutuna göre 2-4 grubu paralel çalıştırıyor ve boş yuvaları oynatma önceliğine göre sıradaki gruplardan dolduruyor; başlamış hazırlık iptal edilmiyor, yalnızca sıradaki gruplar yeniden sıralanıyor. İlerleme yazısı en çok işi olan etkin grubun güncel aşamasını gösteriyor ve biten gruplar listeden düşüyor; böylece eski Timbre yazısı takılı kalmıyor. Her nota grubu ilk ses ve toplam süreyi aşama süreleriyle logluyor; koro açık ve kapalı ölçümler karşılaştırılabiliyor. Akustik ve PCM çıktısı değişmedi.

## [v0.2.11] - 2026-12-30

Release: [v0.2.11](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.11)

### English

#### Changed

- Set v0.2.11 release tag

#### Fixed

- Move Updates to the bottom of the sidebar

### Türkçe

#### Değişenler

- v0.2.11 sürüm etiketini ayarla

#### Düzeltmeler

- Ayarlar kenar çubuğu artık Güncellemeler sekmesini Diagnostics'ten sonra, listenin sonunda gösteriyor. Sayfa içerikleri, open_updates, ikon, etiket ve arama sonuçları değişmedi. Yeni sırayı doğrulayan birim testi eklendi.

## [v0.2.10] - 2026-12-30

Release: [v0.2.10](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.10)

### English

#### Changed

- Set v0.2.10 release tag

#### Fixed

- Repair R3 vocoder source frames and silence-fallback choir groups

### Türkçe

#### Değişenler

- v0.2.10 sürüm etiketini ayarla

#### Düzeltmeler

- R3 (SV2) vocoder gruplarında şekil logiti ya da F0 sınır karesinde sonlu değilse veya pozitif değilse "Vocoder LF source inputs are not finite or F0 is nonpositive" hatası oluşabiliyordu. Kaynak aşaması artık bu kareleri yerinde onarıyor (sonsuz logitleri doyuruyor, geçersiz F0 ve voiced değerlerini en yakın geçerli kareden dolduruyor) ve tam kare indeksi ile değerleri logluyor; böylece grup sessizliğe düşmek yerine gerçek ses üretiyor. Koro (ensemble) gruplarına da sessizlik yedeği eklendi: bozuk bir grup aynı uzunluk ve kanal düzeninde sıfır PCM ile dolduruluyor, notaları işaretleniyor ve render'ın geri kalanı devam ediyor. Tek sesli yedek davranışı değişmedi.

## [v0.2.9] - 2026-12-30

Release: [v0.2.9](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.9)

### English

#### Changed

- Set v0.2.9 release tag

#### Fixed

- Lay out release notes without overlap and describe the ready state truthfully

### Türkçe

#### Değişenler

- v0.2.9 sürüm etiketini ayarla

#### Düzeltmeler

- Güncelleme penceresinde sürüm notları artık gerçek kırılma yüksekliğine göre yer kaplıyor; uzun kelime ve URL'ler kutu genişliğinde kırılıyor, kısa notlarda pencere içeriğe göre küçülüyor, uzun notlar fare tekerleğiyle kaydırılıyor. ##/###/#### başlıkları işaretsiz, daha kalın ve üstünde boşlukla çiziliyor; madde işaretleri kalıyor, Release bağlantıları okunur metne sadeleşiyor. Kuruluyor ekranındaki sahte %80 ve ilerleme çubuğu kaldırıldı; ekran artık "Güncelleme hazır" diyor, indirme ve SHA256 doğrulaması tikli, dosyaların yeniden başlatınca değiştirileceği beklemede görünüyor ve Yeniden başlat tek vurgulu eylem olarak kalıyor. Güncelleme akışı, indirme, Şimdi güncelle, Tamam, hata ekranı ve marka değişmedi; davranış aynı.

## [v0.2.8] - 2026-12-30

Release: [v0.2.8](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.8)

### English

#### Changed

- Set v0.2.8 release tag

#### Fixed

- Fix "-" and "+" continuation notes in Turkish and English

### Türkçe

#### Değişenler

- v0.2.8 sürüm etiketini ayarla

#### Düzeltmeler

- Türkçe vokallerde "-" ve "+" devam notaları bitişik önceki notanın hedef dilini devralır; "-" önceki heceyi uzatır, "+" sonraki heceyi alır ve kırmızı "!" göstermez. Tek heceli kelimeden sonra doğrudan ya da "-" üzerinden gelen ve hecesi kalmayan "+" notası da hata vermek yerine "-" gibi önceki heceyi uzatır; bağlantısız "+" yine açık hata verir, heceli kelimelerin bölünmesi değişmez. Regresyon testleri Türkçe "unutma", "-", "+", "küçüğüm", "-" ve İngilizce "always", "-", "+", "meant" dizilerini kapsar.

## [v0.2.7] - 2026-12-30

Release: [v0.2.7](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.7)

### English

#### Changed

- Document render profiling flag
- Keep synthetic load work in release builds
- Set v0.2.7 release tag

#### Performance

- Profile stages, cache models and reuse unchanged groups

### Türkçe

#### Değişenler

- Document render profiling flag
- Performans oran testindeki sentetik yükü release derlemesinde de koru.
- Set v0.2.7 release tag

#### Performans

- VOKALEDIT_RENDER_PROFILE=1 ile model yükleme, akustik çıkarım, vocoder, son işlem ve dosya yazma aşamalarını zamanla. Standart renderer'ı banka, sürüm, dil ve cihaza göre önbelleğe al (son iki model), değişmeyen nota gruplarında önceki çıktıyı kullan ve render kuyruğunu çalmadan bağımsız tut. Önbellek kullanımı, değişmeyen gruplar, kuyruk sırası, çalma isteği, performans oranı ve bit-birebir çıktı için testler ekle.

## [v0.2.6] - 2026-12-30

Release: [v0.2.6](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.6)

### English

#### Added

- Polish panels, note menu, adapters and updates

#### Changed

- Set v0.2.6 release tag

### Türkçe

#### Eklenen

- Sağ panel bölümlerini hatırla, aktif sekmeyi, seçili notayı, aktif parçayı ve odaklanan alanı belirginleştir, durum çubuğu ipuçlarını kısalt, nota menüsüne devam notu ve Shift+F10 ekle, Vulkan adaptörlerini DX12'den ayrı listele ve eski seçimi temizle, güncelleme denetimini görünür Güncellemeler sayfasına ve üst çubuk göstergesine taşı.

#### Değişenler

- v0.2.6 sürüm etiketi ayarlandı

## [v0.2.5] - 2026-12-30

Release: [v0.2.5](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.5)

### English

#### Added

- Add expressive 8-bit fallback voice

#### Changed

- Set v0.2.5 release tag

### Türkçe

#### Eklenen

- Ses bankası yokken ve notaya ses atanmamışken pitch, timbre, gürlük, nefes ve growl ifadelerine göre bükülen temiz 8-bit MIDI sentezi çalar.

#### Değişenler

- v0.2.5 sürüm etiketi ayarlandı

## [v0.2.4] - 2026-12-29

Release: [v0.2.4](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.4)

### English

#### Changed

- Set v0.2.4 release tag

#### Fixed

- Fix Turkish short-word timing and phonemes

### Türkçe

#### Değişenler

- v0.2.4 sürüm etiketi ayarlandı

#### Düzeltmeler

- Türkçe kısa kelimelerde ünsüz sürelerini kısaltıp ünlüyü erken başlatır; ü sesini y+u, ı sesini banka tablosuna göre eu, e+u, u veya i ile yazar ve yedek bilgisini iki dilli gösterir.

## [v0.2.3] - 2026-12-29

Release: [v0.2.3](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.3)

### English

#### Added

- Draw custom Windows title bar

#### Changed

- Set v0.2.3 release tag

### Türkçe

#### Eklenen

- Windows'ta sistem başlık çubuğu yerine uygulamanın kendi başlık çubuğu eklendi; sürükleme, küçültme, büyütme, geri yükleme, kapatma ve kenar tutamaçları eklendi.

#### Değişenler

- v0.2.3 sürüm etiketi ayarlandı.

## [v0.2.2] - 2026-12-29

Release: [v0.2.2](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.2)

### English

#### Changed

- Set v0.2.2 release tag

#### Fixed

- Resolve system phoneme tables and keep update window on top
- Use first-parent history for merge changelogs

### Türkçe

#### Değişenler

- v0.2.2 sürüm etiketi ayarlandı.

#### Düzeltmeler

- Türkçe fonem çözümü sistem sembollü tablolara uyarlandı; güncelleme penceresi Tamam butonu ve üst katman düzeltmesi yapıldı.
- Birleştirme sonrası değişiklik kaydı yalnızca ana daldaki commitleri listeler.

## [v0.2.1] - 2026-12-29

Release: [v0.2.1](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.1)

### English

#### Added

- Integrate cross-platform editor, plugin and synthesis improvements
- Select duration models and keep working tracks playing on errors
- Report selected duration model and scalar statistics

#### Changed

- Set v0.2.1 release tag
- Sync Cargo.lock with merged dependency graph
- Borrow split test notes after merge

#### Fixed

- Use first-parent history for merge changelogs
- Preserve RVP zero-length notes and complete locale keys
- Resolve service pipeline and editor module duplicates
- Restore packed weight helpers after merge
- Support cross-platform profile and archive loading
- Drain the vocoder filter without adding unfiltered audio
- Show default phoneme strength without edit highlighting
- Preserve per-syllable gap suffix boundaries
- Select note ranges and follow lyric navigation
- Preserve language and authored phonemes across markers
- Require native phoneme catalogues for R2 AI
- Preserve render cursors and join vocoder workers safely
- Select and retry Audio2Score model assets

### Türkçe

#### Eklenen

- Platformlar arası editör, eklenti ve sentez iyileştirmeleri alındı; VokalEdit markası, ayarları, tema, Türkçe arayüz, bölünmüş nota davranışı ve ortak vocoder hizmeti korunur.
- Paylaşılan süre modelleri seçilebilir ve hata oluştuğunda çalışan parçalar çalmaya devam eder; VokalEdit model klasörleri korunur.
- Tanılama seçilen süre modelini ve skaler istatistikleri raporlar.

#### Değişenler

- v0.2.1 sürüm etiketi ayarlandı.
- Birleştirilmiş bağımlılık grafiğiyle Cargo.lock eşitlendi.
- Birleştirme sonrası bölme testi nota listesini ödünç alacak şekilde düzeltildi.

#### Düzeltmeler

- Birleştirme sonrası değişiklik kaydı yalnızca ana daldaki commitleri listeler.
- RVP sıfır uzunluklu notaları korunur ve eksik yerelleştirme anahtarları tamamlandı.
- Servis işlem hattı ve düzenleyici modül çiftlerini birleştirme sonrası düzeltildi.
- Birleştirme sonrası paketlenmiş ağırlık yardımcıları geri getirildi.
- Flat şifreli profil ve arşivleri tüm platformlarda okunur; açık şarkı/rap dil bilgisi korunur.
- Vocoder filtresi filtresiz ses eklemeden boşaltılır.
- Varsayılan fonem gücü düzenleme vurgusu olmadan gösterilir.
- Hece başına boşluk son eki sınırları korunur.
- Editörde nota aralığı seçimi ve şarkı sözü gezinmesi iyileştirilir.
- Bağlı işaret notları önceki sözcüğün dilini ve açık fonemleri korur; tek heceli geçersiz kılmalarda otomatik kuyruk heceleri korunur.
- R2 AI sentezi için yerel fonem katalogları zorunlu olur.
- Açık konum atlamaları ve döngü sarmaları korunur; iptal edilen vocoder işçileri güvenle birleştirilir.
- Audio2Score model klasörü seçilebilir ve yükleme hatası yeniden denenebilir; GAME/TIFA ve ilerleme akışı korunur.

## [v0.2.0] - 2026-12-29

Release: [v0.2.0](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.0)

### English

#### Added

- Unify VokalEdit data path and migrate legacy folders

#### Changed

- Prepare v0.2.0
- Rename visible RynthV references to VokalEdit

#### Fixed

- Limit Unix path tests to Unix
- Clean only VokalEdit paths and filter no-release notes

### Türkçe

#### Eklenen

- Veri yolu tek VokalEdit klasöründe toplanır; eski RynthV ve RynthVX klasörleri açılışta taşınır.

#### Değişenler

- v0.2.0 sürüm etiketi ayarlanır; geçici uygulama dosyaları kaldırılır.
- Arayüz, ayar, dosya ilişkilendirme ve paketleme metinleri VokalEdit olur; yasal RynthVX atfı korunur.

#### Düzeltmeler

- Unix varsayılan veri yolu testleri yalnızca Unix'te çalışır; Windows testleri geçer ve tanılama dosyaları kaldırılır.
- Kaldırma yalnızca yeni VokalEdit verisini temizler; CHANGELOG no-release commit'lerini atlar.

## [v0.1.99] - 2026-12-29

Release: [v0.1.99](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.99)

### English

#### Added

- Prompt before download and ship v0.1.99
- Add update confirmation and progress window states

#### Changed

- Record test failure lines [no-release]
- Read test failure lines 3 [no-release]
- Record test failure details [no-release]
- Read test failure details [no-release]
- Read test failure [no-release]
- Stage updater patch [no-release]

#### Fixed

- Update stale F0 cleanup test expectation and remove CI diagnostics
- Check manually without downloading and confirm before download
- Clean vocoder F0 and fall back to silence per note group [no-release]

### Türkçe

#### Eklenen

- Güncellemeleri kontrol et artık indirmeden önce onay ister; onay penceresi ve ilerleme çubuğu eklendi. Sürüm v0.1.99.
- Dört durumlu güncelleme penceresi ekle: onay, indirme, kurulum ve güncel.

#### Değişenler

- Test hatası satırları.
- Test hatası satırları.
- Test hatası ayrıntıları.
- Test hatası ayrıntıları.
- Test hatası kaydı.
- Güncelleleyici yamasını uygulamak için geçici dosyalar eklendi.

#### Düzeltmeler

- Vocoder F0 temizleme testi beklenen değerleri güncellendi; geçici CI teşhis dosyaları kaldırıldı. v0.1.99 yayınlanır.
- Manuel güncelleme kontrolü indirme yapmaz; indirme yalnızca Şimdi güncelle onayından sonra başlar.
- Vocoder F0 verisini temizle ve bozuk nota grubu için sessizlik yedeği ekle

## [v0.1.98] - 2026-12-29

Release: [v0.1.98](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.98)

### English

#### Changed

- Set RELEASE_TAG to v0.1.98

#### Fixed

- Use egui content rect for phone layout
- Decide phone layout from full window width

### Türkçe

#### Değişenler

- RELEASE_TAG v0.1.98 olarak ayarlandı.

#### Düzeltmeler

- Telefon yerleşimi için egui içerik alanı genişliği kullanılıyor.
- Telefon yerleşimi kararı tam pencere genişliğine göre veriliyor.

## [v0.1.97] - 2026-12-29

Release: [v0.1.97](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.97)

### English

#### Added

- Restore Turkish in note and voice language lists
- Add deterministic table-driven Turkish vocal frontend

#### Changed

- Set RELEASE_TAG to v0.1.97

### Türkçe

#### Eklenen

- Türkçe nota dili ve ses bankası dili listelerinde ayrı seçenek olarak geri eklendi; dönüşüm yalnızca Türkçe seçilince çalışır.
- Türkçe vokal/fonem dönüşümü SynthV Flat tablolarına uyan dört katmanlı deterministik sistemle yeniden eklendi; ğ sessiz, e düz e., dil override yok ve tokenler banka tablosundan ad ile okunuyor.

#### Değişenler

- RELEASE_TAG v0.1.97 olarak ayarlandı.

## [v0.1.96] - 2026-12-28

Release: [v0.1.96](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.96)

### English

#### Changed

- Set RELEASE_TAG to v0.1.96
- Remove Turkish vocal option and adaptation notice
- Remove Turkish vocal frontend and assets

### Türkçe

#### Değişenler

- RELEASE_TAG v0.1.96 olarak ayarlandı.
- Türkçe vokal seçeneği, uyarlama bildirimi ve ilgili belgeler kaldırıldı; Türkçe arayüz çevirisi korundu.
- Eski Türkçe vokal/fonem ön yüzü, sözlük ve ses assetleri tamamen kaldırıldı.

## [v0.1.95] - 2026-12-28

Release: [v0.1.95](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.95)

### English

#### Added

- Add Midnight website palette as the default theme

#### Changed

- Trigger v0.1.95 release build
- Add Turkish v0.1.94 details [skip ci] [no-release]

#### Fixed

- Fix progress bar borrows and first-run text color token

### Türkçe

#### Eklenen

- VokalEdit web sitesi paleti Midnight teması olarak eklendi ve varsayılan yapıldı; paneller, diyaloglar, piano roll, nota blokları, çalma imleci, Extract Notes, ayarlar, ses bankası, kurucu ve güncelleme penceresi yeni palete geçirildi; eski ayarlar geçirilirken kullanıcı temaları korunuyor; palet, kontrast ve migrasyon testleri eklendi; RELEASE_TAG v0.1.95 yapıldı.

#### Değişenler

- v0.1.95 sürüm derlemesini başlatır.
- v0.1.94 Türkçe değişiklik kaydı ayrıntıları eklendi.

#### Düzeltmeler

- İlerleme çubuklarındaki ödünç alma ve ilk kurulum metin rengi derleme hataları giderildi.

## [v0.1.94] - 2026-12-28

Release: [v0.1.94](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.94)

### English

#### Changed

- Set RELEASE_TAG to v0.1.94 for the release build

#### Fixed

- Type the Japanese realization buffers
- Compare target candidate part by value
- Keep l/r sounds and use yu for ü in Japanese banks
- Turkish phoneme round 3: coda l/r stay as r in Japanese banks instead of being dropped; an internal coda r takes an epenthetic u (kalp -> ka-ru-p, nasılsın -> na-sı-ru-sı-N), while word-final r/l stay consonant-only (bir -> b i r, gel -> g e r). A coda consonant after nasal N stays consonant-only (şanslıyım -> sha-N-s-ri-yi-N). Turkish ü maps to "y u" ("yu") in Japanese banks; English keeps "uw". Added tests for çok, çocuk, çiçek, çay, çorba, çanta and an l/r loss guard.

### Türkçe

#### Değişenler

- Sürüm derlemesi için RELEASE_TAG v0.1.94 olarak ayarlandı.

#### Düzeltmeler

- Japonca uyarlama ve aday döngüsündeki çıktı tamponları Vec<String> olarak tiplendirildi; aday parçası karşılaştırması &str ile yapılıyor.
- Türkçe fonem kalitesi tur 3: Japonca bankalarda coda l/r artık düşmüyor, r olarak kalıyor; kelime içi coda r'den sonra u ünlüsü ekleniyor (kalp -> ka-ru-p, nasılsın -> na-sı-ru-sı-N), kelime sonu r/l ise ünlüsüz kalıyor (bir -> b i r, gel -> g e r). N'den sonra gelen coda ünsüzü ünlü almıyor (şanslıyım -> sha-N-s-ri-yi-N). Türkçe ü Japonca bankalarda "y u" ("yu") ile temsil ediliyor; İngilizcede "uw" kalıyor. çok, çocuk, çiçek, çay, çorba, çanta ve l/r kaybı testleri eklendi.

## [v0.1.93] - 2026-12-28

Release: [v0.1.93](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.93)

### English

#### Changed

- Set RELEASE_TAG to v0.1.93 for the release build

#### Fixed

- Stop adding an extra vowel to word-final consonants

### Türkçe

#### Değişenler

- Sürüm derlemesi için RELEASE_TAG v0.1.93 olarak ayarlandı.

#### Düzeltmeler

- Türkçe fonem kalitesi tur 2: "üç" artık tek hece ve sonunda ek ünlü yok; Japonca bankalarda ü düz "u" yerine ön ünlü "i" ile temsil ediliyor, İngilizcede "uw" kalıyor. İstenen 24 kelimelik test tablosu ve İngilizce/Japonca banka fonem listesi kontrolleri eklendi.

## [v0.1.92] - 2026-12-28

Release: [v0.1.92](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.92)

### English

#### Added

- Polish Turkish installer and release notes, set v0.1.92
- Add complete natural Turkish interface and language selector

#### Changed

- Update Turkish installer string expectations
- Set RELEASE_TAG to v0.1.92 and Turkish release notes in build workflow

#### Fixed

- Localize remaining tuner, update window, voicebank and status texts

### Türkçe

#### Eklenen

- Kurucu, güncelleyici ve kaldırıcı metinleri doğal Türkçeye kavuşturuldu; sürüm notları indirme talimatlarıyla birlikte çift dilli hale getirildi ve RELEASE_TAG v0.1.92 olarak ayarlandı.
- Türkçe, Ayarlar > Genel > Arayüz Dili bölümünde yerleşik dil olarak seçilebiliyor; seçim hemen uygulanıyor ve tercihlerle kalıcı kaydediliyor. Sözlüğün tamamı 2839 doğal Türkçe girdiye çıkarıldı; anahtar ve yer tutucu eşitliği, boş veya çevrilmemiş değer, eksik anahtar geri dönüşü ve dil kalıcılığı için ekransız testler eklendi.

#### Değişenler

- Kurucu metinleri doğal Türkçeye çevrildiği için ilgili test beklentileri güncellendi.
- Sürüm derlemesi için RELEASE_TAG v0.1.92 olarak ayarlandı ve sürüm notlarına Türkçe metinler eklendi.

#### Düzeltmeler

- Ayar aracı aşamaları, güncelleme penceresi başlığı, ses bankası rol etiketleri, GPU profil adları, kayıt durumları, güncelleyici hata ayrıntıları ve parametre durum mesajları çeviri sözlüğünden geçirildi.

## [v0.1.91] - 2026-12-28

Release: [v0.1.91](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.91)

### English

#### Changed

- Restore qemu-x86_64 in v0.1.91 release workflow messages
- Set RELEASE_TAG to v0.1.91 for the release build

#### Fixed

- Recover GAME DirectML out-of-memory errors on the GPU or CPU

### Türkçe

#### Değişenler

- v0.1.91 sürüm iş akışı mesajlarında qemu-x86_64 adı geri getirildi.
- Sürüm derlemesi için RELEASE_TAG v0.1.91 olarak ayarlandı.

#### Düzeltmeler

- GAME DirectML bellek hatası için graph fusion kapatıldı; OOM durumunda GPU'da düşük bellek ayarlarıyla bir kez, sonra AVX2 CPU'da bir kez deneme ve net hata mesajı eklendi; model seçicide 8 GB kartlar için Büyük model uyarısı var.

## [v0.1.90] - 2026-12-27

Release: [v0.1.90](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.90)

### English

#### Changed

- Fix build workflow copy and startup log messages
- Set RELEASE_TAG to v0.1.90 for the release build

#### Fixed

- Map Turkish phonemes to each voicebank phoneme set

### Türkçe

#### Değişenler

- Derleme iş akışındaki kopyalama ve başlangıç günlük satırları düzeltildi.
- Sürüm derlemesi için RELEASE_TAG v0.1.90 olarak ayarlandı.

#### Düzeltmeler

- Türkçe fonem kuralları artık yalnızca dil Türkçe seçiliyken uygulanıyor; hedefler banka fonem listesine göre doğrulanıp tek kez eşleniyor, İngilizce/Japonca setlerde çift fonem ve kırmızı ünlem oluşmuyor. Uyarlama bilgisi arayüzde küçük satırla gösteriliyor; gerçek ses bankalarıyla duman testi bu ortamda yapılamadı.

## [v0.1.89] - 2026-12-27

Release: [v0.1.89](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.89)

### English

#### Changed

- Set RELEASE_TAG to v0.1.89 for the release build

#### Fixed

- Keep large-project render groups alive while waiting for the vocoder

### Türkçe

#### Değişenler

- Sürüm derlemesi için RELEASE_TAG v0.1.89 olarak ayarlandı.

#### Düzeltmeler

- Büyük projelerde not grupları vocoder sırasında beklerken artık düşmüyor; tek paylaşılan adil kuyruklu vocoder işçisi, gerçek ilerlemeye bakan ve kuyruktakileri muaf tutan ölçekli sayaç, 2 denemelik yeniden kuyruk, ölü/takılı işçi tespiti ve hazırlık hatasında hızlı düşüş eklendi.

## [v0.1.88] - 2026-12-27

Release: [v0.1.88](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.88)

### English

#### Added

- Run GAME note extraction on the GPU with DirectML

### Türkçe

#### Eklenen

- GAME nota çıkarımı DirectML ile GPU üzerinde çalışıyor; GPU/CPU seçimi, cihaz adı, DirectML'den CPU'ya ve gerekirse SynthV'ye düşüş eklendi.

## [v0.1.87] - 2026-12-27

Release: [v0.1.87](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.87)

### English

#### Fixed

- Extract bundled ONNX Runtime with Python on the Windows runner
- Pin Linux release build to Ubuntu 24.04 for x86-64 baseline
- Load ONNX Runtime only for GAME so pre-AVX2 CPUs start

### Türkçe

#### Düzeltmeler

- Windows paketinde ONNX Runtime arşivi Python ile açılıyor
- Linux sürüm derlemesi x86-64 temelini korumak için Ubuntu 24.04'e sabitlendi
- ONNX Runtime yalnızca GAME için yüklendi; AVX2 olmayan işlemciler artık açılıyor

## [v0.1.86] - 2026-12-27

Release: [v0.1.86](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.86)

### English

#### Added

- Add GAME audio-to-note engine and engine comparison

#### Fixed

- Keep GAME model download desktop-only and refresh lock in bash

### Türkçe

#### Eklenen

- Sesden nota çıkarmaya ikinci motor olarak GAME eklendi. Opsiyonel

#### Düzeltmeler

- GAME modeli indirme ve zip kurulumu yalnızca masaüstünde derlenir;

## [v0.1.85] - 2026-12-27

Release: [v0.1.85](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.85)

### English

#### Other

- Add drag-and-drop audio import to the window and arrangement

### Türkçe

#### Diğer

- Pencereye ve aranjmana sürüklenen WAV, MP3, FLAC, OGG ve AIFF dosyaları mevcut ses çözücüsünden geçerek içe alınır. Birden çok dosya ayrı track olur ve tek geri alma ile geri alınır; karışık ve desteklenmeyen bırakmalar korunur, ipucu katmanı eklendi ve proje bırakmaları aynı kaldı.

## [v0.1.84] - 2026-12-27

Release: [v0.1.84](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.84)

### English

#### Added

- Dark installer wizard, update window, and Linux Rust installer

### Türkçe

#### Eklenen

- Windows kurucu ve kaldırıcı onaylanan altı ekranlı koyu egui sihirbazı olarak yeniden yapıldı; güncelleme penceresi eklendi ve Linux Rust kurucu/kaldırıcı eklendi. Sessiz bayraklar ve kaldırmada veriyi koruma/temizleme davranışı korundu. Linux kurucu arşive eklendi ve Android APK kaldırıldı.

## [v0.1.83] - 2026-12-26

Release: [v0.1.83](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.83)

### English

#### Added

- Rework growl into a real pitch-locked subharmonic voice

### Türkçe

#### Eklenen

- Growl artık geniş bant gürültü eklemiyor; f0/2 ve f0/3'e kilitli, vibrato ve pitch curve izleyen, Roughness ile jitter/shimmer alan ve Pitch depth ile formantları düşüren gerçek bir growl katmanı üretiyor. Eski proje eşlemesi ve Amount 0 davranışı korundu; sürüm v0.1.83.

## [v0.1.82] - 2026-12-26

Release: [v0.1.82](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.82)

### English

#### Added

- Add Windows installer, Linux install script and silent updater

### Türkçe

#### Eklenen

- Rust Windows kurucu, Linux install.sh, sessiz güncelleyici, Ayarlar güncelleme bölümü ve Türkçe çeviriler eklendi; v0.1.82 hazırlandı.

## [v0.1.81] - 2026-12-26

Release: [v0.1.81](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.81)

### English

#### Added

- Replace growl with synthesis-output Growl v2 engine

### Türkçe

#### Eklenen

- Growl v2 sentez çıkışı motoru ve Amount, Roughness, Pitch depth, Mix kontrolleri ile Light, Medium, Heavy, False-cord preset'leri eklendi.

## [v0.1.80] - 2026-12-26

Release: [v0.1.80](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.80)

### English

#### Changed

- Rewrite README files from scratch [no-release]

#### Fixed

- Open SVP files with zero-duration notes and short MIDI time signatures

### Türkçe

#### Değişenler

- README dosyaları sıfırdan özgün metinle yeniden yazıldı

#### Düzeltmeler

- Open SVP files with zero-duration notes and short MIDI time signatures

## [v0.1.79] - 2026-12-26

Release: [v0.1.79](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.79)

### English

#### Changed

- Normalize Windows path separators in merge conflict test [no-release]
- Unify README language badge style [no-release]
- Use badges for README language switch [no-release]

#### Fixed

- Merge sfpks updates and surface stalled renders
- Merge sfpks updates and surface stalled renders
- Merge sfpks updates and surface stalled renders [no-release]

### Türkçe

#### Değişenler

- Normalize Windows path separators in merge conflict test [no-release]
- README dil rozeti diğer rozetlerle aynı biçime getirildi
- README dil geçişi için rozet kullanıldı

#### Düzeltmeler

- Flat .sfpks güncellemeleri mevcut bankalarla birleştirilir, model çakışmaları tam yolları gösterir, render hazırlığı vocoder'a CPU bırakır ve takılan render açık bir zaman aşımı hatası verir.
- Flat .sfpks güncellemeleri mevcut bankalarla birleştirilir, model çakışmaları tam yolları gösterir, render hazırlığı vocoder'a CPU bırakır ve takılan render açık bir zaman aşımı hatası verir.
- Merge sfpks updates and surface stalled renders [no-release]

## [v0.1.78] - 2026-12-26

Release: [v0.1.78](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.78)

### English

#### Added

- Replace old marks with approved VE logo and banner [no-release]
- Add bilingual changelog generator [no-release]
- Add Return to Start on Stop toggle and Turkish lines [no-release]
- Fix same-pitch syllable segmentation and add Detail ratio [no-release]
- Add Split Note action and shortcut [no-release]

#### Changed

- V0.1.78 with new VE logo and banner branding
- Document commit trailers and changelog generator [no-release]
- Run changelog generator in release job [no-release]
- Restore .gitignore and trigger CI build for transport toggle [no-release]
- Remove auto-tuning patch helpers [no-release]
- Remove Split Note patch helpers [no-release]

#### Fixed

- Stabilise extracted tuning curve [no-release]

#### Other

- Delete README.zh-CN.md
- Stage auto-tuning stabilisation patch [no-release]
- Stage Split Note patch [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R1 STD test: generated pitch holds note frequencies [no-release]
- Piano tests: verify equal-tempered pitch in cents [no-release]
- Piano playback: follow tuning, detune and pitch edits [no-release]
- Piano score: accept fractional MIDI pitch [no-release]

### Türkçe

#### Eklenen

- Eski R+V logoları onaylı VE logosuyla ve banner ile değiştirildi
- Commit geçmişinden İngilizce ve Türkçe sürüm değişiklik kaydı üreten oluşturucu eklendi
- Add Return to Start on Stop toggle and Turkish lines [no-release]
- Fix same-pitch syllable segmentation and add Detail ratio [no-release]
- Add Split Note action and shortcut [no-release]

#### Değişenler

- V0.1.78 with new VE logo and banner branding
- Commit mesajı kuralları ve değişiklik kaydı oluşturucu README'ye eklendi
- Değişiklik kaydı oluşturucu release işine eklendi
- Restore .gitignore and trigger CI build for transport toggle [no-release]
- Remove auto-tuning patch helpers [no-release]
- Remove Split Note patch helpers [no-release]

#### Düzeltmeler

- Stabilise extracted tuning curve [no-release]

#### Diğer

- Delete README.zh-CN.md
- Stage auto-tuning stabilisation patch [no-release]
- Stage Split Note patch [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R1 STD test: generated pitch holds note frequencies [no-release]
- Piano tests: verify equal-tempered pitch in cents [no-release]
- Piano playback: follow tuning, detune and pitch edits [no-release]
- Piano score: accept fractional MIDI pitch [no-release]

## [v0.1.77] - 2026-12-26

Release: [v0.1.77](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.77)

### English

#### Added

- Add bilingual changelog generator [no-release]
- Add Return to Start on Stop toggle and Turkish lines [no-release]
- Fix same-pitch syllable segmentation and add Detail ratio [no-release]
- Add Split Note action and shortcut [no-release]

#### Changed

- Document commit trailers and changelog generator [no-release]
- Run changelog generator in release job [no-release]
- Restore .gitignore and trigger CI build for transport toggle [no-release]
- Remove auto-tuning patch helpers [no-release]
- Remove Split Note patch helpers [no-release]

#### Fixed

- Stabilise extracted tuning curve [no-release]

#### Other

- Delete README.zh-CN.md
- Stage auto-tuning stabilisation patch [no-release]
- Stage Split Note patch [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R1 STD test: generated pitch holds note frequencies [no-release]
- Piano tests: verify equal-tempered pitch in cents [no-release]
- Piano playback: follow tuning, detune and pitch edits [no-release]
- Piano score: accept fractional MIDI pitch [no-release]
- Release v0.1.77: Turkish pronunciation quality pass
- Turkish pronunciation quality pass and v0.1.77 version bump
- Retry v0.1.77 patch apply without workflow change
- Stage v0.1.77 Turkish patch parts 2/2
- Stage v0.1.77 Turkish patch parts 1/2

### Türkçe

#### Eklenen

- Commit geçmişinden İngilizce ve Türkçe sürüm değişiklik kaydı üreten oluşturucu eklendi
- Add Return to Start on Stop toggle and Turkish lines [no-release]
- Fix same-pitch syllable segmentation and add Detail ratio [no-release]
- Add Split Note action and shortcut [no-release]

#### Değişenler

- Commit mesajı kuralları ve değişiklik kaydı oluşturucu README'ye eklendi
- Değişiklik kaydı oluşturucu release işine eklendi
- Restore .gitignore and trigger CI build for transport toggle [no-release]
- Remove auto-tuning patch helpers [no-release]
- Remove Split Note patch helpers [no-release]

#### Düzeltmeler

- Stabilise extracted tuning curve [no-release]

#### Diğer

- Delete README.zh-CN.md
- Stage auto-tuning stabilisation patch [no-release]
- Stage Split Note patch [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R1 STD test: generated pitch holds note frequencies [no-release]
- Piano tests: verify equal-tempered pitch in cents [no-release]
- Piano playback: follow tuning, detune and pitch edits [no-release]
- Piano score: accept fractional MIDI pitch [no-release]
- Release v0.1.77: Turkish pronunciation quality pass
- Turkish pronunciation quality pass and v0.1.77 version bump
- Retry v0.1.77 patch apply without workflow change
- Stage v0.1.77 Turkish patch parts 2/2
- Stage v0.1.77 Turkish patch parts 1/2

## [v0.1.76] - 2026-12-25

Release: [v0.1.76](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.76)

- Voice and synthesis fixes: R3 voice settings and extended vocal modes, independent timing for compatible R3 banks, R2 AI phoneme timing and strength edits, blank R2 AI lyrics rendered as silence, R2 STD decoding with the voicebank Nyquist frequency, embedded pitch models for R2 and legacy banks, R2 STD timing preview, R1 consonant controls and shared language tables, harder rendering and unit selection, zero-frame notes skipped before lyric resolution, blank-lyrics pitch/timing preserved, and stale phoneme offsets no longer failing render groups.
- Pronunciation and timing fixes: Chinese coda timing aligned across score and pitch, cross-language X-SAMPA resolved against older voice tables, Spanish written phonemes split at Spanish syllable boundaries, and remaining syllables kept on the final continuation.
- Voice library and resources: nested Flat singers discovered under library categories, named voice folders resolved with separate NOFS revision identity, Flat shared R2 pitch model discovery and Resources override, shared pitch files managed under Pronunciation Models, and duration model availability restored.
- Editor and UI: global settings search, unified instrument drawing tools, instrument dynamics drawing and editing, freehand curve spacing and stroke reduction, box-select and move parameter points together, repair of recoverable freehand curves, selected arrangement group editing, piano eraser, script shortcuts, volume scrolling, theme colors on voice controls, contextual shortcuts with status bar toggle, SV1 manual pitch markers and unified zoom visibility, installed dictionary import, translation file discovery, VST3 editor hosting on macOS and Linux with window resize, teardown, resource lookup and integer width fixes, Product Manager track type switching, and a project-check private field fix.
- Kept VokalEdit's existing native Rust project converter. Upstream also replaced the Node.js converter with native Rust in this range, but VokalEdit already had its own native converter and tests; the merge conflict kept the VokalEdit implementation, and the unused Node.js assets were removed.
- Skipped the upstream automatic updater and tag-release workflow. The updater points at RynthVX releases and installers, not VokalEdit's zip/tar.gz release flow; VokalEdit keeps its own `build.yml` release flow. No license or activation patch was present in these 45 commits.


- Turkish vocal/phoneme work, separate piano-roll and arrangement snap settings, GPU/Vulkan and compute-device settings, growl, neural tuner, encrypted Flat voicebank decryption on Linux and macOS, voicebank installation, Extract Notes, About version display, bilingual changelog, `build.yml` version stamping and the v0.1.75 `+` split and manual `-` sustain fixes remain in place.
- The Cargo cache path in `build.yml` was corrected to `~/.cargo/git/db`.


- The merge conflicts kept the VokalEdit side and added the upstream fixes around it. Local `cargo test --lib` passes all 299 tests, including the v0.1.75 pronunciation and manual sustain regressions. Cloud Build produces the Windows zip and Linux tar.gz release packages.



- Ses ve sentez düzeltmeleri: R3 ses ayarları ve genişletilmiş vokal modları, uyumlu R3 bankaları için bağımsız zamanlama, R2 AI fonem zamanlama ve güç düzenlemeleri, boş R2 AI şarkı sözlerinin sessiz olarak işlenmesi, R2 STD çözümlemede ses bankası Nyquist frekansı, R2 ve eski bankalar için gömülü perde modelleri, R2 STD zamanlama önizlemesi, R1 ünsüz kontrolleri ve ortak dil tabloları, daha sağlam render ve birim seçimi, sıfır kareye düşen notaların söz çözümünden önce atlanması, boş sözlerde perde ve zamanlamanın korunması ve eski fonem ofsetlerinin render grubunu artık bozmaması.
- Telaffuz ve zamanlama düzeltmeleri: Çince koda zamanlamasının skor ve perde arasında hizalanması, eski ses tablolarına karşı diller arası X-SAMPA çözümü, İspanyolca yazılı fonemlerin İspanyolca hece sınırlarında bölünmesi ve kalan hecelerin son devam notasında korunması.
- Ses kütüphanesi ve kaynaklar: kütüphane kategorileri altındaki iç içe Flat şarkıcılarının bulunması, adlandırılmış ses klasörlerinin ayrı NOFS revizyon kimliğiyle çözülmesi, Flat ortak R2 perde modelinin bulunması ve Kaynaklar geçersiz kılması, Telaffuz Modelleri altında ortak perde dosyalarının yönetimi ve süre modeli kullanılabilirliğinin geri getirilmesi.
- Düzenleyici ve arayüz: genel ayar araması, birleştirilmiş enstrüman çizim araçları, enstrüman dinamik çizimi ve düzenlemesi, serbest perde eğrisi aralığı ve çizgi azaltma, parametre kontrol noktalarını kutuyla seçip birlikte taşıma, kurtarılabilir serbest eğrilerin onarılması, seçili aranjman gruplarını düzenleme, piyano silgisi, script kısayolları, ses kaydırma, ses kontrollerinde tema renkleri, bağlamsal kısayollar ve durum çubuğu seçeneği, SV1 manuel perde işaretleri ve birleşik yakınlaştırma görünürlüğü, yüklü sözlük içe aktarma, çeviri dosyası keşfi, macOS ve Linux'ta VST3 düzenleyici barındırma ile pencere boyutlandırma, kapanış, kaynak arama ve tamsayı genişliği düzeltmeleri, Ürün Yöneticisi'nde parça türü değiştirme ve proje denetimindeki özel alan düzeltmesi.
- VokalEdit'in mevcut yerel Rust proje dönüştürücüsü korundu. Upstream de bu aralıkta Node.js dönüştürücüsünü yerel Rust ile değiştirdi, ancak VokalEdit'te zaten kendi yerel dönüştürücüsü ve testleri vardı; çakışmada VokalEdit uygulaması korundu ve kullanılmayan Node.js dosyaları kaldırıldı.
- Upstream otomatik güncelleyici ve etiket release iş akışı alınmadı. Güncelleyici RynthVX release ve kurulum dosyalarını gösteriyor; VokalEdit kendi zip/tar.gz release akışını kullanıyor. Bu 45 commit içinde lisans veya aktivasyon yaması yoktu.


- Türkçe vokal/fonem çalışmaları, ayrı piyano rulosu ve aranjman snap ayarları, GPU/Vulkan ve hesaplama cihazı ayarları, growl, sinirsel tuner, Linux ve macOS'ta şifreli Flat ses bankası çözme, ses bankası yükleme, Extract Notes, Hakkında sürüm gösterimi, çift dilli değişiklik kaydı, `build.yml` sürüm damgası ve v0.1.75 `+` bölme ile elle `-` uzatma düzeltmeleri yerinde kaldı.
- `build.yml` içindeki Cargo önbellek yolu `~/.cargo/git/db` olarak düzeltildi.


- Çakışmalarda VokalEdit tarafı korundu ve upstream düzeltmeleri çevresine eklendi. Yerel `cargo test --lib` 299 testin tamamını geçti; v0.1.75 telaffuz ve elle uzatma regresyon testleri dahil. Bulut Build Windows zip ve Linux tar.gz release paketlerini üretiyor.

## [v0.1.75] - 2026-12-25

Release: [v0.1.75](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.75)

- Help > About now shows the real release version (`v0.1.75` in the header pill, `0.1.75` in the Version row). The build workflow stamps `RELEASE_TAG` into `Cargo.toml` and `Cargo.lock` before building and fails if the version was not updated, so the About dialog stays in sync with releases.
- A `+` note after a single-syllable word with no whole syllable left splits the last syllable at its vowel, like SynthV Flat: the word keeps the phones up to and including the vowel and `+` receives the rest as a normal kind-0 note with its own phonemes. Open syllables fall back to a sustain, following `+` notes sustain, disconnected `+` still errors, and whole-syllable distribution for multi-syllable words is unchanged. Works for English, Turkish and all supported languages, dictionary entries, manual phonemes and X-SAMPA.
- Connected `-` and `+` markers inherit the language of the word before them, so a word with a note language override or dictionary language no longer leaves markers in the track language; fixes the red `!` on `+` and the silent/dropped manually typed `-` sustain.
- Manual phonemes are applied before marker distribution, so a word with manual/X-SAMPA phonemes splits at its vowel and an empty `-` note between manually typed notes stays a linked sustain.
- Regression tests through the real pronunciation path cover `always`, `-`, `+` (`ao` + `l w ey z`), closed last syllables (`heart`, `world`), whole-syllable words (`today`, `window`), open syllables (`see`, `do`), manual and X-SAMPA overrides, Turkish `ev`/`gel` with `+`, and a manually typed `always` (`ao`), `-`, `+` (`l w ey z`) score whose sustain is linked to the preceding note with audio records on all three notes.
- Yardım > Hakkında artık gerçek sürümü gösteriyor (başlıkta `v0.1.75`, Sürüm satırında `0.1.75`). Derleme iş akışı `RELEASE_TAG` değerini derlemeden önce `Cargo.toml` ve `Cargo.lock` dosyalarına yazıyor ve güncellenmezse hata veriyor.
- Tek heceli kelimeden sonra dağıtılacak bütün hece kalmadığında `+` notası son heceyi ünlüsünde bölüyor: kelime ünlüye kadar olan fonemleri tutuyor, `+` kalan kısmı kendi fonemleriyle normal tür 0 nota olarak alıyor. Açık heceler uzatmaya düşüyor, sonraki `+` notaları uzatıyor, bağlantısız `+` yine hata veriyor ve çok heceli kelimelerde bütün hece dağıtımı değişmiyor. İngilizce, Türkçe ve tüm desteklenen diller, sözlük girdileri, elle girilen fonemler ve X-SAMPA için çalışıyor.
- Bağlantılı `-` ve `+` işaretleri önlerindeki kelimenin dilini devralıyor; not dil geçersiz kılma veya sözlük dili farklı olduğunda işaretler parça dilinde kalmıyor, `+` üzerindeki kırmızı `!` ve elle fonem girilen sessiz/düşen `-` uzatması düzeltiliyor.
- Elle girilen fonemler işaret dağıtımından önce uygulanıyor; elle veya X-SAMPA fonemi girilen kelime ünlüsünde bölünüyor ve arada boş `-` notası bağlı uzatma olarak kalıyor.
- Gerçek telaffuz yoluyla regresyon testleri `always`, `-`, `+` (`ao` + `l w ey z`), kapalı son heceler (`heart`, `world`), bütün heceli kelimeler (`today`, `window`), açık heceler (`see`, `do`), elle ve X-SAMPA geçersiz kılmaları, `+` ile Türkçe `ev`/`gel` ve elle `always` (`ao`), `-`, `+` (`l w ey z`) notalarının önceki notaya bağlı uzatma ve üç notada da ses kaydı üretmesini kapsıyor.

## [v0.1.74] - 2026-12-24

Release: [v0.1.74](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.74)

- Encrypted Flat voicebanks (`.sfpk`, `.sfpks` and Flat bank folders) now decrypt and load on Linux and macOS, like on Windows, so an encrypted Kasane Teto AI 2 bank is loadable and Load Voice is enabled. Decryption uses pure-Rust AES-256-CBC with PKCS#7 padding and the same key and IV rules as the Windows bcrypt path. The "Convert encrypted Flat archives to the plaintext format before loading on this platform" error is removed; corrupt archives give a clear decryption error instead.
- Tests decode known AES-256-CBC ciphertext on every platform, including a full PKCS#7 padding block, malformed input and bad padding, and load an encrypted `.nofs` profile.
- Şifreli Flat ses bankaları (`.sfpk`, `.sfpks` ve Flat banka klasörleri) artık Windows'taki gibi Linux ve macOS'ta da şifresi çözülüp yükleniyor; şifreli Kasane Teto AI 2 bankası yüklenebilir oluyor ve Ses Yükle düğmesi etkinleşiyor. Şifre çözme, Windows bcrypt yoluyla aynı anahtar ve IV kurallarıyla saf Rust AES-256-CBC ve PKCS#7 dolgusu kullanıyor. "Convert encrypted Flat archives to the plaintext format before loading on this platform" hatası kaldırıldı; bozuk arşivler artık açık bir şifre çözme hatası veriyor.
- Testler bilinen AES-256-CBC şifreli metnini her platformda çözüyor; tam PKCS#7 dolgu bloğu, hatalı girdi ve bozuk dolgu ile şifreli bir `.nofs` profilinin yüklenmesini kapsıyor.

## [v0.1.73] - 2026-12-24

Release: [v0.1.73](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.73)

- Piano roll and arrangement snapping now have separate on/off toggles and separate grids. Piano roll offers 1/4 to 1/128 notes and 1/4 to 1/64 triplets (default 1/16). Arrangement offers Bar, 1/2 to 1/16 notes and triplets (default 1/4 note = one beat).
- Each pane uses its own grid for editing, paste, seeking, grid lines and rulers. The arrangement snap candidate order stays grid step, bar start, next bar. `Ctrl+G` uses the piano roll grid. Graph point snapping still uses its own preference.
- Old saved view states load with serde defaults; regression tests cover independent toggles/grids, custom-step candidate order, `Ctrl+G` grid and old saves.
- Piano roll ve aranjman snap ayarları artık ayrı açma/kapama düğmelerine ve ayrı grid'lere sahip. Piano roll 1/4-1/128 nota ve 1/4-1/64 üçleme sunar (varsayılan 1/16). Aranjman Bar, 1/2-1/16 nota ve üçleme sunar (varsayılan 1/4 nota = bir vuruş).
- Her panel düzenleme, yapıştırma, arama, grid çizgileri ve cetvel için kendi grid'ini kullanır. Aranjman snap aday sırası grid adımı, bar başı, sonraki bar olarak kalır. `Ctrl+G` piano roll grid'ini kullanır. Grafik noktası snap'i kendi tercihini kullanmaya devam eder.
- Eski kayıtlı görünüm durumları serde varsayılanlarıyla yüklenir; regresyon testleri bağımsız düğme/grid'leri, özel adımla aday sırasını, `Ctrl+G` grid'ini ve eski kayıtları kapsar.

## [v0.1.72] - 2026-12-24

Release: [v0.1.72](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.72)

- Turkish vocals: "-" and "+" continuation notes inherit the target language of the contiguous note before them, so "-" sustains the previous syllable and "+" receives the next syllables of the Turkish word without the red "!" or missing sound. A disconnected continuation note still reports a clear error.
- English and other languages: a "+" note with no syllable left after a single-syllable word (directly or through "-" notes) now sustains the previous syllable like "-" instead of failing with "The preceding lyrics have no syllable left to distribute". A "+" with no connected preceding word still errors; syllable splitting for words with syllables is unchanged.
- Regression tests cover the Turkish sequence `unutma`, `-`, `+`, `küçüğüm`, `-` and the English sequence `always`, `-`, `+`, `meant`, plus the disconnected "+" error case.
- Türkçe vokaller: "-" ve "+" devam notaları, bitişik önceki notanın hedef dilini devralır; "-" önceki heceyi uzatır, "+" Türkçe kelimenin sonraki hecelerini kırmızı "!" ve sessizlik olmadan alır. Bağlantısız bir devam notası yine açık hata verir.
- İngilizce ve diğer diller: tek heceli bir kelimeden sonra (doğrudan ya da "-" notalarından sonra) hecesi kalmayan "+" notası artık "The preceding lyrics have no syllable left to distribute" hatası vermek yerine "-" gibi önceki heceyi uzatır. Öncesinde bağlı kelime yoksa "+" yine hata verir; hecesi olan kelimelerin bölünmesi değişmez.
- Regresyon testleri Türkçe `unutma`, `-`, `+`, `küçüğüm`, `-` ve İngilizce `always`, `-`, `+`, `meant` dizilerini, ayrıca bağlantısız "+" hata durumunu kapsar.

## [v0.1.71] - 2026-12-24

Release: [v0.1.71](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.71)

- "Extract Notes from Audio" no longer hangs at "Detecting lyrics" at 90%. The phoneme decoder beam search now forces the end of note after 8 phones for one note and has a hard step limit. Pitch refinement, pitch quantization, post-processing and lyric detection log their start and end, and each acoustic chunk logs its time.
- The remaining time is recomputed from the real elapsed time and progress, so it no longer freezes at 0:02. The dialog shows the running stage name, plus **Running time** (mm:ss) next to **Remaining**, and the **Notes** counter updates live while notes are found.
- A regression test runs synthetic audio through the Accuracy preset with lyrics and checks that the run completes and reports live note counts.
- "Sesden Nota Çıkar" artık %90'da "Şarkı sözleri algılanıyor" aşamasında takılmıyor. Fonem çözücü ışın araması bir nota için 8 fonemden sonra nota sonunu zorlar ve kesin bir adım sınırı vardır. Perde iyileştirme, perde nicemleme, son işleme ve şarkı sözü algılama başlangıç ve bitişi günlüğe yazar; her akustik parça süresini günlüğe yazar.
- Kalan süre gerçek geçen süre ve ilerlemeden yeniden hesaplanır, artık 0:02'de donmaz. Pencere çalışan aşamanın adını, **Kalan** yanında **Geçen süre** (dd:ss) değerini gösterir; **Nota** sayacı notalar bulundukça canlı güncellenir.
- Bir regresyon testi sentetik sesi Doğruluk ön ayarı ve şarkı sözleriyle çalıştırır; çalışmanın bitmesini ve canlı nota sayılarını denetler.

## [v0.1.70] - 2026-12-23

Release: [v0.1.70](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.70)

- Turkish vocal support. The Language selector in the voice panel and the piano roll now has a separate **Türkçe** option next to the voicebank languages. Voicebanks and their language lists stay unchanged.
- Real Turkish lyrics with `a b c ç d e f g ğ h ı i j k l m n o ö p r s ş t u ü v y z`, plus uppercase letters (`İ`, `I`, `Ç`, `Ş`, `Ö`, `Ü`, `Ğ`). No manual phoneme entry is needed.
- Automatic Turkish pronunciation: lyrics are split into syllables with Turkish rules, looked up in the bundled 13,726-entry `TurkceTamlar.json` dictionary, and the universal phoneme sequence is mapped onto the voice's phoneme set. When a word or syllable is missing, VokalEdit uses the longest dictionary match inside the syllable, then letter-by-letter (all Turkish letters have single-letter entries).
- Automatic per-note language override, with the same rule order as `Turkce_Yap_3.0.js`: Japanese, English, Spanish, Mandarin Chinese or Cantonese is chosen for the note when needed. The UI keeps showing the Turkish lyric. If the voice does not support the preferred language, VokalEdit uses the voice's default or another supported language.
- The source phoneme tables `jp.json`, `en.json`, `es.json` and the original `Turkce_Yap_3.0.js` script are kept in `assets/turkish/` so the mapping can be audited.
- Tests cover the real words `merhaba`, `güzel`, `çiçek`, `şarkı` and `gözlerin`, including their syllables, phoneme output, uppercase Turkish letters, language override and fallback behavior.


- Synthesis itself is unchanged: the same GPU/CPU engine and vocoder run. Only the phonemes and the effective language passed for each note change.
- `güzel` selects Japanese because the JS rule order checks `el` before `ue`; `şarkı` selects Mandarin because `eu` matches before the `a` rule; `gözlerin` selects Japanese because `le` matches before `oe`.



- Türkçe vokal desteği. Ses panelindeki ve piyano rulosundaki Dil seçicisinde artık ses bankası dillerinin yanında ayrı bir **Türkçe** seçeneği var. Ses bankaları ve onların dil listeleri değişmedi.
- Gerçek Türkçe karakterlerle şarkı sözü: `a b c ç d e f g ğ h ı i j k l m n o ö p r s ş t u ü v y z` ve büyük harfler (`İ`, `I`, `Ç`, `Ş`, `Ö`, `Ü`, `Ğ`). Elle fonem girmek gerekmez.
- Otomatik Türkçe okuma: sözler Türkçe kurallarıyla hecelere bölünür, pakete gömülü 13.726 girişli `TurkceTamlar.json` sözlüğünde aranır ve evrensel fonem dizisi sesin fonem kümesine eşlenir. Kelime veya hece sözlükte yoksa VokalEdit hece içinde en uzun sözlük eşleşmesini, sonra harf harf okumayı kullanır (bütün Türkçe harflerin tek harflik girişi vardır).
- `Turkce_Yap_3.0.js` ile aynı kural sırasına sahip otomatik nota dili değiştirme: gerektiğinde nota için Japonca, İngilizce, İspanyolca, Çince (Mandarin) veya Kantonca seçilir. Arayüz Türkçe sözü göstermeye devam eder. Ses tercih edilen dili desteklemiyorsa VokalEdit sesin varsayılan dilini veya desteklenen başka bir dili kullanır.
- Kaynak fonem tabloları `jp.json`, `en.json`, `es.json` ve özgün `Turkce_Yap_3.0.js` betiği eşlemenin denetlenebilmesi için `assets/turkish/` altında durur.
- Testler gerçek `merhaba`, `güzel`, `çiçek`, `şarkı` ve `gözlerin` kelimelerini kapsar: heceler, fonem çıktısı, büyük Türkçe harfler, dil değiştirme ve yedek okuma davranışı.


- Sentezin kendisi değişmedi: aynı GPU/CPU motoru ve vocoder çalışır. Yalnızca her nota için verilen fonemler ve etkin dil değişir.
- `güzel` Japonca seçer, çünkü JS kural sırası `ue` öncesinde `el` arar; `şarkı` Mandarin seçer, çünkü `a` kuralından önce `eu` eşleşir; `gözlerin` Japonca seçer, çünkü `oe` öncesinde `le` eşleşir.

## [v0.1.69] - 2026-12-23

Release: [v0.1.69](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.69)

- Voicebank loading: `.sfpk` packages that carry a ZIP64 end-of-central-directory record before the regular EOCD (SynthV Flat bundles and standalone packages) now open and install. If the computed prefix or central-directory position is wrong, the reader finds the central directory directly instead of rejecting the package. Real ZIP64 entries over 4 GB still give a clear error.
- Version and metadata checks no longer block real Flat reuploads. A package version mismatch, a wrong package version number, or an unsupported availability flag now shows a warning in the install result and the voicebank is still installed.
- The install result banner has a **Clear** button. When there are several failures, one summary line shows the count and the full error list stays collapsed.


- `CHANGELOG.md` lists every release. The release workflow inserts the new version from `RELEASE_NOTES.md` and links to the GitHub release. A Turkish translation of the release notes is below.



- Ses bankası yükleme: normal EOCD'den önce ZIP64 uç kayıt bloğu taşıyan `.sfpk` paketleri (SynthV Flat paketleri ve tek dosyalar) artık açılıyor ve kuruluyor. Hesaplanan önek veya merkezi dizin konumu tutmazsa okuyucu paketi reddetmek yerine merkezi dizini doğrudan bulur. 4 GB üstündeki gerçek ZIP64 girdileri yine açık bir hata verir.
- Sürüm ve üst veri kontrolleri gerçek Flat yeniden yüklemelerini artık engellemez. Paket sürümü uyuşmazlığı, yanlış paket sürüm numarası veya desteklenmeyen uygunluk işareti kurulum sonucunda uyarı olarak gösterilir ve ses bankası yine kurulur.
- Kurulum sonuç şeridinde **Clear** düğmesi var. Çok hata olduğunda tek satır sayı özeti gösterilir, tam hata listesi katlanmış kalır.


- `CHANGELOG.md` her sürümü listeler. Release iş akışı yeni sürümü `RELEASE_NOTES.md` dosyasından ekler ve GitHub release bağlantısını verir.

## [v0.1.68] - 2026-12-23

Release: [v0.1.68](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.68)

### Eklendi

- "Load voicebank" paket seçicisi `.zip` dosyalarını da kabul eder.
- ZIP imzasıyla arşiv tanıma, tek `.sfpk` bankası, `.zip` arşivi ve çoklu bankalı `.sfpks` paketi için testler (küçük üretilmiş fixture arşivleriyle).
- `.svpk`, `.sfpk`, `.sfpks`, `.zip` ve hazır ses bankası klasörü kurulumu; ses listesi yeniden başlatmadan yenilenir.

### Değişti

- Paket tanıma uzantıya değil ZIP imzasına bakar; farklı uzantılı arşivler de açılır.
- Birden fazla ses bankası kökü olan ve `.sfpk`/`.svpk` ya da ZIP imzası içeren arşivler uzantıdan bağımsız olarak çoklu banka paketi sayılır; paketteki tüm bankalar kurulur.
- Build workflow: `[no-release]` etiketli commit'ler artık release oluşturmaz.

### Düzeltildi

- Paket seçici filtresi ve etiketi `.zip` dosyalarını göstermiyordu.

## [v0.1.67] - 2026-12-22

Release: [v0.1.67](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.67)

### Değişti

- Arka plan render oynatma sırasında sürer; oynatma istekleri öncelik alır, render kaldığı yerden devam eder ve biten bölgeler önbellekte kalır.
- Bağımsız nota grupları birden fazla işçiyle paralel render edilir.
- Render sırasında tek ve kararlı bir durum satırı gösterilir.
- Modeller iş boyunca yüklü kalır; ses oluşturucu modeli yüklenen ses başına bir kez hazırlanır.
- Oynatma tamponu 8 bloğa çıkarıldı; sentez iş parçacıkları bir CPU çekirdeğini boş bırakır; eksik oynatma blokları atlanır.
- Neural Engine Tuner kararlı hale geldi; yazılım Vulkan adaptörleri hiç ölçülmez ve seçilmez.

## [v0.1.66] - 2026-12-21

Release: [v0.1.66](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.66)

### Eklendi

- "Extract Notes from Audio" sırasında notalar piyano rulosuna canlı akar; ilerleme çubuğu, aşama, nota sayısı, kalan süre ve İptal düğmesi vardır.
- Fast / Balanced / Accurate doğruluk ön ayarları.
- `VOKALEDIT_AUDIO2SCORE_DIR` ile model klasörü ayarlanabilir.

### Değişti

- Nota çıkarma hızlandı: pYIN perde takibi, FFT/mel girişi, akustik geçiş ve perde iyileştirme tüm CPU çekirdeklerini kullanır; GRU katmanları GPU'da çalışır.
- Doğruluk son işlemleri eklendi: vibrato/portamento aykırılarını yok sayan perde tahmini, yarım ton yuvarlama, küçük parça birleştirme ve hafif titreme yumuşatma.
- Loglama: her satır stderr'e ve `<config>/RynthV/logs/vokaledit.log` dosyasına yazılır; nota çıkarma aşamaları ve süreler kaydedilir.

## [v0.1.65] - 2026-12-20

Release: [v0.1.65](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.65)

### Eklendi

- Ses bankası paket ayrıştırma, kurulum altyapısı ve "Install Voicebank" akışı (`.svpk`, `.sfpk`, `.sfpks`).
- 66,634 iş grubundan oluşan uzun not regresyon testi ve tüm GPU kernel'leri için dağıtım planı testleri.

### Düzeltildi

- Uzun notlarda GPU sentez paniği giderildi: kernel'ler adaptörün iş grubu sınırına göre döşenir; hiçbir gönderim 65535 iş grubunu geçmez.
- Sınırlı 1D/2D/3D ızgara tüm GPU kernel'lerine uygulandı; sınır yetmediğinde CPU yedeği korunur.

## [v0.1.56] - 2026-12-20

Release: [v0.1.56](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.56)

### Eklendi

- Yuvarlak ve keskin nota şekilleri; köşe değerleri ayarlanabilir.

## [v0.1.54] - 2026-12-20

Release: [v0.1.54](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.54)

### Eklendi

- Yardım menüsünde Neural Engine Tuner ve motor ayar kontrolleri.
- GPU yetenekleri, birleşik unary zincir ve ayarlanmış kernel profilleri.
- Benchmark'ta önce/sonra sentez ve render süreleri ile aşama zamanlamaları.
- GPU arka uç testleri.

### Değişti

- Arka plan render planları ses hazır olunca dağıtılır; render sırasında "Rendering" durumu görünür ve Power Save modunda hız sınırlanır.

## [v0.1.40] - 2026-12-19

Release: [v0.1.40](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.40)

### Değişti

- Proje dönüştürücüleri yerel Rust'a taşındı; içe ve dışa aktarma yerel dönüştürücülere bağlandı.
- Desteklenen biçimler: VSQX, VSQ, CCS, S5P, VPR, MusicXML, UST, USTX, PPSF, DV ve TSSLN.

### Düzeltildi

- Yerel ZIP yazıcısının başlıkları düzeltildi.

## [v0.1.38] - 2026-12-18

Release: [v0.1.38](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.38)

### Düzeltildi

- Growl ayarı render edilen sesi duyulur şekilde bozar.

### Değişti

- Artımlı sentez modülü dışa aktarılır.

## [v0.1.36] - 2026-12-18

Release: [v0.1.36](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.36)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android başlangıç düzeltmesi.

## [v0.1.35] - 2026-12-18

Release: [v0.1.35](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.35)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android test iş akışı düzeltmesi.

## [v0.1.34] - 2026-12-18

Release: [v0.1.34](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.34)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android GLES varsayılanı ve emülatör testi.

## [v0.1.33] - 2026-12-18

Release: [v0.1.33](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.33)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android emülatör testi.

## [v0.1.32] - 2026-12-18

Release: [v0.1.32](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.32)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android CI kurulumu.

## [v0.1.31] - 2026-12-18

Release: [v0.1.31](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.31)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android portu ve CI.

## [v0.1.29] - 2026-12-17

Release: [v0.1.29](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.29)

### Eklendi

- Toplu timbre/vokoder işlem hattı, ortak model klasörü, nota şekilleri ve temalar.

### Düzeltildi

- Yeni yerleşik tema renklerine `#` ön eki eklendi.

## [v0.1.28] - 2026-12-17

Release: [v0.1.28](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.28)

### Düzeltildi

- Benchmark'ta istatistik toplama açıkken işlem süreleri her zaman kaydedilir.

## [v0.1.27] - 2026-12-17

Release: [v0.1.27](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.27)

### Düzeltildi

- Her GPU işlem hattı kendi WGSL giriş noktasına bağlanır.

## [v0.1.26] - 2026-12-17

Release: [v0.1.26](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.26)

### Değişti

- GPU test ve benchmark raporu commit yorumu olarak da paylaşılır.

## [v0.1.25] - 2026-12-17

Release: [v0.1.25](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.25)

### Değişti

- GPU test özeti ve benchmark JSON raporu inceleme için bir paste'e yayınlanır.

## [v0.1.24] - 2026-12-17

Release: [v0.1.24](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.24)

### Eklendi

- Cihazda kalan GPU zincirleri, activation/norm/pool/embedding/attention kernel'leri ve yerleşik sentez benchmark'ı.
- Linux CI derlemelerinde sentez benchmark'ı çalışır.

## [v0.1.23] - 2026-12-17

Release: [v0.1.23](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.23)

### Düzeltildi

- GRU gizli durumu workgroup belleğinde tutulur; DX12 bariyerleri doğru sırayı verir.

## [v0.1.19] - 2026-12-16

Release: [v0.1.19](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.19)

- Doğrulanabilir kullanıcı değişikliği yok; Build akışı düzenlemesi.

## [v0.1.18] - 2026-12-16

Release: [v0.1.18](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.18)

### Düzeltildi

- GRU gölgelendiricisindeki ayrılmış WGSL adı yeniden adlandırıldı.

## [v0.1.17] - 2026-12-16

Release: [v0.1.17](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.17)

- Doğrulanabilir yeni değişiklik yok; GPU motoru v2 yama parçaları.

## [v0.1.16] - 2026-12-16

Release: [v0.1.16](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.16)

### Değişti

- GPU motoru v2: döşenmiş GEMM, GPU conv/transposed conv/GRU, tampon yeniden kullanımı ve zamanlama günlüğü.
- Linux CI'da yazılım Vulkan kurulur.

## [v0.1.15] - 2026-12-15

Release: [v0.1.15](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.15)

### Değişti

- README, sentez motorunun GPU hesaplama yolunu anlatır.

## [v0.1.14] - 2026-12-15

Release: [v0.1.14](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.14)

### Değişti

- GPU affine gönderimi motora bağlandı ve Compute Device tercihiyle sürülür.

## [v0.1.12] - 2026-12-15

Release: [v0.1.12](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.12)

- Doğrulanabilir kullanıcı değişikliği yok; GPU motoru yama iş akışı.

## [v0.1.11] - 2026-12-15

Release: [v0.1.11](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.11)

### Eklendi

- GPU motoru modülü: wgpu compute affine gönderimi ve CPU yedeği.

## [v0.1.10] - 2026-12-15

Release: [v0.1.10](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.10)

### Eklendi

- wgpu compute arka uç modülü ve motor affine katmanları için GEMM gölgelendiricisi.

## [v0.1.9] - 2026-12-16

Release: [v0.1.9](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.9)

### Eklendi

- Hesaplama aygıtı seçimi, render hızı ön ayarı, otomatik kayıt kurtarma akışı, son dosya sınırı 10 ve pencere durumu kaydı.

## [v0.1.8] - 2026-12-15

Release: [v0.1.8](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.8)

- Doğrulanabilir yeni değişiklik yok; QoL yama işi çalıştı.

## [v0.1.7] - 2026-12-15

Release: [v0.1.7](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.7)

- Doğrulanabilir yeni değişiklik yok; QoL kurtarma modülü hazırlandı.

## [v0.1.6] - 2026-12-15

Release: [v0.1.6](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.6)

### Eklendi

- Hesaplama aygıtı seçimi, render hızı ön ayarı ve pencere durumu tercihi tipleri.

## [v0.1.5] - 2026-12-15

Release: [v0.1.5](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.5)

### Değişti

- README ortalanmış başlık, rozetler, hızlı bağlantılar ve bölüm düzeniyle yenilendi.

## [v0.1.4] - 2026-12-15

Release: [v0.1.4](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.4)

### Eklendi

- İlk Windows x64 ve Linux x64 bulut derlemesi; Windows zip ve Linux tar.gz yayınlandı.

### Değişti

- Model gerektiren audio2score testleri model yoksa atlanır; paket adı `vokaledit` olarak yenilendi.
