## English

### Fixed

- Turkish vocals: "-" and "+" continuation notes work again. A continuation note now inherits the target language of the note before it when it is placed directly after that note. Because the note language now matches, "-" holds the previous syllable and "+" receives the next syllables of the Turkish word instead of showing a red "!" with no sound. A note that is not placed directly after a note still shows a clear error.
- English (and other languages): a "+" note after a single-syllable word, directly or after "-" notes, no longer shows a red "!" with "The preceding lyrics have no syllable left to distribute". When the word has no syllable left for "+", the note now continues the previous syllable like "-", so it renders and sounds the way SynthV Flat does. A "+" with no connected word before it still shows an error. Words that still have syllables keep splitting the same way as before.

### Tests

- New regression tests cover the Turkish sequence `unutma`, `-`, `+`, `küçüğüm`, `-` (no row errors, `-` rows sustain, `+` gets the next syllables) and the English sequence `always`, `-`, `+`, `meant` (`+` has no error and continues the word). A separate test checks that a disconnected `+` still errors.

## Türkçe

### Düzeltildi

- Türkçe vokaller: "-" ve "+" devam notaları yeniden çalışıyor. Bir devam notası, hemen önceki notanın hedef dilini artık devralıyor. Nota dilleri eşleştiği için "-" önceki heceyi tutuyor ve "+" Türkçe kelimenin sonraki hecelerini alıyor; kırmızı "!" ve sessizlik olmuyor. Hemen önceki notaya bitişik olmayan bir devam notası yine açık bir hata gösteriyor.
- İngilizce (ve diğer diller): tek heceli bir kelimeden sonra, doğrudan ya da "-" notalarından sonra gelen "+" notası artık "The preceding lyrics have no syllable left to distribute" hatasıyla kırmızı "!" göstermiyor. Kelimede "+" için hece kalmadığında nota, SynthV Flat'te olduğu gibi önceki heceyi "-" gibi uzatıyor; böylece çalışıyor ve ses çıkarıyor. Öncesinde bağlı bir kelime yoksa "+" yine hata gösteriyor. Hâlâ hecesi olan kelimeler eskisi gibi bölünmeye devam ediyor.

### Testler

- Yeni regresyon testleri Türkçe `unutma`, `-`, `+`, `küçüğüm`, `-` dizisini (satır hatası yok, `-` satırları uzatma, `+` sonraki heceleri alıyor) ve İngilizce `always`, `-`, `+`, `meant` dizisini (`+` hatasız ve kelimeyi sürdürüyor) kapsıyor. Ayrı bir test, bağlantısız bir "+" notanın hâlâ hata verdiğini denetliyor.
