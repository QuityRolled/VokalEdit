## English

### Added

- Turkish vocal support. The Language selector in the voice panel and the piano roll now has a separate **Türkçe** option next to the voicebank languages. Voicebanks and their language lists stay unchanged.
- Real Turkish lyrics with `a b c ç d e f g ğ h ı i j k l m n o ö p r s ş t u ü v y z`, plus uppercase letters (`İ`, `I`, `Ç`, `Ş`, `Ö`, `Ü`, `Ğ`). No manual phoneme entry is needed.
- Automatic Turkish pronunciation: lyrics are split into syllables with Turkish rules, looked up in the bundled 13,726-entry `TurkceTamlar.json` dictionary, and the universal phoneme sequence is mapped onto the voice's phoneme set. When a word or syllable is missing, VokalEdit uses the longest dictionary match inside the syllable, then letter-by-letter (all Turkish letters have single-letter entries).
- Automatic per-note language override, with the same rule order as `Turkce_Yap_3.0.js`: Japanese, English, Spanish, Mandarin Chinese or Cantonese is chosen for the note when needed. The UI keeps showing the Turkish lyric. If the voice does not support the preferred language, VokalEdit uses the voice's default or another supported language.
- The source phoneme tables `jp.json`, `en.json`, `es.json` and the original `Turkce_Yap_3.0.js` script are kept in `assets/turkish/` so the mapping can be audited.
- Tests cover the real words `merhaba`, `güzel`, `çiçek`, `şarkı` and `gözlerin`, including their syllables, phoneme output, uppercase Turkish letters, language override and fallback behavior.

### Notes

- Synthesis itself is unchanged: the same GPU/CPU engine and vocoder run. Only the phonemes and the effective language passed for each note change.
- `güzel` selects Japanese because the JS rule order checks `el` before `ue`; `şarkı` selects Mandarin because `eu` matches before the `a` rule; `gözlerin` selects Japanese because `le` matches before `oe`.

## Türkçe

### Eklendi

- Türkçe vokal desteği. Ses panelindeki ve piyano rulosundaki Dil seçicisinde artık ses bankası dillerinin yanında ayrı bir **Türkçe** seçeneği var. Ses bankaları ve onların dil listeleri değişmedi.
- Gerçek Türkçe karakterlerle şarkı sözü: `a b c ç d e f g ğ h ı i j k l m n o ö p r s ş t u ü v y z` ve büyük harfler (`İ`, `I`, `Ç`, `Ş`, `Ö`, `Ü`, `Ğ`). Elle fonem girmek gerekmez.
- Otomatik Türkçe okuma: sözler Türkçe kurallarıyla hecelere bölünür, pakete gömülü 13.726 girişli `TurkceTamlar.json` sözlüğünde aranır ve evrensel fonem dizisi sesin fonem kümesine eşlenir. Kelime veya hece sözlükte yoksa VokalEdit hece içinde en uzun sözlük eşleşmesini, sonra harf harf okumayı kullanır (bütün Türkçe harflerin tek harflik girişi vardır).
- `Turkce_Yap_3.0.js` ile aynı kural sırasına sahip otomatik nota dili değiştirme: gerektiğinde nota için Japonca, İngilizce, İspanyolca, Çince (Mandarin) veya Kantonca seçilir. Arayüz Türkçe sözü göstermeye devam eder. Ses tercih edilen dili desteklemiyorsa VokalEdit sesin varsayılan dilini veya desteklenen başka bir dili kullanır.
- Kaynak fonem tabloları `jp.json`, `en.json`, `es.json` ve özgün `Turkce_Yap_3.0.js` betiği eşlemenin denetlenebilmesi için `assets/turkish/` altında durur.
- Testler gerçek `merhaba`, `güzel`, `çiçek`, `şarkı` ve `gözlerin` kelimelerini kapsar: heceler, fonem çıktısı, büyük Türkçe harfler, dil değiştirme ve yedek okuma davranışı.

### Notlar

- Sentezin kendisi değişmedi: aynı GPU/CPU motoru ve vocoder çalışır. Yalnızca her nota için verilen fonemler ve etkin dil değişir.
- `güzel` Japonca seçer, çünkü JS kural sırası `ue` öncesinde `el` arar; `şarkı` Mandarin seçer, çünkü `a` kuralından önce `eu` eşleşir; `gözlerin` Japonca seçer, çünkü `oe` öncesinde `le` eşleşir.
