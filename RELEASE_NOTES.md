## English

### Dark installer design, update window, and Linux Rust installer

- Rebuilt the Windows installer and uninstaller as a frameless dark egui wizard with six screens: Welcome, Install folder, Installing, Finished, Update and Uninstall. The design uses the approved colors, buttons, title bar, footer, progress bar gradient and Turkish/English texts.
- The installer now has a real folder picker, real required/free space, desktop and Start menu shortcuts, optional launch after setup, live progress with copied bytes and remaining time, and clean cancellation with rollback of a new install folder.
- Silent flags did not change: `vokaledit-setup.exe /S`, `/D=Folder`, `/purge` and `--uninstall` work without a window and never launch the app. The uninstaller opens the new Uninstall screen; user data stays unless `/purge` is chosen.
- Added a Rust Linux installer and uninstaller: `vokaledit-setup-linux-x64` inside the Linux archive installs to `~/.local/share/VokalEdit` (or `--dir=`), links `~/.local/bin/vokaledit`, writes the application-menu and uninstall-menu entries, and adds an optional desktop shortcut. It uses the same six-screen UI and texts. Silent mode: `--silent`/`-s` with `--dir=Folder`; uninstall with `--uninstall` and optional `--purge`. No sudo or root is needed.
- `install.sh` now delegates to the Rust installer when it is present and still keeps a shell fallback for older archives. `~/.config/RynthV*` folders are left untouched unless `--purge` is used.
- The updater now shows the approved 560x340 "VokalEdit updates" window while a download runs or when it is ready. It shows the real version, live progress and bytes, and offers Later or Restart and update (the existing silent apply helper).
- Added the update texts and Turkish translations. Settings > Updates remains unchanged and still works.
- All visible installer strings are in the shared translation table for both languages. Tests cover size and space formatting in Turkish and English, percentage and remaining time, silent argument parsing for both platforms, keep/purge uninstall decisions, translation completeness, and payload footer/path safety.
- Added `vokaledit-setup-linux-x64` to the Linux tar.gz. `VokalEdit-win-x64.zip` remains the main Windows download. No Android APK is attached to this release.

## Türkçe

### Koyu kurucu tasarımı, güncelleme penceresi ve Linux Rust kurucu

- Windows kurucu ve kaldırıcı, çerçevesiz koyu egui sihirbazı olarak yeniden yapıldı: Hoş geldin, Kurulum klasörü, Kuruluyor, Bitti, Güncelleme ve Kaldırma olmak üzere altı ekran. Onaylanan renkler, düğmeler, başlık çubuğu, alt çubuk, ilerleme çubuğu geçişi ve Türkçe/İngilizce metinler kullanıldı.
- Kurucuya gerçek klasör seçici, gerçek gereken/boş alan bilgisi, masaüstü ve Başlat menüsü kısayolları, kurulumdan sonra açma seçeneği, kopyalanan bayt ve kalan süre ile canlı ilerleme, iptalde onay ve yeni klasörü geri alma eklendi.
- Sessiz bayraklar değişmedi: `vokaledit-setup.exe /S`, `/D=Klasör`, `/purge` ve `--uninstall` pencere açmadan çalışır ve uygulamayı asla başlatmaz. Kaldırıcı yeni Kaldırma ekranını açar; `/purge` seçilmedikçe kullanıcı verisi korunur.
- Linux için Rust kurucu ve kaldırıcı eklendi: Linux arşivindeki `vokaledit-setup-linux-x64` `~/.local/share/VokalEdit` (veya `--dir=`) altına kurar, `~/.local/bin/vokaledit` bağlantısını, uygulama menüsü ve kaldırma menüsü girdilerini yazar, isteğe bağlı masaüstü kısayolu ekler. Aynı altı ekran ve metinleri kullanır. Sessiz mod: `--silent`/`-s` ve `--dir=Klasör`; kaldırma: `--uninstall` ve isteğe bağlı `--purge`. Sudo veya root gerekmez.
- `install.sh` artık Rust kurucu varsa ona devrediyor, eski arşivler için kabuk yedeğini koruyor. `--purge` kullanılmadıkça `~/.config/RynthV*` klasörlerine dokunulmaz.
- Güncelleyici artık indirme sürerken veya hazır olduğunda onaylanan 560x340 "VokalEdit güncellemeleri" penceresini gösteriyor. Gerçek sürümü, canlı ilerlemeyi ve baytları gösterir; Daha sonra ve Yeniden başlat ve güncelle (mevcut sessiz uygulama yardımcısı) sunar.
- Güncelleme metinleri ve Türkçe çevirileri eklendi. Ayarlar > Güncellemeler değişmedi ve çalışmaya devam ediyor.
- Görünen tüm kurucu metinleri iki dil için ortak çeviri tablosunda. Testler Türkçe ve İngilizce boyut/alan biçimlendirmesini, yüzde ve kalan süreyi, iki platformun sessiz argüman çözümlemesini, kaldırmada veriyi koruma/temizleme kararını, çeviri bütünlüğünü ve payload footer/güvenli yol davranışını kapsıyor.
- Linux tar.gz arşivine `vokaledit-setup-linux-x64` eklendi. `VokalEdit-win-x64.zip` ana Windows indirmesi olarak kaldı. Bu sürüme Android APK eklenmedi.
