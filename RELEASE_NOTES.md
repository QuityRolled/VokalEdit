## English

### Fixed

- Voicebank loading: `.sfpk` packages that carry a ZIP64 end-of-central-directory record before the regular EOCD (SynthV Flat bundles and standalone packages) now open and install. If the computed prefix or central-directory position is wrong, the reader finds the central directory directly instead of rejecting the package. Real ZIP64 entries over 4 GB still give a clear error.
- Version and metadata checks no longer block real Flat reuploads. A package version mismatch, a wrong package version number, or an unsupported availability flag now shows a warning in the install result and the voicebank is still installed.
- The install result banner has a **Clear** button. When there are several failures, one summary line shows the count and the full error list stays collapsed.

### Added

- `CHANGELOG.md` lists every release. The release workflow inserts the new version from `RELEASE_NOTES.md` and links to the GitHub release. A Turkish translation of the release notes is below.

## Türkçe

### Düzeltildi

- Ses bankası yükleme: normal EOCD'den önce ZIP64 uç kayıt bloğu taşıyan `.sfpk` paketleri (SynthV Flat paketleri ve tek dosyalar) artık açılıyor ve kuruluyor. Hesaplanan önek veya merkezi dizin konumu tutmazsa okuyucu paketi reddetmek yerine merkezi dizini doğrudan bulur. 4 GB üstündeki gerçek ZIP64 girdileri yine açık bir hata verir.
- Sürüm ve üst veri kontrolleri gerçek Flat yeniden yüklemelerini artık engellemez. Paket sürümü uyuşmazlığı, yanlış paket sürüm numarası veya desteklenmeyen uygunluk işareti kurulum sonucunda uyarı olarak gösterilir ve ses bankası yine kurulur.
- Kurulum sonuç şeridinde **Clear** düğmesi var. Çok hata olduğunda tek satır sayı özeti gösterilir, tam hata listesi katlanmış kalır.

### Eklendi

- `CHANGELOG.md` her sürümü listeler. Release iş akışı yeni sürümü `RELEASE_NOTES.md` dosyasından ekler ve GitHub release bağlantısını verir.
