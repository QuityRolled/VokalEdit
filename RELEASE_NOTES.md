## English

### Added

- Independent snapping for the piano roll and the arrangement, like SynthV Studio 2. Each pane has its own snap on/off toggle and its own grid.
- **Piano Roll:** the magnet button in the piano roll toolbar turns piano roll snapping on or off. The **Grid** picker next to it selects 1/4, 1/8, 1/16, 1/32, 1/64 or 1/128 notes, or 1/4, 1/8, 1/16, 1/32 or 1/64 triplets. Default: on, 1/16 notes.
- **Arrangement:** the arrangement header now has a magnet button and a grid picker. The grid offers Bar, 1/2, 1/4, 1/8 and 1/16 notes, plus 1/4, 1/8, 1/16 and 1/32 triplets. Default: on, 1/4 note (one beat), like before.
- The piano roll uses its own grid for note create, move, resize, paste and ruler marker seeking. The arrangement uses its own grid for clip create, move, trim, audio clip drag, tempo marker placement, ruler seeking and marker placement. Alt still bypasses snapping while dragging.
- The arrangement snap candidate order is unchanged: grid step, bar start and next bar, nearest wins. Only the grid step is now configurable.
- Grid lines and ruler marks in both panes follow the pane's own grid.
- Snap to Grid (`Ctrl+G`) quantizes selected notes with the piano roll grid.
- Graph and lane point snapping still use the "Snap new graph points to the grid" preference and the piano roll grid.
- Old saved workspace states load with the new arrangement defaults (snap on, 1/4 note grid).

### Tests

- New tests check that the piano roll and arrangement snap toggles and grids are independent, that `snap_arrangement_position` keeps its candidate order with a custom step, that `Ctrl+G` uses the piano roll grid, and that old saved view states load with defaults.

## Türkçe

### Eklendi

- SynthV Studio 2'deki gibi piano roll ve aranjman için birbirinden bağımsız snap ayarları. Her panelin kendi açma/kapama düğmesi ve kendi grid ayarı var.
- **Piano Roll:** piano roll araç çubuğundaki mıknatıs düğmesi piano roll snap'ini açar veya kapatır. Yanındaki **Grid** seçicisi 1/4, 1/8, 1/16, 1/32, 1/64 veya 1/128 notayı ya da 1/4, 1/8, 1/16, 1/32 veya 1/64 üçlemeyi seçer. Varsayılan: açık, 1/16 nota.
- **Aranjman:** aranjman başlığında artık bir mıknatıs düğmesi ve grid seçicisi var. Grid seçenekleri: Bar, 1/2, 1/4, 1/8 ve 1/16 nota, ayrıca 1/4, 1/8, 1/16 ve 1/32 üçleme. Varsayılan: açık, 1/4 nota (bir vuruş), eskisi gibi.
- Piano roll nota oluşturma, taşıma, boyutlandırma, yapıştırma ve cetvel işaretçi aramasında kendi grid'ini kullanır. Aranjman klip oluşturma, taşıma, kırpma, ses klibi sürükleme, tempo işareti yerleştirme, cetvel araması ve işaretçi yerleştirmede kendi grid'ini kullanır. Sürüklerken Alt tuşu snap'i yine devre dışı bırakır.
- Aranjman snap aday sırası değişmedi: grid adımı, bar başı ve sonraki bar; en yakın olan kazanır. Artık yalnızca grid adımı ayarlanabilir.
- Her iki panelde grid çizgileri ve cetvel çizgileri o panelin kendi grid'ini izler.
- Grid'e Yapıştır (`Ctrl+G`) seçili notaları piano roll grid'iyle nicemler.
- Grafik ve şerit noktası snap'i "Yeni grafik noktalarını grid'e yapıştır" tercihini ve piano roll grid'ini kullanmaya devam eder.
- Eski kayıtlı çalışma alanları yeni aranjman varsayılanlarıyla yüklenir (snap açık, 1/4 nota grid'i).

### Testler

- Yeni testler piano roll ve aranjman snap düğmeleri ile grid'lerinin bağımsız olduğunu, `snap_arrangement_position` fonksiyonunun özel adımla aday sırasını koruduğunu, `Ctrl+G` komutunun piano roll grid'ini kullandığını ve eski kayıtlı görünüm durumlarının varsayılanlarla yüklendiğini denetler.
