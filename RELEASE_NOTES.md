## English

### GAME audio-to-note engine and engine comparison

- Extract Notes from Audio now has an Engine choice: SynthV audio2score stays the default and works as before, and GAME (openvpi/GAME, MIT) is the second engine. The choice, the GAME model size and the note presence threshold are saved in preferences.
- GAME inference runs in native Rust with ONNX Runtime behind the optional `game-onnx` cargo feature. Release builds and CI enable it on Linux and Windows. Builds without the feature still compile and keep the SynthV path.
- GAME models are not embedded in the app or the release files. Pick Small (about 44 MB), Medium (about 180 MB) or Large (about 345 MB) in the dialog and press Download GAME models. The zip downloads from the openvpi/GAME v1.0.3 GitHub release to the models folder, checks its SHA-256, extracts it into a staging folder and moves it into place. Download progress, cancel and errors show in the dialog.
- The GAME path follows the upstream pipeline: 44.1 kHz mono input, encoder, 8-step segmenter, bd2dur and estimator, with note presence threshold 0.2 by default, 50 ms boundary cleanup and optional pitch transfer.
- New Compare engines button runs both engines on the same selected audio clip and opens an Engine Comparison report: note count, average note length, starts more than 50 ms apart, pitches more than 50 cents apart, and time for each engine. The project does not change until you press Apply SynthV result or Apply GAME result. The dialog also has Cancel and Close.
- The existing SynthV audio2score path, preview and note insertion code is unchanged when SynthV is selected.
- New texts have Turkish translations. Unit tests cover model variants and checksums, config parsing, frame timing, pitch rounding, score building, comparison rules, zip install paths and the feature-off error. Tests do not need a GPU, a display, model files or network access.
- No Android files were changed. No model bytes are in any release asset.

## Türkçe

### GAME sesden nota motoru ve motor karşılaştırması

- Extract Notes from Audio penceresinde artık Motor seçimi var: SynthV audio2score varsayılan olarak aynı şekilde çalışır, GAME (openvpi/GAME, MIT) ikinci motordur. Motor seçimi, GAME model boyutu ve nota varlık eşiği tercihlerde saklanır.
- GAME çıkarımı, opsiyonel `game-onnx` cargo özelliği arkasında ONNX Runtime ile saf Rust içinde çalışır. Sürüm derlemeleri ve CI bunu Linux ve Windows'ta açar. Özellik olmadan derleme de çalışır ve SynthV yolunu korur.
- GAME modelleri uygulamaya veya sürüm dosyalarına gömülü değildir. Pencerede Küçük (yaklaşık 44 MB), Orta (yaklaşık 180 MB) veya Büyük (yaklaşık 345 MB) seçip GAME modellerini indir düğmesine basın. Zip, openvpi/GAME v1.0.3 GitHub sürümünden models klasörüne indirilir, SHA-256 değeri doğrulanır, geçici klasöre çıkarılır ve yerine taşınır. İndirme ilerlemesi, iptal ve hatalar pencerede görünür.
- GAME yolu üst kaynaktaki akışı izler: 44.1 kHz mono ses, kodlayıcı, 8 adımlı bölümleyici, bd2dur ve tahminleyici; varsayılan nota varlık eşiği 0.2, 50 ms sınır temizliği ve isteğe bağlı perde aktarımı.
- Yeni Motorları karşılaştır düğmesi iki motoru aynı seçili ses parçasında çalıştırır ve Motor Karşılaştırması raporunu açar: nota sayısı, ortalama nota uzunluğu, 50 ms'den fazla sapan başlangıçlar, 50 cent'den fazla sapan perdeler ve her motorun süresi. SynthV sonucunu uygula veya GAME sonucunu uygula düğmesine basana kadar proje değişmez. Pencerede İptal ve Kapat da vardır.
- SynthV seçiliyken mevcut SynthV audio2score yolu, önizleme ve nota ekleme kodu değişmez.
- Yeni metinlerin Türkçe çevirileri eklendi. Birim testler model boyutlarını ve sağlama toplamlarını, yapılandırma ayrıştırmayı, kare zamanlamasını, perde yuvarlamayı, nota oluşturmayı, karşılaştırma kurallarını, zip kurulum yollarını ve özellik kapalıyken hatayı kapsar. Testler GPU, ekran, model dosyası veya internet gerektirmez.
- Android dosyalarına dokunulmadı. Hiçbir sürüm dosyasında model verisi yoktur.
