## English

### Growl rework: a real pitch-locked growl voice, not added static

- Reworked Growl so it builds a second rough voice from the sung note instead of adding broadband noise. The old v2 added hiss and a free-running sub tone, which sounded like TV static.
- The growl layer is now a periodic source at f0/2 with a controlled f0/f0/3 mix. Its phase is locked to the base voice period, and it follows the note's full pitch contour (vibrato, pitch curves and bends), so it stays in tune with the project.
- Roughness now drives smoothed period-length jitter and shimmer on the growl layer. There are no clicks and no noise generator.
- The periodic layer runs through a soft nonlinearity before formant shaping. Pitch depth lowers the vowel formants by a matching amount, giving a tighter growl voice. No oscillator or nonlinearity is applied to the full-band signal.
- A gentle low-pass at the top of the growl layer keeps the old fizz out. High-frequency broadband energy does not rise with growl.
- Controls: Amount mixes the growl layer (0 is bit-identical to growl off); Roughness sets jitter, shimmer and f0/3 body; Pitch depth sets the f0 versus f0/2 balance and formant lowering; Mix sets the wet/dry balance of the growl voice.
- Presets: Light (vocal fry, mostly dry voice with a soft subharmonic), Medium (clear growl), Heavy (strong death-growl layer with lowered formants), and False-cord (dense, rough layer with the most jitter and subharmonic weight). Each preset produces a clearly different output.
- Old project mapping is unchanged: `amplitude` maps to Amount and the `growl_amplitude` automation curve maps to `growl_amount`. Existing project controls still load.
- Growl is applied after synthesis in shared Rust code, so CPU and GPU backends get the same growl result for the same synthesized PCM, with no playback latency change.
- Added tests for bit-identical Amount 0, pitch lock at f0/2 on a steady note and with vibrato, no rise in high-frequency energy, preset differentiation, and automation timing. The existing legacy project mapping tests still pass.

## Türkçe

### Growl rework: eklenen cızırtı yerine perdeye kilitli gerçek growl sesi

- Growl yeniden yazıldı. Artık geniş bant gürültü eklemek yerine söylenen notadan ikinci, pürüzlü bir ses kuruyor. Eski v2 his ve serbest salınan bir alt ton ekliyordu; bu yüzden TV statiği gibi duyuluyordu.
- Growl katmanı artık f0/2'de periyodik bir kaynak ve kontrollü f0/f0/3 karışımı. Fazı temel sesin periyot sınırlarına kilitli ve notanın tüm perde eğrisini (vibrato, pitch curve, bend) izliyor; böylece projeyle akorda kalıyor.
- Roughness artık growl katmanında yumuşatılmış periyot jitter'ı ve shimmer'ı sürüyor. Tık yok, gürültü üreteci yok.
- Periyodik katman formant şekillendirmeden önce yumuşak bir nonlinearity'den geçiyor. Pitch depth formantları aynı oranda aşağı indirip daha sıkı bir growl sesi veriyor. Tam bant sinyale osilatör veya nonlinearity uygulanmıyor.
- Growl katmanının tepesindeki yumuşak low-pass eski fizz'i kesiyor. Growl ile yüksek frekans geniş bant enerjisi artmıyor.
- Kontroller: Amount growl katmanını karıştırır (0 ise growl kapalıyla bit-bit aynı); Roughness jitter, shimmer ve f0/3 gövdesini belirler; Pitch depth f0 ile f0/2 dengesini ve formant düşürmeyi belirler; Mix growl sesinin kuru/ıslak dengesini belirler.
- Presetler: Light (vokal fry, yumuşak alt harmonikli, çoğu kuru ses), Medium (belirgin growl), Heavy (güçlü death-growl katmanı ve düşük formantlar), False-cord (en çok jitter ve alt harmonik ağırlığı olan yoğun, pürüzlü katman). Her preset belirgin biçimde farklı çıkıyor.
- Eski proje eşlemesi değişmedi: `amplitude` Amount'a, `growl_amplitude` otomasyon eğrisi `growl_amount` eğrisine eşleniyor. Eski proje kontrolleri yüklenmeye devam ediyor.
- Growl sentezden sonra ortak Rust kodda uygulanıyor; bu yüzden CPU ve GPU arka uçları aynı sentez PCM'i için aynı growl sonucunu veriyor. Çalma gecikmesi değişmiyor.
- Amount 0'ın bit-bit aynı kalması, sabit notada ve vibratoda f0/2'ye perde kilidi, yüksek frekans enerjisinin artmaması, preset farklılaşması ve otomasyon zamanlaması için testler eklendi. Eski proje eşleme testleri geçmeye devam ediyor.
