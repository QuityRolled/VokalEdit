## English

### Fixed

- "Extract Notes from Audio" no longer hangs at "Detecting lyrics" at 90%. The phoneme decoder used a beam search with no limit on phones per note. When the "end of note" token fell below the pruning margin, a beam could keep emitting phones forever. The decoder now forces the end of note after 8 phones for one note, also adds a hard step limit, and logs the limit if it is reached.
- The accuracy presets always finish or stop with a clear error. Pitch refinement, pitch quantization, post-processing and lyric detection write their start and end to the log file, and the log shows each acoustic chunk with its time. A slow stage is now easy to find in the log.
- The remaining time no longer freezes at 0:02. It is recomputed from the real elapsed time and the current progress, so it moves while a long stage runs and updates when a stage advances. The dialog also shows the running stage name.

### Added

- The Extract Notes dialog now shows **Running time** next to **Remaining**. Both use mm:ss and tick while the run is active.
- The **Notes** counter now updates live as notes are found. It shows the real count during pitch refinement, pitch quantization and lyric detection, and the piano roll preview shows the notes while the run is still going.

### Notes

- A regression test runs synthetic audio through the Accuracy preset with lyrics enabled and checks that the run completes, reports live note counts and ends at 100%. The test runs when the audio2score model is present and skips otherwise, like the other model tests.

## Türkçe

### Düzeltildi

- "Sesden Nota Çıkar" artık %90'da "Şarkı sözleri algılanıyor" aşamasında takılmıyor. Fonem çözücü, nota başına fonem sayısına sınır koymayan bir ışın araması (beam search) kullanıyordu. "Nota sonu" simgesi eleme sınırının altına düştüğünde bir ışın sonsuza kadar fonem üretmeye devam edebiliyordu. Çözücü artık bir nota için 8 fonemden sonra nota sonunu zorlar, ayrıca kesin bir adım sınırı koyar ve sınıra ulaşırsa bunu günlüğe yazar.
- Doğruluk ön ayarları artık her zaman biter ya da açık bir hatayla durur. Perde iyileştirme, perde nicemleme, son işleme ve şarkı sözü algılama aşamaları günlük dosyasına başlangıç ve bitiş yazar; günlük her akustik parçayı süresiyle gösterir. Yavaş bir aşama artık günlükte kolayca bulunur.
- Kalan süre artık 0:02'de donmuyor. Gerçek geçen süre ve güncel ilerlemeden yeniden hesaplanır; uzun bir aşama sürerken ilerler ve aşama ilerlediğinde güncellenir. Pencere çalışan aşamanın adını da gösterir.

### Eklendi

- Nota Çıkarma penceresi artık **Kalan** sürenin yanında **Geçen süre** değerini gösterir. İkisi de dd:ss biçimindedir ve çalışma sırasında canlı sayar.
- **Nota** sayacı artık notalar bulundukça canlı güncellenir. Perde iyileştirme, perde nicemleme ve şarkı sözü algılama sırasında gerçek sayıyı gösterir; piyano rulosu önizlemesi de çalışma sürerken notaları gösterir.

### Notlar

- Bir regresyon testi sentetik sesi Doğruluk ön ayarı ve şarkı sözleri açık olarak çalıştırır; çalışmanın bitmesini, canlı nota sayılarının bildirilmesini ve %100 ile sonlanmasını denetler. Test audio2score modeli varken çalışır, yoksa diğer model testleri gibi atlanır.
