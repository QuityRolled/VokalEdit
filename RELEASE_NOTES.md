## English

### Fix Flat voicebank updates and stuck renders

- `.sfpks` bundles now merge into an existing voicebank folder file by file: missing files are added, package files replace older copies, and other files are kept. A partial update such as a history bundle no longer removes models that only exist in the latest bundle.
- Installing the same folder name with a different voicebank is refused. The error lists the conflicting files with full paths and the bank names. Shared model extraction now updates compatible models from the package instead of keeping an older copy.
- "Selected Flat model has conflicting source files" now lists every conflicting model path with full paths and every searched folder.
- Render preparation no longer fills the whole compute pool for every voice, so vocoder batches get CPU time and the first audio can appear. Preparation, vocoder startup and worker failures now show the voice name, version and model path in the UI and diagnostics log. A stalled render now fails with a clear timeout error instead of staying on "Rendering" forever.
- Added tests for two `.sfpks` bundles installed in sequence (latest then history), conflicting voicebank installs, verbose Flat model conflicts and non-silent rendered PCM output. All fixes are covered by tests on Linux and Windows.

## Türkçe

### Flat ses bankası güncellemeleri ve takılan render düzeltildi

- `.sfpks` paketleri artık mevcut ses bankası klasörüne dosya bazlı birleştirilir: eksik dosyalar eklenir, paket dosyaları eski kopyaların üzerine yazılır, diğer dosyalar korunur. History paketi gibi kısmi bir güncelleme, yalnız latest pakette bulunan modelleri artık silmez.
- Aynı klasör adına farklı bir ses bankası kurulması reddedilir. Hata, çakışan dosyaların tam yollarını ve banka adlarını yazar. Paylaşılan model çıkarma işlemi uyumlu modelleri eski kopyayı tutmak yerine paketten günceller.
- "Selected Flat model has conflicting source files" hatası artık çakışan tüm model dosyalarının tam yollarını ve taranan tüm klasörleri listeler.
- Render hazırlığı artık her ses için tüm hesaplama havuzunu doldurmaz; vocoder partileri CPU zamanı alır ve ilk ses daha erken çıkabilir. Hazırlık, vocoder başlatma ve worker hataları artık ses adını, sürümünü ve model yolunu UI'da ve tanılama günlüğünde gösterir. İlerlemeyen render "Rendering" yazısında sonsuza kadar kalmak yerine açık bir zaman aşımı hatası verir.
- Arka arkaya iki `.sfpks` paketi (latest ve history), çakışan ses bankası kurulumu, ayrıntılı Flat model çakışma hatası ve sessiz olmayan render PCM çıktısı için testler eklendi. Tüm düzeltmeler Linux ve Windows'ta testlerle doğrulanır.
