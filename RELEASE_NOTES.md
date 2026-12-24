## English

### Fixed

- Encrypted Flat voicebanks (`.sfpk`, `.sfpks` and Flat bank folders) now decrypt and load on Linux and macOS, like they do on Windows. An encrypted bank such as Kasane Teto AI 2 no longer shows "Unavailable", and Load Voice is enabled.
- The "Convert encrypted Flat archives to the plaintext format before loading on this platform" error is gone. Decryption now runs in pure Rust with AES-256-CBC, PKCS#7 padding and the same key and IV rules as the Windows path. No OpenSSL or system crypto package is needed.
- A corrupt encrypted archive now gives a clear error: "Flat archive decryption failed (corrupt data or wrong key)" or "Invalid encrypted Flat archive".

### Tests

- New tests decode a known encrypted Flat archive on every platform, so Windows and Linux are checked against the same ciphertext and plaintext. They also cover a full PKCS#7 padding block, malformed input, bad padding, and loading an encrypted `.nofs` profile through `Profile::open`.

## Türkçe

### Düzeltildi

- Şifreli Flat ses bankaları (`.sfpk`, `.sfpks` ve Flat banka klasörleri) artık Windows'taki gibi Linux ve macOS'ta da şifresi çözülüp yükleniyor. Kasane Teto AI 2 gibi şifreli bir banka artık "Kullanılamıyor" göstermiyor ve Ses Yükle düğmesi etkin oluyor.
- "Convert encrypted Flat archives to the plaintext format before loading on this platform" hatası kaldırıldı. Şifre çözme artık saf Rust ile AES-256-CBC, PKCS#7 dolgusu ve Windows yoluyla aynı anahtar ve IV kurallarını kullanıyor. OpenSSL veya sistem şifreleme paketi gerekmiyor.
- Bozuk bir şifreli arşiv artık açık bir hata veriyor: "Flat archive decryption failed (corrupt data or wrong key)" veya "Invalid encrypted Flat archive".

### Testler

- Yeni testler bilinen bir şifreli Flat arşivini her platformda çözüyor; böylece Windows ve Linux aynı şifreli metin ve düz metinle denetleniyor. Testler ayrıca tam PKCS#7 dolgu bloğunu, hatalı girdiyi, bozuk dolguyu ve şifreli bir `.nofs` profilinin `Profile::open` ile yüklenmesini kapsıyor.
