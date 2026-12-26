## English

### Windows installer, Linux install script, and silent updater

- Added a Rust-built Windows installer, `vokaledit-setup.exe`. It installs for the current user under `%LOCALAPPDATA%\VokalEdit` without an administrator prompt, creates a Start menu shortcut and an optional desktop shortcut, and adds a VokalEdit entry to Add/Remove Programs.
- The installer embeds the application and `std-resources` payload, so installation needs no internet connection. Use `vokaledit-setup.exe /S` for silent installation and `/D=Folder` to choose the folder (for example `vokaledit-setup.exe /S /D=D:\Apps\VokalEdit`). Silent mode does not launch the app.
- Added `vokaledit-uninstall.exe` to the install folder. It removes app files, shortcuts, and the registry entry, and leaves user data (`%APPDATA%\RynthV*`, voicebanks, logs, settings, projects) untouched. Use `/purge` only if you also want to remove the RynthV application-data folders; it asks before doing so unless `/S` is also given.
- The Linux `VokalEdit-linux-x64.tar.gz` now contains `install.sh`. It installs to `~/.local/share/VokalEdit`, links `~/.local/bin/vokaledit`, and adds `~/.local/share/applications/vokaledit.desktop`. Run `bash install.sh --uninstall` to remove it without touching user data.
- Added a silent updater. A few seconds after startup, VokalEdit checks the latest GitHub release in the background, skips draft and prerelease versions, never downgrades, and selects the correct asset for Windows or Linux.
- The updater downloads into a temporary folder, verifies the file with `SHA256SUMS` (or the release digest when available), and rejects a mismatch. A `--apply-update` helper waits for VokalEdit to close, replaces only app files and `std-resources` with backup and rollback, then relaunches the app. User data is never touched.
- If the install folder is read-only, only the "update available" state is shown. Offline errors, API rate limits, and interrupted downloads stop silently, write to the log, and retry on a later launch.
- Settings > Updates has an "Automatically install updates" switch (on by default) and a "Check for Updates" button with the current version, latest version, download progress, and the last check result. When automatic install is off, updates are checked but not downloaded.
- Added Turkish translations for the new update texts. Existing "Split Note" = "Notayı Böl" and "Detail" = "Detay oranı" translations are kept.
- `VokalEdit-win-x64.zip` remains the main Windows download. `vokaledit-setup.exe` and `SHA256SUMS` are additional release assets. Added network-free tests for version comparison, asset selection, SHA256 rejection, up-to-date no-op, argument parsing, copy and rollback, installer arguments, and preference persistence.

## Türkçe

### Windows kurucu, Linux kurulum betiği ve sessiz güncelleyici

- Rust ile yazılmış Windows kurucusu `vokaledit-setup.exe` eklendi. Yönetici izni istemeden mevcut kullanıcı için `%LOCALAPPDATA%\VokalEdit` altına kurar, Başlat menüsü kısayolu ve isteğe bağlı masaüstü kısayolu oluşturur, Add/Remove Programs listesine VokalEdit girdisi ekler.
- Kurucu uygulamayı ve `std-resources` klasörünü içine gömdüğü için kurulum internet gerektirmez. Sessiz kurulum için `vokaledit-setup.exe /S`, klasör seçmek için `/D=Klasör` kullanın (örnek: `vokaledit-setup.exe /S /D=D:\Apps\VokalEdit`). Sessiz mod uygulamayı başlatmaz.
- Kurulum klasörüne `vokaledit-uninstall.exe` konur. Uygulama dosyalarını, kısayolları ve kayıt girdisini siler; kullanıcı verisine (`%APPDATA%\RynthV*`, ses bankaları, loglar, ayarlar, projeler) dokunmaz. RynthV uygulama veri klasörlerini de silmek isterseniz yalnızca o zaman `/purge` ekleyin; `/S` de verilmedikçe önce sorar.
- Linux `VokalEdit-linux-x64.tar.gz` arşivine `install.sh` eklendi. `~/.local/share/VokalEdit` altına kurar, `~/.local/bin/vokaledit` sembolik linkini ve `~/.local/share/applications/vokaledit.desktop` dosyasını oluşturur. Kullanıcı verisine dokunmadan kaldırmak için `bash install.sh --uninstall` çalıştırın.
- Sessiz güncelleyici eklendi. VokalEdit açılıştan birkaç saniye sonra en son GitHub sürümünü arka planda kontrol eder, taslak ve ön sürümleri atlar, asla geri sürüme inmez ve Windows veya Linux için doğru dosyayı seçer.
- Güncelleyici geçici klasöre indirir, dosyayı `SHA256SUMS` (varsa sürümün digest alanı) ile doğrular ve eşleşmezse reddeder. `--apply-update` yardımcısı VokalEdit kapanana kadar bekler, yalnızca uygulama dosyalarını ve `std-resources` klasörünü yedek alıp geri alma desteğiyle değiştirir, sonra uygulamayı yeniden açar. Kullanıcı verisine dokunulmaz.
- Kurulum klasörü salt okunursa yalnızca "güncelleme var" durumu gösterilir. İnternet yokluğu, API hız sınırı veya yarım indirmede sessizce vazgeçilir, loga yazılır ve sonraki açılışta tekrar denenir.
- Ayarlar > Güncellemeler bölümünde "Güncellemeleri otomatik olarak yükle" anahtarı (varsayılan açık) ve mevcut sürüm, en son sürüm, indirme ilerlemesi ve son kontrol sonucunu gösteren "Güncellemeleri Kontrol Et" düğmesi vardır. Otomatik yükleme kapalıyken güncelleme kontrol edilir ama indirilmez.
- Yeni güncelleme metinleri için Türkçe çeviriler eklendi. Mevcut "Split Note" = "Notayı Böl" ve "Detail" = "Detay oranı" çevirileri korundu.
- `VokalEdit-win-x64.zip` ana Windows indirmesi olarak kaldı. `vokaledit-setup.exe` ve `SHA256SUMS` ek sürüm dosyalarıdır. Sürüm karşılaştırma, dosya seçimi, SHA256 reddi, güncelken indirmeme, argüman çözümleme, kopyalama ve geri alma, kurucu argümanları ve ayar kalıcılığı için ağsız testler eklendi.
