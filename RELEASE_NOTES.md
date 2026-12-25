## English

### Turkish automatic pronunciation quality pass

- Added a context-aware Turkish pronunciation post-pass on top of the existing `TurkceTamlar.json` syllable table and heceleme split, so table keys and syllable boundaries stay compatible while the output follows Turkish rules.
- Schwa after m, n, l, r: automatic short `e`/`ae` after a sonorant before a consonant or at word end, based on the surrounding letters and the next token, without doubling when the table already has it (for example merhaba, kalp, deniz, türk, metin, şarkı).
- Yumuşak ğ is never a plosive: it becomes a glide between front/back vowels, lengthens the preceding vowel at word end or before a consonant, and drops cleanly after a consonant (değil, yağmur, ağaç, küçüğüm, oğlum).
- k/g glottal context and velar n: k adjacent to k/g becomes a glottal stop (`cl`), and n before k/g becomes `ng` including önce (denk, sanki, renk, banka, önce).
- Voicing and ulama: word-final p/t/ç voice before a vowel at the start of the next word (also across contiguous notes), while word-final or pre-consonant positions stay voiceless; de/da alternates to te/ta after a voiceless word (kitap aldım, kitap de, araba de).
- Open vs closed e: e+r uses open `æ` by default for unknown words, with a per-word exception map instead of a blanket first-syllable rule (ben, sen, kel, bel, del, her, yer, der are open; el, en, kendi, şemşiye, kalem, annem use plain e), plus second-syllable exceptions.
- Continuation notes: `-` sustain stays unchanged and `+` splits keep the same Turkish rules without dropping or doubling schwa; the contiguous sequence "unutma", "-", "+", "küçüğüm", "-" and the English "always", "-", "+", "meant" still resolve with no row errors.
- Added table-driven regression tests for all listed words and both continuation sequences. `cargo test --locked --lib` passes all 306 tests.

## Türkçe

### Türkçe otomatik telaffuz kalite geçişi

- Mevcut `TurkceTamlar.json` hece tablosu ve heceleme bölünmesinin üzerine bağlam duyarlı bir Türkçe telaffuz son işlemi eklendi; böylece tablo anahtarları ve hece sınırları uyumlu kalırken çıktı Türkçe kurallara uyar.
- m, n, l, r sonrası schwa: bu ünsüzlerden sonra ünsüz veya kelime sonu geldiğinde otomatik kısa `e`/`ae` eklenir; önceki/sonraki harf ve sonraki token kontrol edilir, tablo zaten içeriyorsa iki kez eklenmez (merhaba, kalp, deniz, türk, metin, şarkı).
- Yumuşak ğ hiçbir zaman patlamalı değildir: farklı ünlüler arasında kayıcı olur, kelime sonunda veya ünsüzden önce önceki ünlüyü uzatır, ünsüzden sonra temiz biçimde düşer (değil, yağmur, ağaç, küçüğüm, oğlum).
- k/g gırtlak bağlamı ve damaksıl n: k yanında k/g varsa gırtlak duraklaması (`cl`) kullanılır; n, k/g öncesinde `ng` olur, önce dahil (denk, sanki, renk, banka, önce).
- Seslenme ve ulama: kelime sonundaki p/t/ç, sonraki kelime ünlüyle başlıyorsa yumuşar (bitişik notlarda da); kelime sonu veya ünsüz öncesinde sert kalır; de/da, sert ünsüzlü kelimeden sonra te/ta olur (kitap aldım, kitap de, araba de).
- Açık ve kapalı e: bilinmeyen kelimelerde e+r varsayılan olarak açık `æ` olur; genel bir ilk hece kuralı yerine kelime bazlı istisna haritası kullanılır (ben, sen, kel, bel, del, her, yer, der açık; el, en, kendi, şemşiye, kalem, annem düz e), ikinci hece istisnaları dahil.
- Devam notaları: `-` uzatma değişmeden korunur; `+` bölmeleri aynı Türkçe kuralları sürdürür ve schwa düşmez ya da iki kez eklenmez; bitişik "unutma", "-", "+", "küçüğüm", "-" ve İngilizce "always", "-", "+", "meant" dizileri satır hatası olmadan çözülmeye devam eder.
- Listelenen tüm kelimeler ve iki devam dizisi için tablo tabanlı regresyon testleri eklendi. `cargo test --locked --lib` 306 testin tamamını geçer.
