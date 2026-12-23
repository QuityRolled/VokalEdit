## Değişiklikler

- Ses bankası yükleme: "Load voicebank" düğmesi ve paket seçici artık `.zip` dosyalarını da kabul eder.
- Paket tanıma artık uzantıya değil ZIP imzasına bakar; farklı uzantılı arşivler de açılır.
- Birden fazla ses bankası kökü olan ve içinde `.sfpk`/`.svpk` ya da ZIP imzası taşıyan arşivler uzantıdan bağımsız olarak çoklu banka paketi sayılır. Paketteki tüm bankalar kurulur ve ses listesinde görünür.
- Desteklenen biçimler: hazır ses bankası klasörü, `.svpk`, tek bankalı `.sfpk`, çok bankalı `.sfpks` ve `.zip`. Kurulumdan sonra ses listesi yeniden başlatmadan yenilenir.
- Yeni testler: ZIP imzasıyla tanıma, tek `.sfpk` bankası, `.zip` arşivi ve çoklu banka içeren `.sfpks` paketi. Testler küçük üretilmiş fixture arşivleri kullanır.
- Build workflow: `[no-release]` etiketli commit'ler artık release oluşturmaz.
