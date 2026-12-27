## English

### Drag and drop audio files onto the window

- You can now drop `.wav`, `.mp3`, `.flac`, `.ogg`, `.aif` and `.aiff` files from the file manager straight onto the VokalEdit window or arrangement. They import with the same decoder, sample-rate conversion, track creation, waveform build, project dirty state and undo code as File > Import Audio.
- Audio files are decoded by the existing Symphonia setup: WAV (PCM), MP3, FLAC, OGG Vorbis and AIFF, mono or stereo, converted to 48 kHz when needed. `.m4a`/AAC is not in the current decoder and is reported as an unsupported file.
- Dropping inside the arrangement places the audio clip at the time under the pointer (snapped to the arrangement grid when snap is on). Drops on other parts of the window place the clip at the project start. New tracks are added at the end of the track list.
- Dropping several audio files at once creates one track per file, in file-name order (case-insensitive), and one Undo removes the whole drop. One unreadable file cancels that drop before the project changes and shows an error with the file path.
- A pink accent border and a short "Drop audio to import" label appear while files hover the window. Plain text or URL drags are not treated as file drops.
- Project drops still work: `.rvp` opens directly, and `.svp`, `.ixp`, `.tlp`, `.tlpx`, MIDI and other project formats use the existing Open or Import Project dialog. A mixed audio and project drop handles each kind; audio waits until the project action settles.
- Drops during a render, an active import or an open dialog are refused with a short translated message instead of changing state.
- New texts and Turkish translations were added. Unit tests cover extension classification, multi-file ordering, drop placement, mixed drops and plain-text filtering.

## Türkçe

### Ses dosyalarını pencereye sürükleyip bırakma

- `.wav`, `.mp3`, `.flac`, `.ogg`, `.aif` ve `.aiff` dosyaları artık dosya yöneticisinden doğrudan VokalEdit penceresine veya aranjman alanına bırakılabilir. Dosya, File > Import Audio ile aynı çözücü, örnekleme dönüşümü, track oluşturma, dalga formu, proje değişikliği ve geri alma kodunu kullanır.
- Mevcut Symphonia yapılandırması WAV (PCM), MP3, FLAC, OGG Vorbis ve AIFF biçimlerini mono veya stereo açar; gerekirse 48 kHz'e dönüştürür. `.m4a`/AAC mevcut çözücüde yok; desteklenmeyen dosya olarak bildirilir.
- Aranjman içine bırakılan ses, işaretçinin altındaki zamana yerleşir (yakalama açıksa aranjman ızgarasına yuvarlanır). Pencerenin başka bir yerine bırakılan ses proje başında başlar. Yeni track'ler listenin sonuna eklenir.
- Aynı anda bırakılan birden çok ses dosyası, dosya adı sırasıyla (büyük/küçük harf duyarsız) her dosya için bir track oluşturur; tek Geri Al tüm bırakmayı geri alır. Okunamayan bir dosya varsa proje değişmeden bırakma iptal edilir ve dosya yolunu içeren hata gösterilir.
- Dosyalar pencerenin üzerinde sürüklenirken pembe bir çerçeve ve "Sesi içe aktarmak için bırak" yazısı görünür. Düz metin veya URL sürükleme dosya bırakma sayılmaz.
- Proje bırakma çalışmaya devam eder: `.rvp` doğrudan açılır; `.svp`, `.ixp`, `.tlp`, `.tlpx`, MIDI ve diğer proje biçimleri mevcut Proje Aç veya İçe Aktar penceresini kullanır. Ses ve proje karışık bırakılırsa her tür kendi yolundan işlenir; ses, proje işlemi bitene kadar bekler.
- Render, süren içe aktarma veya açık pencere varken bırakma yapılırsa durum değişmez; kısa ve çevrilmiş bir mesaj gösterilir.
- Yeni metinler ve Türkçe çeviriler eklendi. Birim testler uzantı sınıflandırmasını, çoklu dosya sırasını, bırakma konumunu, karışık bırakmayı ve düz metin filtresini kapsar.
