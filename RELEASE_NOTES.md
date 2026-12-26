## English

### Growl v2: rebuilt synthesis-output growl engine with presets and new controls

- Replaced the old growl effect with a synthesis-output growl engine: period-doubling subharmonic drive locked to the sung pitch, controlled aperiodic noise gated by the voice envelope, and a pitch-preserving spectral-envelope formant shift. The result keeps the voice's vowels and pitch while adding a rough, distorted growl edge.
- Growl stays inside the track/voice controls under Settings > Experiments. Nothing changes when experimental controls or Growl are off, and growl off or Amount 0 now produces bit-identical output to the previous render.
- New per-track controls, all editable and available in piano-roll automation under the Growl parameter menu:
  - **Growl Amount (0-100%)**: master growl strength; 0 bypasses the engine.
  - **Growl Roughness**: amount of controlled aperiodic noise and irregular edge.
  - **Growl Pitch Depth**: strength of the subharmonic period-doubling drive.
  - **Growl Mix**: dry/wet blend between the original voice and the growl voice.
- Added **Light**, **Medium**, **Heavy** and **False-cord** presets. Each preset sets all four controls, and every control remains editable after the preset is loaded.
- The wet signal is matched to the dry voice with one static gain, and a soft-knee limiter keeps the published output at or below 0 dBFS. There is no amplitude pumping, added noise in silence, or hard clipping.
- Playback, offline export, and the GPU and CPU synthesis paths use the same post-vocoder growl stage, so they produce the same growl result.
- Existing projects keep working: old growl `amplitude`/`frequency` controls and `growl_amplitude` automation curves load into the new engine.
- Added tests for bypass bit-identity, Amount 0 as a no-op, audible change, pitch-period preservation, 0 dBFS headroom, preset-to-control mapping, per-control automation reading, legacy automation mapping, and legacy project loading. Growl v2 is released as `v0.1.81`; Windows x64 zip is the main download.

## Türkçe

### Growl v2: preset'ler ve yeni kontrollerle yeniden yazılan sentez çıkışı growl motoru

- Eski growl efekti, sentez çıkışında çalışan yeni bir growl motoruyla değiştirildi: söylenen perdeye kilitli period-doubling subharmonic sürüş, ses zarfıyla kapılan kontrollü aperiodik gürültü ve perdeyi koruyan spektral zarf formant kaydırması. Sonuç, vokalin ünlülerini ve perdesini korurken tırtıklı, distorsiyonlu bir growl kenarı ekler.
- Growl, Ayarlar > Deneysel altında ses/track denetimlerinde kalır. Deneysel kontroller veya Growl kapalıyken hiçbir şey değişmez; Growl kapalıyken ya da Amount 0 iken çıktı önceki render ile bit düzeyinde aynıdır.
- Piano-roll otomasyonunda Growl parametre menüsünde görünen ve düzenlenebilen yeni ses/track kontrolleri:
  - **Growl Amount (%0-100)**: ana growl gücü; 0 motoru devre dışı bırakır.
  - **Growl Roughness**: kontrollü aperiodik gürültünün ve düzensiz kenarın miktarı.
  - **Growl Pitch Depth**: subharmonic period-doubling sürüşünün gücü.
  - **Growl Mix**: özgün ses ile growl sesi arasındaki kuru/ıslak karışım.
- **Light**, **Medium**, **Heavy** ve **False-cord** preset'leri eklendi. Her preset dört kontrolü birlikte ayarlar; preset seçildikten sonra tüm kontroller elle düzenlenebilir.
- Islak sinyal, tek bir sabit kazançla kuru sese eşitlenir ve yumuşak dizli limiter yayınlanan çıktıyı 0 dBFS ve altında tutar. Pompalama, sessizliğe gürültü ekleme veya sert kırpma yoktur.
- Oynatma, çevrimdışı dışa aktarma ile GPU ve CPU sentez yolları aynı vocoder sonrası growl aşamasını kullanır; böylece aynı growl sonucunu üretir.
- Mevcut projeler çalışmaya devam eder: eski growl `amplitude`/`frequency` kontrolleri ve `growl_amplitude` otomasyon eğrileri yeni motora yüklenir.
- Atlama bit eşitliği, Amount 0'ın etkisizliği, duyulur değişim, perde periyodunun korunması, 0 dBFS başlık payı, preset-kontrol eşlemesi, tüm kontrollerin otomasyonundan okunması, eski otomasyon eşlemesi ve eski proje yüklemesi için testler eklendi. Growl v2, `v0.1.81` olarak yayınlanır; Windows x64 zip ana indirmedir.
