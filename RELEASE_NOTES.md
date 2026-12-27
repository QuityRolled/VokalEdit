## English

### Fix: v0.1.86 did not start on Windows CPUs without AVX2

- Root cause: v0.1.86 enabled the `ort` crate with `download-binaries`. That feature statically linked ONNX Runtime prebuilt by pyke.io for x86-64-v3 (AVX2, FMA, BMI2). Its MSVC startup initializers ran AVX2 instructions before `main()`, so `vokaledit.exe` stopped at launch with "Illegal Instruction (0xc000001d)" on an i5-3470 (Ivy Bridge), even when the GAME engine was not used.
- ONNX Runtime is now loaded only on demand by the GAME engine through `load-dynamic`. The executable has no statically linked ONNX Runtime code, so the app starts normally on pre-AVX2 CPUs. The baseline x86-64 build target (SSE2) is pinned in CI; `target-cpu=native` is not used.
- GAME checks the CPU before loading ONNX Runtime. A CPU without AVX2, FMA and BMI2 gets a clear message and note extraction falls back to the SynthV engine instead of crashing. The GAME option shows the same warning in the Extract Notes dialog. The "Compare engines" button is disabled on those CPUs.
- Microsoft's ONNX Runtime 1.31.0 shared library is now shipped next to the Windows executable (`onnxruntime.dll`) and the Linux executable (`libonnxruntime.so.1.31.0`). The release workflow downloads it with a pinned SHA-256, and the packages include its license and third-party notices. If the library is missing or cannot load on a supported CPU, the error names the path and `ORT_DYLIB_PATH`, which can override the library location.
- On AVX2-capable machines, GAME works as before. GAME models are still downloaded separately; no model bytes are included.
- CI checks that the built executable has no static ONNX Runtime symbols, that the shared library is present and separate, and that the Linux build starts under `qemu-x86_64 -cpu IvyBridge` (the old Windows crash path). New unit tests cover the CPU gate, the GAME-to-SynthV fallback rule, runtime library lookup and the `Cargo.toml` dynamic-loading feature guard. Tests need no GPU, display, network or model files.
- SynthV audio2score and voice synthesis are unchanged. No Android files were changed.

## Türkçe

### Düzeltme: v0.1.86, AVX2 olmayan Windows işlemcilerinde açılmıyordu

- Kök neden: v0.1.86, `ort` paketini `download-binaries` özelliğiyle açtı. Bu özellik, pyke.io tarafından x86-64-v3 (AVX2, FMA, BMI2) için derlenmiş ONNX Runtime'ı statik olarak bağladı. MSVC başlangıç kodları `main()` çalışmadan önce AVX2 komutları çalıştırdı; bu yüzden i5-3470 (Ivy Bridge) üzerinde GAME motoru kullanılmasa bile `vokaledit.exe` "Illegal Instruction (0xc000001d)" hatasıyla açılışta durdu.
- ONNX Runtime artık yalnızca GAME motoru kullanıldığında `load-dynamic` ile yükleniyor. Çalıştırılabilir dosyada statik ONNX Runtime kodu yok; uygulama AVX2 olmayan işlemcilerde normal açılıyor. CI'da temel x86-64 (SSE2) derleme hedefi sabitlendi; `target-cpu=native` kullanılmıyor.
- GAME, ONNX Runtime'ı yüklemeden önce işlemciyi kontrol ediyor. AVX2, FMA ve BMI2 desteği olmayan işlemcide net bir mesaj gösteriliyor ve nota çıkarımı çökmeden SynthV motoruna düşüyor. Extract Notes penceresindeki GAME seçeneği aynı uyarıyı gösteriyor. Bu işlemcilerde "Motorları karşılaştır" düğmesi devre dışı.
- Microsoft'un ONNX Runtime 1.31.0 paylaşılan kütüphanesi artık Windows çalıştırılabilir dosyasının (`onnxruntime.dll`) ve Linux çalıştırılabilir dosyasının (`libonnxruntime.so.1.31.0`) yanında gönderiliyor. Sürüm iş akışı kütüphaneyi sabitlenmiş SHA-256 ile indiriyor; paketler lisans ve üçüncü taraf bildirimlerini de içeriyor. Desteklenen bir işlemcide kütüphane eksikse veya yüklenemezse hata, yolu ve kütüphane konumunu değiştirebilen `ORT_DYLIB_PATH` değişkenini yazar.
- AVX2 destekleyen makinelerde GAME eskisi gibi çalışıyor. GAME modelleri yine ayrı indiriliyor; hiçbir model verisi pakete eklenmedi.
- CI, derlenen çalıştırılabilir dosyada statik ONNX Runtime sembolü olmadığını, paylaşılan kütüphanenin ayrı ve mevcut olduğunu ve Linux derlemesinin `qemu-x86_64 -cpu IvyBridge` altında açıldığını (eski Windows çöküş yolu) kontrol ediyor. Yeni birim testler işlemci kapısını, GAME'den SynthV'ye düşme kuralını, çalışma zamanı kütüphanesi aramasını ve `Cargo.toml` dinamik yükleme özellik korumasını kapsıyor. Testler GPU, ekran, internet veya model dosyası gerektirmiyor.
- SynthV audio2score ve ses sentezi değişmedi. Android dosyalarına dokunulmadı.
