## English

### Fixed

- Help > About now shows the real build version (for example `v0.1.75` in the header pill and `0.1.75` in the Version row). The release workflow now stamps `RELEASE_TAG` into `Cargo.toml` and `Cargo.lock` before building and fails if the version line was not updated, so About can no longer drift from the release.
- A `+` note after a single-syllable word with no whole syllable left now splits the last syllable at its vowel, like SynthV Flat. The word note keeps the phones up to and including the vowel (`ao` for `always`), and the `+` note receives the rest (`l w ey z`) as a normal note with its own phonemes. Open syllables (`do`, `see`) still fall back to a sustain, following `+` notes sustain, a disconnected `+` still reports an error, and multi-syllable whole-syllable distribution stays unchanged. This works for English, Turkish and all other supported languages, dictionary entries, manual phonemes and X-SAMPA phones.
- Lyric markers `-` and `+` now inherit the language of the connected word before them. Previously, when a word used a note language override (or dictionary language) different from the track default, the markers stayed in the track language, so `+` showed a red `!` with no phonemes and a manually typed `-` sustain was dropped as a rest. Now `always`, `-`, `+` connects correctly and the `-` note sustains the previous vowel with sound.
- Manually typed phonemes now go through marker distribution too: a word with manual or X-SAMPA phonemes splits after its vowel correctly, and an empty `-` note between manually typed notes remains a linked sustain that extends the previous note instead of staying silent.

### Tests

- New regression tests run the real English pronunciation path with a real lyric frontend, validation and a phone table: `always`, `-`, `+` (ends with `+`) gives `["ao"]` on the word and a kind-0 `["l","w","ey","z"]` on `+`; `heart +` and `world +` split at their own vowels; `today +` and `window +` keep whole-syllable distribution; `see +` / `do +` fall back to sustain with no error; manual phonemes and X-SAMPA phonemes split the same way; Turkish `ev +` and `gel +` split after the Turkish vowel; and a manual `always` (`ao`), `-`, `+` (`l w ey z`) score prepares with the `-` sustain linked to the preceding note and non-empty audio records for all three notes.

## Türkçe

### Düzeltildi

- Yardım > Hakkında artık gerçek derleme sürümünü gösteriyor (örneğin başlıkta `v0.1.75`, Sürüm satırında `0.1.75`). Release iş akışı artık derlemeden önce `RELEASE_TAG` değerini `Cargo.toml` ve `Cargo.lock` dosyalarına yazıyor ve sürüm satırı güncellenmediyse hata veriyor; böylece Hakkında ekranı sürümden kopamıyor.
- Tek heceli bir kelimeden sonra dağıtılacak bütün hece kalmadığında `+` notası artık son heceyi ünlü harfinde bölüyor, tıpkı SynthV Flat gibi. Kelime notası ünlüye kadar olan fonemleri (`always` için `ao`) tutuyor, `+` notası kalan kısmı (`l w ey z`) kendi fonemleriyle normal bir nota olarak alıyor. Açık heceler (`do`, `see`) eskisi gibi uzatmaya düşüyor, sonraki `+` notaları uzatıyor, bağlantısız `+` yine hata veriyor ve çok heceli kelimelerde bütün hece dağıtımı değişmiyor. Bu İngilizce, Türkçe ve desteklenen tüm diller, sözlük girdileri, elle girilen fonemler ve X-SAMPA fonemleri için çalışıyor.
- Şarkı sözü işaretleri `-` ve `+` artık önlerindeki bağlantılı kelimenin dilini devralıyor. Önceden not dil geçersiz kılma (veya sözlük dili) parça varsayılanından farklıysa işaretler parça dilinde kalıyordu; bu yüzden `+` fonemsiz kırmızı `!` gösteriyor ve elle fonem girilen `-` uzatması boş nota olarak düşüyordu. Artık `always`, `-`, `+` doğru bağlanıyor ve `-` notası önceki ünlüyü sesle uzatıyor.
- Elle girilen fonemler de artık işaret dağıtımından geçiyor: elle veya X-SAMPA fonemi girilen kelime ünlüsünde doğru bölünüyor ve elle girilen notalar arasındaki boş `-` notası bağlı bir uzatma olarak kalıp sessiz kalmak yerine önceki notayı uzatıyor.

### Testler

- Yeni regresyon testleri gerçek İngilizce telaffuz yolunu gerçek şarkı sözü ön yüzü, doğrulama ve fonem tablosuyla çalıştırıyor: `always`, `-`, `+` (`+` ile bitiyor) kelimede `["ao"]`, `+` notasında tür 0 `["l","w","ey","z"]` veriyor; `heart +` ve `world +` kendi ünlülerinde bölünüyor; `today +` ve `window +` bütün hece dağıtımını koruyor; `see +` / `do +` hatasız uzatmaya düşüyor; elle girilen ve X-SAMPA fonemleri aynı şekilde bölünüyor; Türkçe `ev +` ve `gel +` Türkçe ünlüden sonra bölünüyor; elle `always` (`ao`), `-`, `+` (`l w ey z`) notaları hazırlandığında `-` uzatması önceki notaya bağlanıyor ve üç notanın da ses kayıtları boş olmuyor.
