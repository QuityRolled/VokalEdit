## English

### Import SVP files with zero-duration notes and MIDI files with short time signatures

- SynthV can save zero-duration notes in `.svp` projects. VokalEdit now skips only those notes and opens the project instead of rejecting it. The number of skipped notes is written to the project log. Negative or overflowing durations and out-of-range pitches still fail validation.
- Project JSON readers now accept trailing NUL bytes and whitespace after the JSON object.
- MIDI files with a 2- or 3-byte time signature, such as ACID Music Studio exports, now import with the same signature. The missing clocks-per-click and 32nd-notes-per-quarter fields use the defaults 24 and 8.
- Understandable short tempo events are accepted, and a missing end-of-track marker is accepted with a warning. Truly malformed tempo, end or time-signature events still return a clear error.
- Added tests for the supplied `chrismas kids.svp` pattern (261 valid notes after one zero-duration note is skipped), trailing NUL handling, the ACID MIDI export (4/4, 152 BPM, all notes), short time signatures, short tempo and a missing end marker.

## Türkçe

### Sıfır süreli notalı SVP ve kısa zaman imli MIDI dosyaları içe aktarılır

- SynthV `.svp` projelerinde sıfır süreli notalar kaydedebilir. VokalEdit artık projeyi reddetmek yerine yalnızca bu notaları atlar ve projeyi açar. Atlanan nota sayısı proje günlüğüne yazılır. Negatif veya taşan süreler ile aralık dışı perdeler yine doğrulama hatası verir.
- Proje JSON okuyucuları artık JSON nesnesinden sonra gelen NUL baytlarını ve boşlukları kabul eder.
- 2 veya 3 baytlık zaman imi içeren MIDI dosyaları, örneğin ACID Music Studio çıktıları, aynı zaman imiyle içe aktarılır. Eksik clocks-per-click ve 32nd-notes-per-quarter alanları için 24 ve 8 varsayılanları kullanılır.
- Anlaşılabilen kısa tempo olayları kabul edilir; eksik parça sonu işareti uyarıyla birlikte kabul edilir. Gerçekten bozuk tempo, son veya zaman imi olayları yine açık bir hata döndürür.
- Verilen `chrismas kids.svp` kalıbı (bir sıfır süreli nota atlandıktan sonra 261 geçerli nota), sondaki NUL işleme, ACID MIDI çıktısı (4/4, 152 BPM, tüm notalar), kısa zaman imleri, kısa tempo ve eksik parça sonu için testler eklendi.
