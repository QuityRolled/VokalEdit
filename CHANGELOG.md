# Değişiklik Kaydı

Bu dosya VokalEdit sürümlerindeki değişiklikleri listeler. Biçim [Keep a Changelog](https://keepachangelog.com/tr/1.1.0/) temel alır.
Sürüm numaraları Build çalıştırma numarasına göre ilerler. Bu yüzden bazı numaralar atlanır; o çalıştırmalarda release yayınlanmadı.

## [Unreleased]

## [v0.2.1] - 2026-12-29

Release: [v0.2.1](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.1)

### English

#### Added

- Integrate cross-platform editor, plugin and synthesis improvements
- Select duration models and keep working tracks playing on errors
- Report selected duration model and scalar statistics
- Integrate cross-platform editor, plugin and synthesis improvements
- Select duration models and keep working tracks playing on errors
- Report selected duration model and scalar statistics
- Package Wine phoneme extraction for RynthVX 1.4.0
- Add script shortcuts and volume scrolling and apply theme colors to voice controls
- Replace the Node.js project converter with native Rust
- Switch track type when loading a voice or instrument in Product Manager
- Unify instrument drawing tools and add global settings search
- Check GitHub daily and install verified releases on request
- Host the RynthVX 1.2 editor on macOS and Linux
- Load R3 bank settings and resolve extended vocal modes
- Import installed pronunciation dictionaries on selection
- Discover installed translation files
- Enable R2 STD timing edits and preview
- Render R2 embedded pitch models and manual phoneme timing
- Support legacy embedded pitch networks
- Share language tables and apply R1 consonant controls
- Let users hide status bar shortcuts
- Mark SV1 manual pitch notes and unify zoom visibility
- Show contextual shortcuts and highlight active inputs
- Add vocal-only project conversion and multi-track archives
- Support mixed scripts and editable singing suggestions
- Publish phoneme timing before pitch prediction
- Share revision-aware voice and instrument removal
- Preserve MusicXML expression with shared track options
- Replace first-run prompt with six-step setup wizard
- Add 1.1.0 parity (pi vibrato phase, completion fade, channel widths, shortcuts)
- Support polyphony and refine performance controls
- Redraw instrument icon as outlined violin
- Add configurable Vulkan graphics backend
- Support batch track editing and grouped movement
- Export primary and aspiration audio components
- Add piano playback and MIDI audition highlighting
- Complete manual note modes pitch controls and jitter
- Add instrument note name visibility setting
- Register RVP projects with Windows, macOS and Linux
- Add continuous scrolling and note-group following
- Unify product revisions and support voicebank removal
- Add editable shortcuts and refine shared controls
- Show live compressor reduction and refine spectrum displays
- Discover installed resources and cache phone conversion data
- Add contextual paste and inline group renaming
- Rebrand the application as RynthVX
- Add native settings categories and editing preferences
- Add audio bypass controls and labels-only rendering
- Add per-track phoneme timing LAB files
- Improve piano roll zoom, key layout and panel dragging
- Add singing support and pronunciation refinements
- Implement SV2/InstX Rendering preferences, disk cache, threads, and live preview
- Show native render progress shading on groups
- Record notes and add recording settings
- Align RynthV rendering and editing with 2.3.1
- Align RynthV rendering and editing with 2.3.1
- Implement agent mcp bridge support
- Implement agent mcp bridge support
- Align RinstX inference with 1.1.0b1; complete lua scripting
- Align RinstX inference with 1.1.0b1; complete lua scription
- Support v93 instruments and streamline model loading and rendering
- Add experimental instrument waveform override and GRU override
- Add experimental R3 vocoder override; expand support to R3 vocoder formats
- Add experimental R2 vocoder override; improve management UX
- Load grouped R1 voicebanks
- Build and load the R1 renderer on Linux and macOS
- Improve UX
- Integrate built-in RinstX; add instrument editing and effects
- Integrate Rocoflex; revert theme switcher;  add RVP projects; improve responsiveness
- Add themes switcher [P1]; improve UI/UX and scaling; add experimental phoneme conversion by weights
- Add R1/R2 synth support; improve settings UX; optimize rendering speed
- Align R3 synthesis and editor workflows with 2.3.0

#### Changed

- Set v0.2.1 release tag
- Sync Cargo.lock with merged dependency graph
- Borrow split test notes after merge
- Prepare 1.5.0
- Prepare RynthVX 1.3.0
- Prepare RynthVX 1.2.4
- Cross-compile Apple Silicon packages on macOS 26 Intel
- Use native macOS 26 runners for both architectures
- Build both macOS targets on Apple Silicon runners
- Prepare RynthVX 1.2.3
- Prepare RynthVX 1.2.2
- Prepare RynthVX 1.2.1 and retain the desktop binary in Actions
- Build and publish version tags entirely on GitHub Actions
- Target both Mac architectures with the Apple SDK
- Allow per-platform rebuilds and document 1.2 installation
- Package selectable standalone and VST3 components
- Consolidate vocal imports under the project importer
- Streamline README, link Build guide and Chinese translation
- Add Build guide link, VST3/ARA2 build instructions, and Chinese guide
- Bump version to 1.1.0 with v101 banks, engine parity, and UI fixes
- Update release setup and legacy bank guidance
- Resolve compiler and Clippy warnings
- Exclude concurrent installer work from editor changes
- Unify discovery and consolidate resource management
- Separate diagnostics and fix experimental style ranges
- Cover note overlaps and render completion states
- Name native rounded arithmetic constants
- Use English source messages and preserve localized content
- Use neutral product terminology in source comments

#### Fixed

- Preserve RVP zero-length notes and complete locale keys
- Resolve service pipeline and editor module duplicates
- Restore packed weight helpers after merge
- Support cross-platform profile and archive loading
- Drain the vocoder filter without adding unfiltered audio
- Show default phoneme strength without edit highlighting
- Preserve per-syllable gap suffix boundaries
- Select note ranges and follow lyric navigation
- Preserve language and authored phonemes across markers
- Require native phoneme catalogues for R2 AI
- Preserve render cursors and join vocoder workers safely
- Select and retry Audio2Score model assets
- Support cross-platform profile and archive loading
- Check for loaded VST3 modules before requesting host shutdown
- Show release notes and allow verified updates with unsaved projects
- Drain the vocoder filter without adding unfiltered audio
- Show default phoneme strength without edit highlighting
- Preserve per-syllable gap suffix boundaries
- Select note ranges and follow lyric navigation
- Preserve language and authored phonemes across markers
- Require native phoneme catalogues for R2 AI
- Preserve render cursors and join vocoder workers safely
- Select and retry Audio2Score model assets
- Resolve named voice folders and separate NOFS revisions
- Render blank R2 AI lyrics as silence
- Use the voicebank Nyquist frequency throughout decoding
- Apply R2 AI phoneme timing and strength edits
- Align X-SAMPA and Chinese coda timing across score and pitch
- Keep Chinese codas within their syllable timing (#28)
- Allow independent timing for compatible R3 banks
- Defer background editor work until teardown finishes
- Harden rendering and unit selection
- Improve plugin window resizing
- Skip notes that quantize to zero frames before resolving lyrics
- Avoid private track field access in rynthvx-project-check
- Preserve pitch and timing for notes with blank lyrics
- Edit selected arrangement groups, discover Flat voices and restore duration models
- Manage shared pitch files under Pronunciation Models and show default folders
- Discover Flat's shared R2 pitch model and allow a Resources override
- Resolve cross-language X-SAMPA against older voice tables
- Preserve the existing tag target during promotion
- Match SDK integer widths across host platforms
- Resolve bundled synthesis resources independently of the DAW
- Repair recoverable freehand pitch curves before validation
- Keep stale phoneme offsets from failing a render group
- Match SV2 freehand point spacing and stroke reduction
- Box-select and move parameter control points together
- Discover nested Flat singers under library categories
- Align R3 syllable clocks, rest ownership and displayed curves
- Align short rests and consonant trimming with SV2P 2.3.1
- Preserve R3 note retakes and repeated Japanese vowels
- Apply bank EQ and align seeds with submitted frames
- Honor R3 conditioning and execute pre-normalized context layers
- Split written phonemes at Spanish syllable boundaries
- Retain remaining syllables on the final continuation
- Restore completed audio and note state after undo
- Align Windows handle types and remove unused wrappers
- Limit LAB and aspiration settings to vocal exports
- Complete editor translations and disambiguate count messages
- Preserve unavailable vocal modes and foreign settings
- Resolve equal-ranked singers in library source order
- Clamp combined vibrato depth in both pitch paths
- Normalize saved SV2 controls for legacy voices
- Report missing duration models instead of module errors
- Keep unresolved legacy phonemes when saving SVP
- Honor local instrument performance settings
- Default omitted aspiration mode to combined audio
- Improve text-field contrast in dictionary dialogs
- Fill empty lyrics when switching tracks to vocals
- Clear render progress when playback audio is ready
- Preserve stereo unison and choir member variation
- Keep setup footer outside the clipped page area
- Retain module identity in runtime cache
- Discover bundled apps and user libraries
- Find R3 artwork in banks moved from other installs by sniffing PNG shape
- Restore modifier keys, Ctrl+wheel zoom and scaling in DAWs
- Stabilize interface scaling slider
- Lyric box width, shortcut recording, settings casing, rail grip hover, pill gaps
- Style component pills, center phoneme icon, allow right-click close, fix arrangement clamp panic
- Polish parameter pills, popup layering, buffer slider, scroll, and rail hints
- Mandarin compound lyrics, VST tempo sync/DPI/size, gap syllables, import prompt
- Unify instrument piano-roll toolbar with grouped tool pill
- Unlock tempo controls and isolate plugin virtual MIDI input
- Left-align articulation heading
- Suppress piano on assigned instrument tracks
- Recover valid fields from imported resource settings
- Stabilize tooltips resource controls and voice guidance
- Clear stale rendering state when voices unload
- Validate normalization streams and external artwork
- Match Flat profile defaults and model hooks
- Prioritize nearby audio across processed tracks
- Keep streaming responsive and expose live pipeline diagnostics
- Preserve dormant controls across voice generation switches
- Align timeline controls and make synthesis errors copyable
- Match the official take menu and remove liking actions
- Restore extracted group editing and support group note defaults
- Complete editor translations and settings labels
- Bound sticky group tags and size dictionary and confirmation dialogs
- Trim audio clips and unbounded note groups
- Preserve neighboring pitch and publish render visuals early
- Retain SV1 note rules and split long neural rests
- Resolve revisions and prepare bank-local duration models
- Isolate fork preferences and recover damaged settings
- Refine card clipping and toolbar docking
- Match track-strip dragging and refine editor controls
- Apply vocal effects live without restarting playback
- Synchronize effects controls and repair dictionary creation
- Center toolbar SVGs and match SV2 scrollbar backdrops
- Clarify project conversion and restore R3 character artwork
- Align parameter controls and display MIDI audition notes
- Isolate repeated controls and standardize input heights
- Simplify voice presets and constrain dictionary columns
- Preserve track vocal-mode inheritance during edits
- Use stable model fingerprints for persistent vocal renders
- Refine vowels, onset timing and stop codas
- Reduce Notes labels and articulation control sizes
- Track pending audio across streaming and effects
- Prevent note overlaps during placement and resizing
- Restore voice defaults and native pitch migration
- Match Instrument X notes and microphone mixer layout
- Preserve voice renders across mixer-only changes
- Match SV2 phoneme label truncation
- Display cached native source levels
- Export supported tracks from mixed projects
- Match native typography and checkbox geometry
- Scroll vertically while hovering piano keys
- Enlarge text and checkbox controls

#### Performance

- Coalesce live pitch previews and reuse acoustic features
- Index group reuse and publish only affected tracks
- Stream native pitch and reuse graph buffers
- Parallelize unison rendering with native pitch context
- Cache phoneme resources across frame drawing
- Match Instrument X partial render, block cache, and warped splice
- Keep instrument publication work off frame updates
- Pack instrument kernels and streamline graph execution
- Vectorize legacy integer matrix execution

#### Other

- Update README.md
- Align native macOS deployment targets with the Rust application
- Explain unavailable instrument performance models during catalog scan
- Initialize English frontend in Japanese phonetics test fixture
- Fix Hall equalizer type inference on macOS
- Port upstream e1d01db transcription, R1/R2 bank and timeline changes
- Port upstream d8e3c9f model-based pronunciation languages
- Port upstream 368b6dd pitch, trace, automation paste, and graph controls
- Update README.md
- Integrate upstream 2.3.1 features and local agent bridge
- Update translations
- UI fixes: track deletion, preset scrolling, knob drag, SV1 migration dialog
- Product Manager: one dialog for voices and instruments
- Instrument X UI: technique articulations, rules and icons
- Instrument X 1.1: sympathetic resonance, per-note dynamics curves, curve handles, parameter series and tone shift
- Instrument X engine: streaming programmes, render workers and articulation vocabularies
- Instrument X projects: dedicated .ixp encoder and exact float round-trip
- Install native .svpk voice packages
- R1 STD: more bank languages, voicing and manual phoneme edits
- Per-voice F0 features, pitch-take enhancement and rap support
- Add audio output device settings and MIDI keyboard input
- Write panics to crash.log
- Unify Product Manager UI, retake pill layout, and widget corner radii
- Align with version 2.3.1
- Add theme editor (Settings > Appearance) with .rvtheme files and built-in themes
- Delete tests directory
- Delete examples directory
- Fix R2 AI Flat voice loading for bundled packages and install roots
- Implement note context menu, English OOV G2P/JSM, and library install updates
- Improve import cleanup detection, silence indicators, and edge auto-scroll
- Implement File, Project, and Transport menu actions, MIDI/UST export, and auto-recovery
- Add silence indicators, import gap cleanup, and SV1 project conversion
- Improve synthesis alignment, R2/R3 compatibility, UI clamps, and branding
- Add SV2P Auto-Process, Modify, and Transport menu tools and modals
- Add localized labels for recent files, group tools, and audio analysis
- Wire tempo detection and note extraction into storage and UI
- Implement SV2-aligned tempo detection and note extraction
- Implement arrangement group context menu and editing tools
- Add Open Recent project menu and history persistence
- Add Follow Playhead option in Transport menu and preferences
- Highlight time signature and tempo rows with hover ghosts
- Highlight manually edited phonemes and overrides in green
- Attach Japanese vowel and nasal codas across syllable boundaries
- Match SV2 zero weights for uncurved and off-note pitch frames
- Hash converted F0 noise tokens using model spellings
- Match native floating-point math in portable modules
- Load portable synthesis providers
- Translate the upstream README into English
- Keep research and development utilities out of the application repository
- Preserve phrase rests and refine editor controls
- Migrate legacy phonemes and validate pronunciation while editing
- Restore model-aware SV2 phoneme conversion and stable alphabet switching
- Apply per-track volume and pan live during fader edits
- Space timeline bar labels according to zoom
- Keep phoneme overrides neutral and honor fixed timing boundaries
- Keep persisted editor metadata out of voice synthesis options
- Restore live mixer knob readouts and add speed-sensitive baseline snapping
- Preserve grace notes and resolve remaining overlaps during MIDI cleanup
- Allow switching existing tracks between voice and instrument
- Add MIDI track types and explicit overlap cleanup choices
- Keep instrument and voice DNNIs in their respective catalogs
- Support version 2 instrument room packs

### Türkçe

#### Eklenen

- Platformlar arası editör, eklenti ve sentez iyileştirmeleri alındı; VokalEdit markası, ayarları, tema, Türkçe arayüz, bölünmüş nota davranışı ve ortak vocoder hizmeti korunur.
- Paylaşılan süre modelleri seçilebilir ve hata oluştuğunda çalışan parçalar çalmaya devam eder; VokalEdit model klasörleri korunur.
- Tanılama seçilen süre modelini ve skaler istatistikleri raporlar.
- Integrate cross-platform editor, plugin and synthesis improvements
- Select duration models and keep working tracks playing on errors
- Report selected duration model and scalar statistics
- Package Wine phoneme extraction for RynthVX 1.4.0
- Add script shortcuts and volume scrolling and apply theme colors to voice controls
- Replace the Node.js project converter with native Rust
- Switch track type when loading a voice or instrument in Product Manager
- Unify instrument drawing tools and add global settings search
- Check GitHub daily and install verified releases on request
- Host the RynthVX 1.2 editor on macOS and Linux
- Load R3 bank settings and resolve extended vocal modes
- Import installed pronunciation dictionaries on selection
- Discover installed translation files
- Enable R2 STD timing edits and preview
- Render R2 embedded pitch models and manual phoneme timing
- Support legacy embedded pitch networks
- Share language tables and apply R1 consonant controls
- Let users hide status bar shortcuts
- Mark SV1 manual pitch notes and unify zoom visibility
- Show contextual shortcuts and highlight active inputs
- Add vocal-only project conversion and multi-track archives
- Support mixed scripts and editable singing suggestions
- Publish phoneme timing before pitch prediction
- Share revision-aware voice and instrument removal
- Preserve MusicXML expression with shared track options
- Replace first-run prompt with six-step setup wizard
- Add 1.1.0 parity (pi vibrato phase, completion fade, channel widths, shortcuts)
- Support polyphony and refine performance controls
- Redraw instrument icon as outlined violin
- Add configurable Vulkan graphics backend
- Support batch track editing and grouped movement
- Export primary and aspiration audio components
- Add piano playback and MIDI audition highlighting
- Complete manual note modes pitch controls and jitter
- Add instrument note name visibility setting
- Register RVP projects with Windows, macOS and Linux
- Add continuous scrolling and note-group following
- Unify product revisions and support voicebank removal
- Add editable shortcuts and refine shared controls
- Show live compressor reduction and refine spectrum displays
- Discover installed resources and cache phone conversion data
- Add contextual paste and inline group renaming
- Rebrand the application as RynthVX
- Add native settings categories and editing preferences
- Add audio bypass controls and labels-only rendering
- Add per-track phoneme timing LAB files
- Improve piano roll zoom, key layout and panel dragging
- Add singing support and pronunciation refinements
- Implement SV2/InstX Rendering preferences, disk cache, threads, and live preview
- Show native render progress shading on groups
- Record notes and add recording settings
- Align RynthV rendering and editing with 2.3.1
- Align RynthV rendering and editing with 2.3.1
- Implement agent mcp bridge support
- Implement agent mcp bridge support
- Align RinstX inference with 1.1.0b1; complete lua scripting
- Align RinstX inference with 1.1.0b1; complete lua scription
- Support v93 instruments and streamline model loading and rendering
- Add experimental instrument waveform override and GRU override
- Add experimental R3 vocoder override; expand support to R3 vocoder formats
- Add experimental R2 vocoder override; improve management UX
- Load grouped R1 voicebanks
- Build and load the R1 renderer on Linux and macOS
- Improve UX
- Integrate built-in RinstX; add instrument editing and effects
- Integrate Rocoflex; revert theme switcher;  add RVP projects; improve responsiveness
- Add themes switcher [P1]; improve UI/UX and scaling; add experimental phoneme conversion by weights
- Add R1/R2 synth support; improve settings UX; optimize rendering speed
- Align R3 synthesis and editor workflows with 2.3.0

#### Değişenler

- v0.2.1 sürüm etiketi ayarlandı.
- Birleştirilmiş bağımlılık grafiğiyle Cargo.lock eşitlendi.
- Birleştirme sonrası bölme testi nota listesini ödünç alacak şekilde düzeltildi.
- Prepare 1.5.0
- Prepare RynthVX 1.3.0
- Prepare RynthVX 1.2.4
- Cross-compile Apple Silicon packages on macOS 26 Intel
- Use native macOS 26 runners for both architectures
- Build both macOS targets on Apple Silicon runners
- Prepare RynthVX 1.2.3
- Prepare RynthVX 1.2.2
- Prepare RynthVX 1.2.1 and retain the desktop binary in Actions
- Build and publish version tags entirely on GitHub Actions
- Target both Mac architectures with the Apple SDK
- Allow per-platform rebuilds and document 1.2 installation
- Package selectable standalone and VST3 components
- Consolidate vocal imports under the project importer
- Streamline README, link Build guide and Chinese translation
- Add Build guide link, VST3/ARA2 build instructions, and Chinese guide
- Bump version to 1.1.0 with v101 banks, engine parity, and UI fixes
- Update release setup and legacy bank guidance
- Resolve compiler and Clippy warnings
- Exclude concurrent installer work from editor changes
- Unify discovery and consolidate resource management
- Separate diagnostics and fix experimental style ranges
- Cover note overlaps and render completion states
- Name native rounded arithmetic constants
- Use English source messages and preserve localized content
- Use neutral product terminology in source comments

#### Düzeltmeler

- RVP sıfır uzunluklu notaları korunur ve eksik yerelleştirme anahtarları tamamlandı.
- Servis işlem hattı ve düzenleyici modül çiftlerini birleştirme sonrası düzeltildi.
- Birleştirme sonrası paketlenmiş ağırlık yardımcıları geri getirildi.
- Flat şifreli profil ve arşivleri tüm platformlarda okunur; açık şarkı/rap dil bilgisi korunur.
- Vocoder filtresi filtresiz ses eklemeden boşaltılır.
- Varsayılan fonem gücü düzenleme vurgusu olmadan gösterilir.
- Hece başına boşluk son eki sınırları korunur.
- Editörde nota aralığı seçimi ve şarkı sözü gezinmesi iyileştirilir.
- Bağlı işaret notları önceki sözcüğün dilini ve açık fonemleri korur; tek heceli geçersiz kılmalarda otomatik kuyruk heceleri korunur.
- R2 AI sentezi için yerel fonem katalogları zorunlu olur.
- Açık konum atlamaları ve döngü sarmaları korunur; iptal edilen vocoder işçileri güvenle birleştirilir.
- Audio2Score model klasörü seçilebilir ve yükleme hatası yeniden denenebilir; GAME/TIFA ve ilerleme akışı korunur.
- Support cross-platform profile and archive loading
- Check for loaded VST3 modules before requesting host shutdown
- Show release notes and allow verified updates with unsaved projects
- Drain the vocoder filter without adding unfiltered audio
- Show default phoneme strength without edit highlighting
- Preserve per-syllable gap suffix boundaries
- Select note ranges and follow lyric navigation
- Preserve language and authored phonemes across markers
- Require native phoneme catalogues for R2 AI
- Preserve render cursors and join vocoder workers safely
- Select and retry Audio2Score model assets
- Resolve named voice folders and separate NOFS revisions
- Render blank R2 AI lyrics as silence
- Use the voicebank Nyquist frequency throughout decoding
- Apply R2 AI phoneme timing and strength edits
- Align X-SAMPA and Chinese coda timing across score and pitch
- Keep Chinese codas within their syllable timing (#28)
- Allow independent timing for compatible R3 banks
- Defer background editor work until teardown finishes
- Harden rendering and unit selection
- Improve plugin window resizing
- Skip notes that quantize to zero frames before resolving lyrics
- Avoid private track field access in rynthvx-project-check
- Preserve pitch and timing for notes with blank lyrics
- Edit selected arrangement groups, discover Flat voices and restore duration models
- Manage shared pitch files under Pronunciation Models and show default folders
- Discover Flat's shared R2 pitch model and allow a Resources override
- Resolve cross-language X-SAMPA against older voice tables
- Preserve the existing tag target during promotion
- Match SDK integer widths across host platforms
- Resolve bundled synthesis resources independently of the DAW
- Repair recoverable freehand pitch curves before validation
- Keep stale phoneme offsets from failing a render group
- Match SV2 freehand point spacing and stroke reduction
- Box-select and move parameter control points together
- Discover nested Flat singers under library categories
- Align R3 syllable clocks, rest ownership and displayed curves
- Align short rests and consonant trimming with SV2P 2.3.1
- Preserve R3 note retakes and repeated Japanese vowels
- Apply bank EQ and align seeds with submitted frames
- Honor R3 conditioning and execute pre-normalized context layers
- Split written phonemes at Spanish syllable boundaries
- Retain remaining syllables on the final continuation
- Restore completed audio and note state after undo
- Align Windows handle types and remove unused wrappers
- Limit LAB and aspiration settings to vocal exports
- Complete editor translations and disambiguate count messages
- Preserve unavailable vocal modes and foreign settings
- Resolve equal-ranked singers in library source order
- Clamp combined vibrato depth in both pitch paths
- Normalize saved SV2 controls for legacy voices
- Report missing duration models instead of module errors
- Keep unresolved legacy phonemes when saving SVP
- Honor local instrument performance settings
- Default omitted aspiration mode to combined audio
- Improve text-field contrast in dictionary dialogs
- Fill empty lyrics when switching tracks to vocals
- Clear render progress when playback audio is ready
- Preserve stereo unison and choir member variation
- Keep setup footer outside the clipped page area
- Retain module identity in runtime cache
- Discover bundled apps and user libraries
- Find R3 artwork in banks moved from other installs by sniffing PNG shape
- Restore modifier keys, Ctrl+wheel zoom and scaling in DAWs
- Stabilize interface scaling slider
- Lyric box width, shortcut recording, settings casing, rail grip hover, pill gaps
- Style component pills, center phoneme icon, allow right-click close, fix arrangement clamp panic
- Polish parameter pills, popup layering, buffer slider, scroll, and rail hints
- Mandarin compound lyrics, VST tempo sync/DPI/size, gap syllables, import prompt
- Unify instrument piano-roll toolbar with grouped tool pill
- Unlock tempo controls and isolate plugin virtual MIDI input
- Left-align articulation heading
- Suppress piano on assigned instrument tracks
- Recover valid fields from imported resource settings
- Stabilize tooltips resource controls and voice guidance
- Clear stale rendering state when voices unload
- Validate normalization streams and external artwork
- Match Flat profile defaults and model hooks
- Prioritize nearby audio across processed tracks
- Keep streaming responsive and expose live pipeline diagnostics
- Preserve dormant controls across voice generation switches
- Align timeline controls and make synthesis errors copyable
- Match the official take menu and remove liking actions
- Restore extracted group editing and support group note defaults
- Complete editor translations and settings labels
- Bound sticky group tags and size dictionary and confirmation dialogs
- Trim audio clips and unbounded note groups
- Preserve neighboring pitch and publish render visuals early
- Retain SV1 note rules and split long neural rests
- Resolve revisions and prepare bank-local duration models
- Isolate fork preferences and recover damaged settings
- Refine card clipping and toolbar docking
- Match track-strip dragging and refine editor controls
- Apply vocal effects live without restarting playback
- Synchronize effects controls and repair dictionary creation
- Center toolbar SVGs and match SV2 scrollbar backdrops
- Clarify project conversion and restore R3 character artwork
- Align parameter controls and display MIDI audition notes
- Isolate repeated controls and standardize input heights
- Simplify voice presets and constrain dictionary columns
- Preserve track vocal-mode inheritance during edits
- Use stable model fingerprints for persistent vocal renders
- Refine vowels, onset timing and stop codas
- Reduce Notes labels and articulation control sizes
- Track pending audio across streaming and effects
- Prevent note overlaps during placement and resizing
- Restore voice defaults and native pitch migration
- Match Instrument X notes and microphone mixer layout
- Preserve voice renders across mixer-only changes
- Match SV2 phoneme label truncation
- Display cached native source levels
- Export supported tracks from mixed projects
- Match native typography and checkbox geometry
- Scroll vertically while hovering piano keys
- Enlarge text and checkbox controls

#### Performans

- Coalesce live pitch previews and reuse acoustic features
- Index group reuse and publish only affected tracks
- Stream native pitch and reuse graph buffers
- Parallelize unison rendering with native pitch context
- Cache phoneme resources across frame drawing
- Match Instrument X partial render, block cache, and warped splice
- Keep instrument publication work off frame updates
- Pack instrument kernels and streamline graph execution
- Vectorize legacy integer matrix execution

#### Diğer

- Update README.md
- Align native macOS deployment targets with the Rust application
- Explain unavailable instrument performance models during catalog scan
- Initialize English frontend in Japanese phonetics test fixture
- Fix Hall equalizer type inference on macOS
- Port upstream e1d01db transcription, R1/R2 bank and timeline changes
- Port upstream d8e3c9f model-based pronunciation languages
- Port upstream 368b6dd pitch, trace, automation paste, and graph controls
- Update README.md
- Integrate upstream 2.3.1 features and local agent bridge
- Update translations
- UI fixes: track deletion, preset scrolling, knob drag, SV1 migration dialog
- Product Manager: one dialog for voices and instruments
- Instrument X UI: technique articulations, rules and icons
- Instrument X 1.1: sympathetic resonance, per-note dynamics curves, curve handles, parameter series and tone shift
- Instrument X engine: streaming programmes, render workers and articulation vocabularies
- Instrument X projects: dedicated .ixp encoder and exact float round-trip
- Install native .svpk voice packages
- R1 STD: more bank languages, voicing and manual phoneme edits
- Per-voice F0 features, pitch-take enhancement and rap support
- Add audio output device settings and MIDI keyboard input
- Write panics to crash.log
- Unify Product Manager UI, retake pill layout, and widget corner radii
- Align with version 2.3.1
- Add theme editor (Settings > Appearance) with .rvtheme files and built-in themes
- Delete tests directory
- Delete examples directory
- Fix R2 AI Flat voice loading for bundled packages and install roots
- Implement note context menu, English OOV G2P/JSM, and library install updates
- Improve import cleanup detection, silence indicators, and edge auto-scroll
- Implement File, Project, and Transport menu actions, MIDI/UST export, and auto-recovery
- Add silence indicators, import gap cleanup, and SV1 project conversion
- Improve synthesis alignment, R2/R3 compatibility, UI clamps, and branding
- Add SV2P Auto-Process, Modify, and Transport menu tools and modals
- Add localized labels for recent files, group tools, and audio analysis
- Wire tempo detection and note extraction into storage and UI
- Implement SV2-aligned tempo detection and note extraction
- Implement arrangement group context menu and editing tools
- Add Open Recent project menu and history persistence
- Add Follow Playhead option in Transport menu and preferences
- Highlight time signature and tempo rows with hover ghosts
- Highlight manually edited phonemes and overrides in green
- Attach Japanese vowel and nasal codas across syllable boundaries
- Match SV2 zero weights for uncurved and off-note pitch frames
- Hash converted F0 noise tokens using model spellings
- Match native floating-point math in portable modules
- Load portable synthesis providers
- Translate the upstream README into English
- Keep research and development utilities out of the application repository
- Preserve phrase rests and refine editor controls
- Migrate legacy phonemes and validate pronunciation while editing
- Restore model-aware SV2 phoneme conversion and stable alphabet switching
- Apply per-track volume and pan live during fader edits
- Space timeline bar labels according to zoom
- Keep phoneme overrides neutral and honor fixed timing boundaries
- Keep persisted editor metadata out of voice synthesis options
- Restore live mixer knob readouts and add speed-sensitive baseline snapping
- Preserve grace notes and resolve remaining overlaps during MIDI cleanup
- Allow switching existing tracks between voice and instrument
- Add MIDI track types and explicit overlap cleanup choices
- Keep instrument and voice DNNIs in their respective catalogs
- Support version 2 instrument room packs

## [v0.2.0] - 2026-12-29

Release: [v0.2.0](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.0)

### English

#### Added

- Unify VokalEdit data path and migrate legacy folders

#### Changed

- Prepare v0.2.0
- Rename visible RynthV references to VokalEdit

#### Fixed

- Limit Unix path tests to Unix
- Clean only VokalEdit paths and filter no-release notes

### Türkçe

#### Eklenen

- Veri yolu tek VokalEdit klasöründe toplanır; eski RynthV ve RynthVX klasörleri açılışta taşınır.

#### Değişenler

- v0.2.0 sürüm etiketi ayarlanır; geçici uygulama dosyaları kaldırılır.
- Arayüz, ayar, dosya ilişkilendirme ve paketleme metinleri VokalEdit olur; yasal RynthVX atfı korunur.

#### Düzeltmeler

- Unix varsayılan veri yolu testleri yalnızca Unix'te çalışır; Windows testleri geçer ve tanılama dosyaları kaldırılır.
- Kaldırma yalnızca yeni VokalEdit verisini temizler; CHANGELOG no-release commit'lerini atlar.

## [v0.1.99] - 2026-12-29

Release: [v0.1.99](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.99)

### English

#### Added

- Prompt before download and ship v0.1.99
- Add update confirmation and progress window states

#### Changed

- Record test failure lines [no-release]
- Read test failure lines 3 [no-release]
- Record test failure details [no-release]
- Read test failure details [no-release]
- Read test failure [no-release]
- Stage updater patch [no-release]

#### Fixed

- Update stale F0 cleanup test expectation and remove CI diagnostics
- Check manually without downloading and confirm before download
- Clean vocoder F0 and fall back to silence per note group [no-release]

### Türkçe

#### Eklenen

- Güncellemeleri kontrol et artık indirmeden önce onay ister; onay penceresi ve ilerleme çubuğu eklendi. Sürüm v0.1.99.
- Dört durumlu güncelleme penceresi ekle: onay, indirme, kurulum ve güncel.

#### Değişenler

- Test hatası satırları.
- Test hatası satırları.
- Test hatası ayrıntıları.
- Test hatası ayrıntıları.
- Test hatası kaydı.
- Güncelleleyici yamasını uygulamak için geçici dosyalar eklendi.

#### Düzeltmeler

- Vocoder F0 temizleme testi beklenen değerleri güncellendi; geçici CI teşhis dosyaları kaldırıldı. v0.1.99 yayınlanır.
- Manuel güncelleme kontrolü indirme yapmaz; indirme yalnızca Şimdi güncelle onayından sonra başlar.
- Vocoder F0 verisini temizle ve bozuk nota grubu için sessizlik yedeği ekle

## [v0.1.98] - 2026-12-29

Release: [v0.1.98](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.98)

### English

#### Changed

- Set RELEASE_TAG to v0.1.98

#### Fixed

- Use egui content rect for phone layout
- Decide phone layout from full window width

### Türkçe

#### Değişenler

- RELEASE_TAG v0.1.98 olarak ayarlandı.

#### Düzeltmeler

- Telefon yerleşimi için egui içerik alanı genişliği kullanılıyor.
- Telefon yerleşimi kararı tam pencere genişliğine göre veriliyor.

## [v0.1.97] - 2026-12-29

Release: [v0.1.97](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.97)

### English

#### Added

- Restore Turkish in note and voice language lists
- Add deterministic table-driven Turkish vocal frontend

#### Changed

- Set RELEASE_TAG to v0.1.97

### Türkçe

#### Eklenen

- Türkçe nota dili ve ses bankası dili listelerinde ayrı seçenek olarak geri eklendi; dönüşüm yalnızca Türkçe seçilince çalışır.
- Türkçe vokal/fonem dönüşümü SynthV Flat tablolarına uyan dört katmanlı deterministik sistemle yeniden eklendi; ğ sessiz, e düz e., dil override yok ve tokenler banka tablosundan ad ile okunuyor.

#### Değişenler

- RELEASE_TAG v0.1.97 olarak ayarlandı.

## [v0.1.96] - 2026-12-28

Release: [v0.1.96](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.96)

### English

#### Changed

- Set RELEASE_TAG to v0.1.96
- Remove Turkish vocal option and adaptation notice
- Remove Turkish vocal frontend and assets

### Türkçe

#### Değişenler

- RELEASE_TAG v0.1.96 olarak ayarlandı.
- Türkçe vokal seçeneği, uyarlama bildirimi ve ilgili belgeler kaldırıldı; Türkçe arayüz çevirisi korundu.
- Eski Türkçe vokal/fonem ön yüzü, sözlük ve ses assetleri tamamen kaldırıldı.

## [v0.1.95] - 2026-12-28

Release: [v0.1.95](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.95)

### English

#### Added

- Add Midnight website palette as the default theme

#### Changed

- Trigger v0.1.95 release build
- Add Turkish v0.1.94 details [skip ci] [no-release]

#### Fixed

- Fix progress bar borrows and first-run text color token

### Türkçe

#### Eklenen

- VokalEdit web sitesi paleti Midnight teması olarak eklendi ve varsayılan yapıldı; paneller, diyaloglar, piano roll, nota blokları, çalma imleci, Extract Notes, ayarlar, ses bankası, kurucu ve güncelleme penceresi yeni palete geçirildi; eski ayarlar geçirilirken kullanıcı temaları korunuyor; palet, kontrast ve migrasyon testleri eklendi; RELEASE_TAG v0.1.95 yapıldı.

#### Değişenler

- v0.1.95 sürüm derlemesini başlatır.
- v0.1.94 Türkçe değişiklik kaydı ayrıntıları eklendi.

#### Düzeltmeler

- İlerleme çubuklarındaki ödünç alma ve ilk kurulum metin rengi derleme hataları giderildi.

## [v0.1.94] - 2026-12-28

Release: [v0.1.94](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.94)

### English

#### Changed

- Set RELEASE_TAG to v0.1.94 for the release build

#### Fixed

- Type the Japanese realization buffers
- Compare target candidate part by value
- Keep l/r sounds and use yu for ü in Japanese banks
- Turkish phoneme round 3: coda l/r stay as r in Japanese banks instead of being dropped; an internal coda r takes an epenthetic u (kalp -> ka-ru-p, nasılsın -> na-sı-ru-sı-N), while word-final r/l stay consonant-only (bir -> b i r, gel -> g e r). A coda consonant after nasal N stays consonant-only (şanslıyım -> sha-N-s-ri-yi-N). Turkish ü maps to "y u" ("yu") in Japanese banks; English keeps "uw". Added tests for çok, çocuk, çiçek, çay, çorba, çanta and an l/r loss guard.

### Türkçe

#### Değişenler

- Sürüm derlemesi için RELEASE_TAG v0.1.94 olarak ayarlandı.

#### Düzeltmeler

- Japonca uyarlama ve aday döngüsündeki çıktı tamponları Vec<String> olarak tiplendirildi; aday parçası karşılaştırması &str ile yapılıyor.
- Türkçe fonem kalitesi tur 3: Japonca bankalarda coda l/r artık düşmüyor, r olarak kalıyor; kelime içi coda r'den sonra u ünlüsü ekleniyor (kalp -> ka-ru-p, nasılsın -> na-sı-ru-sı-N), kelime sonu r/l ise ünlüsüz kalıyor (bir -> b i r, gel -> g e r). N'den sonra gelen coda ünsüzü ünlü almıyor (şanslıyım -> sha-N-s-ri-yi-N). Türkçe ü Japonca bankalarda "y u" ("yu") ile temsil ediliyor; İngilizcede "uw" kalıyor. çok, çocuk, çiçek, çay, çorba, çanta ve l/r kaybı testleri eklendi.

## [v0.1.93] - 2026-12-28

Release: [v0.1.93](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.93)

### English

#### Changed

- Set RELEASE_TAG to v0.1.93 for the release build

#### Fixed

- Stop adding an extra vowel to word-final consonants

### Türkçe

#### Değişenler

- Sürüm derlemesi için RELEASE_TAG v0.1.93 olarak ayarlandı.

#### Düzeltmeler

- Türkçe fonem kalitesi tur 2: "üç" artık tek hece ve sonunda ek ünlü yok; Japonca bankalarda ü düz "u" yerine ön ünlü "i" ile temsil ediliyor, İngilizcede "uw" kalıyor. İstenen 24 kelimelik test tablosu ve İngilizce/Japonca banka fonem listesi kontrolleri eklendi.

## [v0.1.92] - 2026-12-28

Release: [v0.1.92](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.92)

### English

#### Added

- Polish Turkish installer and release notes, set v0.1.92
- Add complete natural Turkish interface and language selector

#### Changed

- Update Turkish installer string expectations
- Set RELEASE_TAG to v0.1.92 and Turkish release notes in build workflow

#### Fixed

- Localize remaining tuner, update window, voicebank and status texts

### Türkçe

#### Eklenen

- Kurucu, güncelleyici ve kaldırıcı metinleri doğal Türkçeye kavuşturuldu; sürüm notları indirme talimatlarıyla birlikte çift dilli hale getirildi ve RELEASE_TAG v0.1.92 olarak ayarlandı.
- Türkçe, Ayarlar > Genel > Arayüz Dili bölümünde yerleşik dil olarak seçilebiliyor; seçim hemen uygulanıyor ve tercihlerle kalıcı kaydediliyor. Sözlüğün tamamı 2839 doğal Türkçe girdiye çıkarıldı; anahtar ve yer tutucu eşitliği, boş veya çevrilmemiş değer, eksik anahtar geri dönüşü ve dil kalıcılığı için ekransız testler eklendi.

#### Değişenler

- Kurucu metinleri doğal Türkçeye çevrildiği için ilgili test beklentileri güncellendi.
- Sürüm derlemesi için RELEASE_TAG v0.1.92 olarak ayarlandı ve sürüm notlarına Türkçe metinler eklendi.

#### Düzeltmeler

- Ayar aracı aşamaları, güncelleme penceresi başlığı, ses bankası rol etiketleri, GPU profil adları, kayıt durumları, güncelleyici hata ayrıntıları ve parametre durum mesajları çeviri sözlüğünden geçirildi.

## [v0.1.91] - 2026-12-28

Release: [v0.1.91](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.91)

### English

#### Changed

- Restore qemu-x86_64 in v0.1.91 release workflow messages
- Set RELEASE_TAG to v0.1.91 for the release build

#### Fixed

- Recover GAME DirectML out-of-memory errors on the GPU or CPU

### Türkçe

#### Değişenler

- v0.1.91 sürüm iş akışı mesajlarında qemu-x86_64 adı geri getirildi.
- Sürüm derlemesi için RELEASE_TAG v0.1.91 olarak ayarlandı.

#### Düzeltmeler

- GAME DirectML bellek hatası için graph fusion kapatıldı; OOM durumunda GPU'da düşük bellek ayarlarıyla bir kez, sonra AVX2 CPU'da bir kez deneme ve net hata mesajı eklendi; model seçicide 8 GB kartlar için Büyük model uyarısı var.

## [v0.1.90] - 2026-12-27

Release: [v0.1.90](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.90)

### English

#### Changed

- Fix build workflow copy and startup log messages
- Set RELEASE_TAG to v0.1.90 for the release build

#### Fixed

- Map Turkish phonemes to each voicebank phoneme set

### Türkçe

#### Değişenler

- Derleme iş akışındaki kopyalama ve başlangıç günlük satırları düzeltildi.
- Sürüm derlemesi için RELEASE_TAG v0.1.90 olarak ayarlandı.

#### Düzeltmeler

- Türkçe fonem kuralları artık yalnızca dil Türkçe seçiliyken uygulanıyor; hedefler banka fonem listesine göre doğrulanıp tek kez eşleniyor, İngilizce/Japonca setlerde çift fonem ve kırmızı ünlem oluşmuyor. Uyarlama bilgisi arayüzde küçük satırla gösteriliyor; gerçek ses bankalarıyla duman testi bu ortamda yapılamadı.

## [v0.1.89] - 2026-12-27

Release: [v0.1.89](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.89)

### English

#### Changed

- Set RELEASE_TAG to v0.1.89 for the release build

#### Fixed

- Keep large-project render groups alive while waiting for the vocoder

### Türkçe

#### Değişenler

- Sürüm derlemesi için RELEASE_TAG v0.1.89 olarak ayarlandı.

#### Düzeltmeler

- Büyük projelerde not grupları vocoder sırasında beklerken artık düşmüyor; tek paylaşılan adil kuyruklu vocoder işçisi, gerçek ilerlemeye bakan ve kuyruktakileri muaf tutan ölçekli sayaç, 2 denemelik yeniden kuyruk, ölü/takılı işçi tespiti ve hazırlık hatasında hızlı düşüş eklendi.

## [v0.1.88] - 2026-12-27

Release: [v0.1.88](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.88)

### English

#### Added

- Run GAME note extraction on the GPU with DirectML

### Türkçe

#### Eklenen

- GAME nota çıkarımı DirectML ile GPU üzerinde çalışıyor; GPU/CPU seçimi, cihaz adı, DirectML'den CPU'ya ve gerekirse SynthV'ye düşüş eklendi.

## [v0.1.87] - 2026-12-27

Release: [v0.1.87](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.87)

### English

#### Fixed

- Extract bundled ONNX Runtime with Python on the Windows runner
- Pin Linux release build to Ubuntu 24.04 for x86-64 baseline
- Load ONNX Runtime only for GAME so pre-AVX2 CPUs start

### Türkçe

#### Düzeltmeler

- Windows paketinde ONNX Runtime arşivi Python ile açılıyor
- Linux sürüm derlemesi x86-64 temelini korumak için Ubuntu 24.04'e sabitlendi
- ONNX Runtime yalnızca GAME için yüklendi; AVX2 olmayan işlemciler artık açılıyor

## [v0.1.86] - 2026-12-27

Release: [v0.1.86](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.86)

### English

#### Added

- Add GAME audio-to-note engine and engine comparison

#### Fixed

- Keep GAME model download desktop-only and refresh lock in bash

### Türkçe

#### Eklenen

- Sesden nota çıkarmaya ikinci motor olarak GAME eklendi. Opsiyonel

#### Düzeltmeler

- GAME modeli indirme ve zip kurulumu yalnızca masaüstünde derlenir;

## [v0.1.85] - 2026-12-27

Release: [v0.1.85](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.85)

### English

#### Other

- Add drag-and-drop audio import to the window and arrangement

### Türkçe

#### Diğer

- Pencereye ve aranjmana sürüklenen WAV, MP3, FLAC, OGG ve AIFF dosyaları mevcut ses çözücüsünden geçerek içe alınır. Birden çok dosya ayrı track olur ve tek geri alma ile geri alınır; karışık ve desteklenmeyen bırakmalar korunur, ipucu katmanı eklendi ve proje bırakmaları aynı kaldı.

## [v0.1.84] - 2026-12-27

Release: [v0.1.84](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.84)

### English

#### Added

- Dark installer wizard, update window, and Linux Rust installer

### Türkçe

#### Eklenen

- Windows kurucu ve kaldırıcı onaylanan altı ekranlı koyu egui sihirbazı olarak yeniden yapıldı; güncelleme penceresi eklendi ve Linux Rust kurucu/kaldırıcı eklendi. Sessiz bayraklar ve kaldırmada veriyi koruma/temizleme davranışı korundu. Linux kurucu arşive eklendi ve Android APK kaldırıldı.

## [v0.1.83] - 2026-12-26

Release: [v0.1.83](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.83)

### English

#### Added

- Rework growl into a real pitch-locked subharmonic voice

### Türkçe

#### Eklenen

- Growl artık geniş bant gürültü eklemiyor; f0/2 ve f0/3'e kilitli, vibrato ve pitch curve izleyen, Roughness ile jitter/shimmer alan ve Pitch depth ile formantları düşüren gerçek bir growl katmanı üretiyor. Eski proje eşlemesi ve Amount 0 davranışı korundu; sürüm v0.1.83.

## [v0.1.82] - 2026-12-26

Release: [v0.1.82](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.82)

### English

#### Added

- Add Windows installer, Linux install script and silent updater

### Türkçe

#### Eklenen

- Rust Windows kurucu, Linux install.sh, sessiz güncelleyici, Ayarlar güncelleme bölümü ve Türkçe çeviriler eklendi; v0.1.82 hazırlandı.

## [v0.1.81] - 2026-12-26

Release: [v0.1.81](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.81)

### English

#### Added

- Replace growl with synthesis-output Growl v2 engine

### Türkçe

#### Eklenen

- Growl v2 sentez çıkışı motoru ve Amount, Roughness, Pitch depth, Mix kontrolleri ile Light, Medium, Heavy, False-cord preset'leri eklendi.

## [v0.1.80] - 2026-12-26

Release: [v0.1.80](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.80)

### English

#### Changed

- Rewrite README files from scratch [no-release]

#### Fixed

- Open SVP files with zero-duration notes and short MIDI time signatures

### Türkçe

#### Değişenler

- README dosyaları sıfırdan özgün metinle yeniden yazıldı

#### Düzeltmeler

- Open SVP files with zero-duration notes and short MIDI time signatures

## [v0.1.79] - 2026-12-26

Release: [v0.1.79](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.79)

### English

#### Changed

- Normalize Windows path separators in merge conflict test [no-release]
- Unify README language badge style [no-release]
- Use badges for README language switch [no-release]

#### Fixed

- Merge sfpks updates and surface stalled renders
- Merge sfpks updates and surface stalled renders
- Merge sfpks updates and surface stalled renders [no-release]

### Türkçe

#### Değişenler

- Normalize Windows path separators in merge conflict test [no-release]
- README dil rozeti diğer rozetlerle aynı biçime getirildi
- README dil geçişi için rozet kullanıldı

#### Düzeltmeler

- Flat .sfpks güncellemeleri mevcut bankalarla birleştirilir, model çakışmaları tam yolları gösterir, render hazırlığı vocoder'a CPU bırakır ve takılan render açık bir zaman aşımı hatası verir.
- Flat .sfpks güncellemeleri mevcut bankalarla birleştirilir, model çakışmaları tam yolları gösterir, render hazırlığı vocoder'a CPU bırakır ve takılan render açık bir zaman aşımı hatası verir.
- Merge sfpks updates and surface stalled renders [no-release]

## [v0.1.78] - 2026-12-26

Release: [v0.1.78](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.78)

### English

#### Added

- Replace old marks with approved VE logo and banner [no-release]
- Add bilingual changelog generator [no-release]
- Add Return to Start on Stop toggle and Turkish lines [no-release]
- Fix same-pitch syllable segmentation and add Detail ratio [no-release]
- Add Split Note action and shortcut [no-release]

#### Changed

- V0.1.78 with new VE logo and banner branding
- Document commit trailers and changelog generator [no-release]
- Run changelog generator in release job [no-release]
- Restore .gitignore and trigger CI build for transport toggle [no-release]
- Remove auto-tuning patch helpers [no-release]
- Remove Split Note patch helpers [no-release]

#### Fixed

- Stabilise extracted tuning curve [no-release]

#### Other

- Delete README.zh-CN.md
- Stage auto-tuning stabilisation patch [no-release]
- Stage Split Note patch [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R1 STD test: generated pitch holds note frequencies [no-release]
- Piano tests: verify equal-tempered pitch in cents [no-release]
- Piano playback: follow tuning, detune and pitch edits [no-release]
- Piano score: accept fractional MIDI pitch [no-release]

### Türkçe

#### Eklenen

- Eski R+V logoları onaylı VE logosuyla ve banner ile değiştirildi
- Commit geçmişinden İngilizce ve Türkçe sürüm değişiklik kaydı üreten oluşturucu eklendi
- Add Return to Start on Stop toggle and Turkish lines [no-release]
- Fix same-pitch syllable segmentation and add Detail ratio [no-release]
- Add Split Note action and shortcut [no-release]

#### Değişenler

- V0.1.78 with new VE logo and banner branding
- Commit mesajı kuralları ve değişiklik kaydı oluşturucu README'ye eklendi
- Değişiklik kaydı oluşturucu release işine eklendi
- Restore .gitignore and trigger CI build for transport toggle [no-release]
- Remove auto-tuning patch helpers [no-release]
- Remove Split Note patch helpers [no-release]

#### Düzeltmeler

- Stabilise extracted tuning curve [no-release]

#### Diğer

- Delete README.zh-CN.md
- Stage auto-tuning stabilisation patch [no-release]
- Stage Split Note patch [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R1 STD test: generated pitch holds note frequencies [no-release]
- Piano tests: verify equal-tempered pitch in cents [no-release]
- Piano playback: follow tuning, detune and pitch edits [no-release]
- Piano score: accept fractional MIDI pitch [no-release]

## [v0.1.77] - 2026-12-26

Release: [v0.1.77](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.77)

### English

#### Added

- Add bilingual changelog generator [no-release]
- Add Return to Start on Stop toggle and Turkish lines [no-release]
- Fix same-pitch syllable segmentation and add Detail ratio [no-release]
- Add Split Note action and shortcut [no-release]

#### Changed

- Document commit trailers and changelog generator [no-release]
- Run changelog generator in release job [no-release]
- Restore .gitignore and trigger CI build for transport toggle [no-release]
- Remove auto-tuning patch helpers [no-release]
- Remove Split Note patch helpers [no-release]

#### Fixed

- Stabilise extracted tuning curve [no-release]

#### Other

- Delete README.zh-CN.md
- Stage auto-tuning stabilisation patch [no-release]
- Stage Split Note patch [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R1 STD test: generated pitch holds note frequencies [no-release]
- Piano tests: verify equal-tempered pitch in cents [no-release]
- Piano playback: follow tuning, detune and pitch edits [no-release]
- Piano score: accept fractional MIDI pitch [no-release]
- Release v0.1.77: Turkish pronunciation quality pass
- Turkish pronunciation quality pass and v0.1.77 version bump
- Retry v0.1.77 patch apply without workflow change
- Stage v0.1.77 Turkish patch parts 2/2
- Stage v0.1.77 Turkish patch parts 1/2

### Türkçe

#### Eklenen

- Commit geçmişinden İngilizce ve Türkçe sürüm değişiklik kaydı üreten oluşturucu eklendi
- Add Return to Start on Stop toggle and Turkish lines [no-release]
- Fix same-pitch syllable segmentation and add Detail ratio [no-release]
- Add Split Note action and shortcut [no-release]

#### Değişenler

- Commit mesajı kuralları ve değişiklik kaydı oluşturucu README'ye eklendi
- Değişiklik kaydı oluşturucu release işine eklendi
- Restore .gitignore and trigger CI build for transport toggle [no-release]
- Remove auto-tuning patch helpers [no-release]
- Remove Split Note patch helpers [no-release]

#### Düzeltmeler

- Stabilise extracted tuning curve [no-release]

#### Diğer

- Delete README.zh-CN.md
- Stage auto-tuning stabilisation patch [no-release]
- Stage Split Note patch [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R2 STD test: default baseline holds note frequencies [no-release]
- R1 STD test: generated pitch holds note frequencies [no-release]
- Piano tests: verify equal-tempered pitch in cents [no-release]
- Piano playback: follow tuning, detune and pitch edits [no-release]
- Piano score: accept fractional MIDI pitch [no-release]
- Release v0.1.77: Turkish pronunciation quality pass
- Turkish pronunciation quality pass and v0.1.77 version bump
- Retry v0.1.77 patch apply without workflow change
- Stage v0.1.77 Turkish patch parts 2/2
- Stage v0.1.77 Turkish patch parts 1/2

## [v0.1.76] - 2026-12-25

Release: [v0.1.76](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.76)

- Voice and synthesis fixes: R3 voice settings and extended vocal modes, independent timing for compatible R3 banks, R2 AI phoneme timing and strength edits, blank R2 AI lyrics rendered as silence, R2 STD decoding with the voicebank Nyquist frequency, embedded pitch models for R2 and legacy banks, R2 STD timing preview, R1 consonant controls and shared language tables, harder rendering and unit selection, zero-frame notes skipped before lyric resolution, blank-lyrics pitch/timing preserved, and stale phoneme offsets no longer failing render groups.
- Pronunciation and timing fixes: Chinese coda timing aligned across score and pitch, cross-language X-SAMPA resolved against older voice tables, Spanish written phonemes split at Spanish syllable boundaries, and remaining syllables kept on the final continuation.
- Voice library and resources: nested Flat singers discovered under library categories, named voice folders resolved with separate NOFS revision identity, Flat shared R2 pitch model discovery and Resources override, shared pitch files managed under Pronunciation Models, and duration model availability restored.
- Editor and UI: global settings search, unified instrument drawing tools, instrument dynamics drawing and editing, freehand curve spacing and stroke reduction, box-select and move parameter points together, repair of recoverable freehand curves, selected arrangement group editing, piano eraser, script shortcuts, volume scrolling, theme colors on voice controls, contextual shortcuts with status bar toggle, SV1 manual pitch markers and unified zoom visibility, installed dictionary import, translation file discovery, VST3 editor hosting on macOS and Linux with window resize, teardown, resource lookup and integer width fixes, Product Manager track type switching, and a project-check private field fix.
- Kept VokalEdit's existing native Rust project converter. Upstream also replaced the Node.js converter with native Rust in this range, but VokalEdit already had its own native converter and tests; the merge conflict kept the VokalEdit implementation, and the unused Node.js assets were removed.
- Skipped the upstream automatic updater and tag-release workflow. The updater points at RynthVX releases and installers, not VokalEdit's zip/tar.gz release flow; VokalEdit keeps its own `build.yml` release flow. No license or activation patch was present in these 45 commits.


- Turkish vocal/phoneme work, separate piano-roll and arrangement snap settings, GPU/Vulkan and compute-device settings, growl, neural tuner, encrypted Flat voicebank decryption on Linux and macOS, voicebank installation, Extract Notes, About version display, bilingual changelog, `build.yml` version stamping and the v0.1.75 `+` split and manual `-` sustain fixes remain in place.
- The Cargo cache path in `build.yml` was corrected to `~/.cargo/git/db`.


- The merge conflicts kept the VokalEdit side and added the upstream fixes around it. Local `cargo test --lib` passes all 299 tests, including the v0.1.75 pronunciation and manual sustain regressions. Cloud Build produces the Windows zip and Linux tar.gz release packages.



- Ses ve sentez düzeltmeleri: R3 ses ayarları ve genişletilmiş vokal modları, uyumlu R3 bankaları için bağımsız zamanlama, R2 AI fonem zamanlama ve güç düzenlemeleri, boş R2 AI şarkı sözlerinin sessiz olarak işlenmesi, R2 STD çözümlemede ses bankası Nyquist frekansı, R2 ve eski bankalar için gömülü perde modelleri, R2 STD zamanlama önizlemesi, R1 ünsüz kontrolleri ve ortak dil tabloları, daha sağlam render ve birim seçimi, sıfır kareye düşen notaların söz çözümünden önce atlanması, boş sözlerde perde ve zamanlamanın korunması ve eski fonem ofsetlerinin render grubunu artık bozmaması.
- Telaffuz ve zamanlama düzeltmeleri: Çince koda zamanlamasının skor ve perde arasında hizalanması, eski ses tablolarına karşı diller arası X-SAMPA çözümü, İspanyolca yazılı fonemlerin İspanyolca hece sınırlarında bölünmesi ve kalan hecelerin son devam notasında korunması.
- Ses kütüphanesi ve kaynaklar: kütüphane kategorileri altındaki iç içe Flat şarkıcılarının bulunması, adlandırılmış ses klasörlerinin ayrı NOFS revizyon kimliğiyle çözülmesi, Flat ortak R2 perde modelinin bulunması ve Kaynaklar geçersiz kılması, Telaffuz Modelleri altında ortak perde dosyalarının yönetimi ve süre modeli kullanılabilirliğinin geri getirilmesi.
- Düzenleyici ve arayüz: genel ayar araması, birleştirilmiş enstrüman çizim araçları, enstrüman dinamik çizimi ve düzenlemesi, serbest perde eğrisi aralığı ve çizgi azaltma, parametre kontrol noktalarını kutuyla seçip birlikte taşıma, kurtarılabilir serbest eğrilerin onarılması, seçili aranjman gruplarını düzenleme, piyano silgisi, script kısayolları, ses kaydırma, ses kontrollerinde tema renkleri, bağlamsal kısayollar ve durum çubuğu seçeneği, SV1 manuel perde işaretleri ve birleşik yakınlaştırma görünürlüğü, yüklü sözlük içe aktarma, çeviri dosyası keşfi, macOS ve Linux'ta VST3 düzenleyici barındırma ile pencere boyutlandırma, kapanış, kaynak arama ve tamsayı genişliği düzeltmeleri, Ürün Yöneticisi'nde parça türü değiştirme ve proje denetimindeki özel alan düzeltmesi.
- VokalEdit'in mevcut yerel Rust proje dönüştürücüsü korundu. Upstream de bu aralıkta Node.js dönüştürücüsünü yerel Rust ile değiştirdi, ancak VokalEdit'te zaten kendi yerel dönüştürücüsü ve testleri vardı; çakışmada VokalEdit uygulaması korundu ve kullanılmayan Node.js dosyaları kaldırıldı.
- Upstream otomatik güncelleyici ve etiket release iş akışı alınmadı. Güncelleyici RynthVX release ve kurulum dosyalarını gösteriyor; VokalEdit kendi zip/tar.gz release akışını kullanıyor. Bu 45 commit içinde lisans veya aktivasyon yaması yoktu.


- Türkçe vokal/fonem çalışmaları, ayrı piyano rulosu ve aranjman snap ayarları, GPU/Vulkan ve hesaplama cihazı ayarları, growl, sinirsel tuner, Linux ve macOS'ta şifreli Flat ses bankası çözme, ses bankası yükleme, Extract Notes, Hakkında sürüm gösterimi, çift dilli değişiklik kaydı, `build.yml` sürüm damgası ve v0.1.75 `+` bölme ile elle `-` uzatma düzeltmeleri yerinde kaldı.
- `build.yml` içindeki Cargo önbellek yolu `~/.cargo/git/db` olarak düzeltildi.


- Çakışmalarda VokalEdit tarafı korundu ve upstream düzeltmeleri çevresine eklendi. Yerel `cargo test --lib` 299 testin tamamını geçti; v0.1.75 telaffuz ve elle uzatma regresyon testleri dahil. Bulut Build Windows zip ve Linux tar.gz release paketlerini üretiyor.

## [v0.1.75] - 2026-12-25

Release: [v0.1.75](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.75)

- Help > About now shows the real release version (`v0.1.75` in the header pill, `0.1.75` in the Version row). The build workflow stamps `RELEASE_TAG` into `Cargo.toml` and `Cargo.lock` before building and fails if the version was not updated, so the About dialog stays in sync with releases.
- A `+` note after a single-syllable word with no whole syllable left splits the last syllable at its vowel, like SynthV Flat: the word keeps the phones up to and including the vowel and `+` receives the rest as a normal kind-0 note with its own phonemes. Open syllables fall back to a sustain, following `+` notes sustain, disconnected `+` still errors, and whole-syllable distribution for multi-syllable words is unchanged. Works for English, Turkish and all supported languages, dictionary entries, manual phonemes and X-SAMPA.
- Connected `-` and `+` markers inherit the language of the word before them, so a word with a note language override or dictionary language no longer leaves markers in the track language; fixes the red `!` on `+` and the silent/dropped manually typed `-` sustain.
- Manual phonemes are applied before marker distribution, so a word with manual/X-SAMPA phonemes splits at its vowel and an empty `-` note between manually typed notes stays a linked sustain.
- Regression tests through the real pronunciation path cover `always`, `-`, `+` (`ao` + `l w ey z`), closed last syllables (`heart`, `world`), whole-syllable words (`today`, `window`), open syllables (`see`, `do`), manual and X-SAMPA overrides, Turkish `ev`/`gel` with `+`, and a manually typed `always` (`ao`), `-`, `+` (`l w ey z`) score whose sustain is linked to the preceding note with audio records on all three notes.
- Yardım > Hakkında artık gerçek sürümü gösteriyor (başlıkta `v0.1.75`, Sürüm satırında `0.1.75`). Derleme iş akışı `RELEASE_TAG` değerini derlemeden önce `Cargo.toml` ve `Cargo.lock` dosyalarına yazıyor ve güncellenmezse hata veriyor.
- Tek heceli kelimeden sonra dağıtılacak bütün hece kalmadığında `+` notası son heceyi ünlüsünde bölüyor: kelime ünlüye kadar olan fonemleri tutuyor, `+` kalan kısmı kendi fonemleriyle normal tür 0 nota olarak alıyor. Açık heceler uzatmaya düşüyor, sonraki `+` notaları uzatıyor, bağlantısız `+` yine hata veriyor ve çok heceli kelimelerde bütün hece dağıtımı değişmiyor. İngilizce, Türkçe ve tüm desteklenen diller, sözlük girdileri, elle girilen fonemler ve X-SAMPA için çalışıyor.
- Bağlantılı `-` ve `+` işaretleri önlerindeki kelimenin dilini devralıyor; not dil geçersiz kılma veya sözlük dili farklı olduğunda işaretler parça dilinde kalmıyor, `+` üzerindeki kırmızı `!` ve elle fonem girilen sessiz/düşen `-` uzatması düzeltiliyor.
- Elle girilen fonemler işaret dağıtımından önce uygulanıyor; elle veya X-SAMPA fonemi girilen kelime ünlüsünde bölünüyor ve arada boş `-` notası bağlı uzatma olarak kalıyor.
- Gerçek telaffuz yoluyla regresyon testleri `always`, `-`, `+` (`ao` + `l w ey z`), kapalı son heceler (`heart`, `world`), bütün heceli kelimeler (`today`, `window`), açık heceler (`see`, `do`), elle ve X-SAMPA geçersiz kılmaları, `+` ile Türkçe `ev`/`gel` ve elle `always` (`ao`), `-`, `+` (`l w ey z`) notalarının önceki notaya bağlı uzatma ve üç notada da ses kaydı üretmesini kapsıyor.

## [v0.1.74] - 2026-12-24

Release: [v0.1.74](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.74)

- Encrypted Flat voicebanks (`.sfpk`, `.sfpks` and Flat bank folders) now decrypt and load on Linux and macOS, like on Windows, so an encrypted Kasane Teto AI 2 bank is loadable and Load Voice is enabled. Decryption uses pure-Rust AES-256-CBC with PKCS#7 padding and the same key and IV rules as the Windows bcrypt path. The "Convert encrypted Flat archives to the plaintext format before loading on this platform" error is removed; corrupt archives give a clear decryption error instead.
- Tests decode known AES-256-CBC ciphertext on every platform, including a full PKCS#7 padding block, malformed input and bad padding, and load an encrypted `.nofs` profile.
- Şifreli Flat ses bankaları (`.sfpk`, `.sfpks` ve Flat banka klasörleri) artık Windows'taki gibi Linux ve macOS'ta da şifresi çözülüp yükleniyor; şifreli Kasane Teto AI 2 bankası yüklenebilir oluyor ve Ses Yükle düğmesi etkinleşiyor. Şifre çözme, Windows bcrypt yoluyla aynı anahtar ve IV kurallarıyla saf Rust AES-256-CBC ve PKCS#7 dolgusu kullanıyor. "Convert encrypted Flat archives to the plaintext format before loading on this platform" hatası kaldırıldı; bozuk arşivler artık açık bir şifre çözme hatası veriyor.
- Testler bilinen AES-256-CBC şifreli metnini her platformda çözüyor; tam PKCS#7 dolgu bloğu, hatalı girdi ve bozuk dolgu ile şifreli bir `.nofs` profilinin yüklenmesini kapsıyor.

## [v0.1.73] - 2026-12-24

Release: [v0.1.73](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.73)

- Piano roll and arrangement snapping now have separate on/off toggles and separate grids. Piano roll offers 1/4 to 1/128 notes and 1/4 to 1/64 triplets (default 1/16). Arrangement offers Bar, 1/2 to 1/16 notes and triplets (default 1/4 note = one beat).
- Each pane uses its own grid for editing, paste, seeking, grid lines and rulers. The arrangement snap candidate order stays grid step, bar start, next bar. `Ctrl+G` uses the piano roll grid. Graph point snapping still uses its own preference.
- Old saved view states load with serde defaults; regression tests cover independent toggles/grids, custom-step candidate order, `Ctrl+G` grid and old saves.
- Piano roll ve aranjman snap ayarları artık ayrı açma/kapama düğmelerine ve ayrı grid'lere sahip. Piano roll 1/4-1/128 nota ve 1/4-1/64 üçleme sunar (varsayılan 1/16). Aranjman Bar, 1/2-1/16 nota ve üçleme sunar (varsayılan 1/4 nota = bir vuruş).
- Her panel düzenleme, yapıştırma, arama, grid çizgileri ve cetvel için kendi grid'ini kullanır. Aranjman snap aday sırası grid adımı, bar başı, sonraki bar olarak kalır. `Ctrl+G` piano roll grid'ini kullanır. Grafik noktası snap'i kendi tercihini kullanmaya devam eder.
- Eski kayıtlı görünüm durumları serde varsayılanlarıyla yüklenir; regresyon testleri bağımsız düğme/grid'leri, özel adımla aday sırasını, `Ctrl+G` grid'ini ve eski kayıtları kapsar.

## [v0.1.72] - 2026-12-24

Release: [v0.1.72](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.72)

- Turkish vocals: "-" and "+" continuation notes inherit the target language of the contiguous note before them, so "-" sustains the previous syllable and "+" receives the next syllables of the Turkish word without the red "!" or missing sound. A disconnected continuation note still reports a clear error.
- English and other languages: a "+" note with no syllable left after a single-syllable word (directly or through "-" notes) now sustains the previous syllable like "-" instead of failing with "The preceding lyrics have no syllable left to distribute". A "+" with no connected preceding word still errors; syllable splitting for words with syllables is unchanged.
- Regression tests cover the Turkish sequence `unutma`, `-`, `+`, `küçüğüm`, `-` and the English sequence `always`, `-`, `+`, `meant`, plus the disconnected "+" error case.
- Türkçe vokaller: "-" ve "+" devam notaları, bitişik önceki notanın hedef dilini devralır; "-" önceki heceyi uzatır, "+" Türkçe kelimenin sonraki hecelerini kırmızı "!" ve sessizlik olmadan alır. Bağlantısız bir devam notası yine açık hata verir.
- İngilizce ve diğer diller: tek heceli bir kelimeden sonra (doğrudan ya da "-" notalarından sonra) hecesi kalmayan "+" notası artık "The preceding lyrics have no syllable left to distribute" hatası vermek yerine "-" gibi önceki heceyi uzatır. Öncesinde bağlı kelime yoksa "+" yine hata verir; hecesi olan kelimelerin bölünmesi değişmez.
- Regresyon testleri Türkçe `unutma`, `-`, `+`, `küçüğüm`, `-` ve İngilizce `always`, `-`, `+`, `meant` dizilerini, ayrıca bağlantısız "+" hata durumunu kapsar.

## [v0.1.71] - 2026-12-24

Release: [v0.1.71](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.71)

- "Extract Notes from Audio" no longer hangs at "Detecting lyrics" at 90%. The phoneme decoder beam search now forces the end of note after 8 phones for one note and has a hard step limit. Pitch refinement, pitch quantization, post-processing and lyric detection log their start and end, and each acoustic chunk logs its time.
- The remaining time is recomputed from the real elapsed time and progress, so it no longer freezes at 0:02. The dialog shows the running stage name, plus **Running time** (mm:ss) next to **Remaining**, and the **Notes** counter updates live while notes are found.
- A regression test runs synthetic audio through the Accuracy preset with lyrics and checks that the run completes and reports live note counts.
- "Sesden Nota Çıkar" artık %90'da "Şarkı sözleri algılanıyor" aşamasında takılmıyor. Fonem çözücü ışın araması bir nota için 8 fonemden sonra nota sonunu zorlar ve kesin bir adım sınırı vardır. Perde iyileştirme, perde nicemleme, son işleme ve şarkı sözü algılama başlangıç ve bitişi günlüğe yazar; her akustik parça süresini günlüğe yazar.
- Kalan süre gerçek geçen süre ve ilerlemeden yeniden hesaplanır, artık 0:02'de donmaz. Pencere çalışan aşamanın adını, **Kalan** yanında **Geçen süre** (dd:ss) değerini gösterir; **Nota** sayacı notalar bulundukça canlı güncellenir.
- Bir regresyon testi sentetik sesi Doğruluk ön ayarı ve şarkı sözleriyle çalıştırır; çalışmanın bitmesini ve canlı nota sayılarını denetler.

## [v0.1.70] - 2026-12-23

Release: [v0.1.70](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.70)

- Turkish vocal support. The Language selector in the voice panel and the piano roll now has a separate **Türkçe** option next to the voicebank languages. Voicebanks and their language lists stay unchanged.
- Real Turkish lyrics with `a b c ç d e f g ğ h ı i j k l m n o ö p r s ş t u ü v y z`, plus uppercase letters (`İ`, `I`, `Ç`, `Ş`, `Ö`, `Ü`, `Ğ`). No manual phoneme entry is needed.
- Automatic Turkish pronunciation: lyrics are split into syllables with Turkish rules, looked up in the bundled 13,726-entry `TurkceTamlar.json` dictionary, and the universal phoneme sequence is mapped onto the voice's phoneme set. When a word or syllable is missing, VokalEdit uses the longest dictionary match inside the syllable, then letter-by-letter (all Turkish letters have single-letter entries).
- Automatic per-note language override, with the same rule order as `Turkce_Yap_3.0.js`: Japanese, English, Spanish, Mandarin Chinese or Cantonese is chosen for the note when needed. The UI keeps showing the Turkish lyric. If the voice does not support the preferred language, VokalEdit uses the voice's default or another supported language.
- The source phoneme tables `jp.json`, `en.json`, `es.json` and the original `Turkce_Yap_3.0.js` script are kept in `assets/turkish/` so the mapping can be audited.
- Tests cover the real words `merhaba`, `güzel`, `çiçek`, `şarkı` and `gözlerin`, including their syllables, phoneme output, uppercase Turkish letters, language override and fallback behavior.


- Synthesis itself is unchanged: the same GPU/CPU engine and vocoder run. Only the phonemes and the effective language passed for each note change.
- `güzel` selects Japanese because the JS rule order checks `el` before `ue`; `şarkı` selects Mandarin because `eu` matches before the `a` rule; `gözlerin` selects Japanese because `le` matches before `oe`.



- Türkçe vokal desteği. Ses panelindeki ve piyano rulosundaki Dil seçicisinde artık ses bankası dillerinin yanında ayrı bir **Türkçe** seçeneği var. Ses bankaları ve onların dil listeleri değişmedi.
- Gerçek Türkçe karakterlerle şarkı sözü: `a b c ç d e f g ğ h ı i j k l m n o ö p r s ş t u ü v y z` ve büyük harfler (`İ`, `I`, `Ç`, `Ş`, `Ö`, `Ü`, `Ğ`). Elle fonem girmek gerekmez.
- Otomatik Türkçe okuma: sözler Türkçe kurallarıyla hecelere bölünür, pakete gömülü 13.726 girişli `TurkceTamlar.json` sözlüğünde aranır ve evrensel fonem dizisi sesin fonem kümesine eşlenir. Kelime veya hece sözlükte yoksa VokalEdit hece içinde en uzun sözlük eşleşmesini, sonra harf harf okumayı kullanır (bütün Türkçe harflerin tek harflik girişi vardır).
- `Turkce_Yap_3.0.js` ile aynı kural sırasına sahip otomatik nota dili değiştirme: gerektiğinde nota için Japonca, İngilizce, İspanyolca, Çince (Mandarin) veya Kantonca seçilir. Arayüz Türkçe sözü göstermeye devam eder. Ses tercih edilen dili desteklemiyorsa VokalEdit sesin varsayılan dilini veya desteklenen başka bir dili kullanır.
- Kaynak fonem tabloları `jp.json`, `en.json`, `es.json` ve özgün `Turkce_Yap_3.0.js` betiği eşlemenin denetlenebilmesi için `assets/turkish/` altında durur.
- Testler gerçek `merhaba`, `güzel`, `çiçek`, `şarkı` ve `gözlerin` kelimelerini kapsar: heceler, fonem çıktısı, büyük Türkçe harfler, dil değiştirme ve yedek okuma davranışı.


- Sentezin kendisi değişmedi: aynı GPU/CPU motoru ve vocoder çalışır. Yalnızca her nota için verilen fonemler ve etkin dil değişir.
- `güzel` Japonca seçer, çünkü JS kural sırası `ue` öncesinde `el` arar; `şarkı` Mandarin seçer, çünkü `a` kuralından önce `eu` eşleşir; `gözlerin` Japonca seçer, çünkü `oe` öncesinde `le` eşleşir.

## [v0.1.69] - 2026-12-23

Release: [v0.1.69](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.69)

- Voicebank loading: `.sfpk` packages that carry a ZIP64 end-of-central-directory record before the regular EOCD (SynthV Flat bundles and standalone packages) now open and install. If the computed prefix or central-directory position is wrong, the reader finds the central directory directly instead of rejecting the package. Real ZIP64 entries over 4 GB still give a clear error.
- Version and metadata checks no longer block real Flat reuploads. A package version mismatch, a wrong package version number, or an unsupported availability flag now shows a warning in the install result and the voicebank is still installed.
- The install result banner has a **Clear** button. When there are several failures, one summary line shows the count and the full error list stays collapsed.


- `CHANGELOG.md` lists every release. The release workflow inserts the new version from `RELEASE_NOTES.md` and links to the GitHub release. A Turkish translation of the release notes is below.



- Ses bankası yükleme: normal EOCD'den önce ZIP64 uç kayıt bloğu taşıyan `.sfpk` paketleri (SynthV Flat paketleri ve tek dosyalar) artık açılıyor ve kuruluyor. Hesaplanan önek veya merkezi dizin konumu tutmazsa okuyucu paketi reddetmek yerine merkezi dizini doğrudan bulur. 4 GB üstündeki gerçek ZIP64 girdileri yine açık bir hata verir.
- Sürüm ve üst veri kontrolleri gerçek Flat yeniden yüklemelerini artık engellemez. Paket sürümü uyuşmazlığı, yanlış paket sürüm numarası veya desteklenmeyen uygunluk işareti kurulum sonucunda uyarı olarak gösterilir ve ses bankası yine kurulur.
- Kurulum sonuç şeridinde **Clear** düğmesi var. Çok hata olduğunda tek satır sayı özeti gösterilir, tam hata listesi katlanmış kalır.


- `CHANGELOG.md` her sürümü listeler. Release iş akışı yeni sürümü `RELEASE_NOTES.md` dosyasından ekler ve GitHub release bağlantısını verir.

## [v0.1.68] - 2026-12-23

Release: [v0.1.68](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.68)

### Eklendi

- "Load voicebank" paket seçicisi `.zip` dosyalarını da kabul eder.
- ZIP imzasıyla arşiv tanıma, tek `.sfpk` bankası, `.zip` arşivi ve çoklu bankalı `.sfpks` paketi için testler (küçük üretilmiş fixture arşivleriyle).
- `.svpk`, `.sfpk`, `.sfpks`, `.zip` ve hazır ses bankası klasörü kurulumu; ses listesi yeniden başlatmadan yenilenir.

### Değişti

- Paket tanıma uzantıya değil ZIP imzasına bakar; farklı uzantılı arşivler de açılır.
- Birden fazla ses bankası kökü olan ve `.sfpk`/`.svpk` ya da ZIP imzası içeren arşivler uzantıdan bağımsız olarak çoklu banka paketi sayılır; paketteki tüm bankalar kurulur.
- Build workflow: `[no-release]` etiketli commit'ler artık release oluşturmaz.

### Düzeltildi

- Paket seçici filtresi ve etiketi `.zip` dosyalarını göstermiyordu.

## [v0.1.67] - 2026-12-22

Release: [v0.1.67](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.67)

### Değişti

- Arka plan render oynatma sırasında sürer; oynatma istekleri öncelik alır, render kaldığı yerden devam eder ve biten bölgeler önbellekte kalır.
- Bağımsız nota grupları birden fazla işçiyle paralel render edilir.
- Render sırasında tek ve kararlı bir durum satırı gösterilir.
- Modeller iş boyunca yüklü kalır; ses oluşturucu modeli yüklenen ses başına bir kez hazırlanır.
- Oynatma tamponu 8 bloğa çıkarıldı; sentez iş parçacıkları bir CPU çekirdeğini boş bırakır; eksik oynatma blokları atlanır.
- Neural Engine Tuner kararlı hale geldi; yazılım Vulkan adaptörleri hiç ölçülmez ve seçilmez.

## [v0.1.66] - 2026-12-21

Release: [v0.1.66](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.66)

### Eklendi

- "Extract Notes from Audio" sırasında notalar piyano rulosuna canlı akar; ilerleme çubuğu, aşama, nota sayısı, kalan süre ve İptal düğmesi vardır.
- Fast / Balanced / Accurate doğruluk ön ayarları.
- `VOKALEDIT_AUDIO2SCORE_DIR` ile model klasörü ayarlanabilir.

### Değişti

- Nota çıkarma hızlandı: pYIN perde takibi, FFT/mel girişi, akustik geçiş ve perde iyileştirme tüm CPU çekirdeklerini kullanır; GRU katmanları GPU'da çalışır.
- Doğruluk son işlemleri eklendi: vibrato/portamento aykırılarını yok sayan perde tahmini, yarım ton yuvarlama, küçük parça birleştirme ve hafif titreme yumuşatma.
- Loglama: her satır stderr'e ve `<config>/RynthV/logs/vokaledit.log` dosyasına yazılır; nota çıkarma aşamaları ve süreler kaydedilir.

## [v0.1.65] - 2026-12-20

Release: [v0.1.65](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.65)

### Eklendi

- Ses bankası paket ayrıştırma, kurulum altyapısı ve "Install Voicebank" akışı (`.svpk`, `.sfpk`, `.sfpks`).
- 66,634 iş grubundan oluşan uzun not regresyon testi ve tüm GPU kernel'leri için dağıtım planı testleri.

### Düzeltildi

- Uzun notlarda GPU sentez paniği giderildi: kernel'ler adaptörün iş grubu sınırına göre döşenir; hiçbir gönderim 65535 iş grubunu geçmez.
- Sınırlı 1D/2D/3D ızgara tüm GPU kernel'lerine uygulandı; sınır yetmediğinde CPU yedeği korunur.

## [v0.1.56] - 2026-12-20

Release: [v0.1.56](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.56)

### Eklendi

- Yuvarlak ve keskin nota şekilleri; köşe değerleri ayarlanabilir.

## [v0.1.54] - 2026-12-20

Release: [v0.1.54](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.54)

### Eklendi

- Yardım menüsünde Neural Engine Tuner ve motor ayar kontrolleri.
- GPU yetenekleri, birleşik unary zincir ve ayarlanmış kernel profilleri.
- Benchmark'ta önce/sonra sentez ve render süreleri ile aşama zamanlamaları.
- GPU arka uç testleri.

### Değişti

- Arka plan render planları ses hazır olunca dağıtılır; render sırasında "Rendering" durumu görünür ve Power Save modunda hız sınırlanır.

## [v0.1.40] - 2026-12-19

Release: [v0.1.40](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.40)

### Değişti

- Proje dönüştürücüleri yerel Rust'a taşındı; içe ve dışa aktarma yerel dönüştürücülere bağlandı.
- Desteklenen biçimler: VSQX, VSQ, CCS, S5P, VPR, MusicXML, UST, USTX, PPSF, DV ve TSSLN.

### Düzeltildi

- Yerel ZIP yazıcısının başlıkları düzeltildi.

## [v0.1.38] - 2026-12-18

Release: [v0.1.38](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.38)

### Düzeltildi

- Growl ayarı render edilen sesi duyulur şekilde bozar.

### Değişti

- Artımlı sentez modülü dışa aktarılır.

## [v0.1.36] - 2026-12-18

Release: [v0.1.36](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.36)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android başlangıç düzeltmesi.

## [v0.1.35] - 2026-12-18

Release: [v0.1.35](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.35)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android test iş akışı düzeltmesi.

## [v0.1.34] - 2026-12-18

Release: [v0.1.34](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.34)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android GLES varsayılanı ve emülatör testi.

## [v0.1.33] - 2026-12-18

Release: [v0.1.33](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.33)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android emülatör testi.

## [v0.1.32] - 2026-12-18

Release: [v0.1.32](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.32)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android CI kurulumu.

## [v0.1.31] - 2026-12-18

Release: [v0.1.31](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.31)

- Doğrulanabilir masaüstü değişikliği yok; yalnızca Android portu ve CI.

## [v0.1.29] - 2026-12-17

Release: [v0.1.29](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.29)

### Eklendi

- Toplu timbre/vokoder işlem hattı, ortak model klasörü, nota şekilleri ve temalar.

### Düzeltildi

- Yeni yerleşik tema renklerine `#` ön eki eklendi.

## [v0.1.28] - 2026-12-17

Release: [v0.1.28](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.28)

### Düzeltildi

- Benchmark'ta istatistik toplama açıkken işlem süreleri her zaman kaydedilir.

## [v0.1.27] - 2026-12-17

Release: [v0.1.27](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.27)

### Düzeltildi

- Her GPU işlem hattı kendi WGSL giriş noktasına bağlanır.

## [v0.1.26] - 2026-12-17

Release: [v0.1.26](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.26)

### Değişti

- GPU test ve benchmark raporu commit yorumu olarak da paylaşılır.

## [v0.1.25] - 2026-12-17

Release: [v0.1.25](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.25)

### Değişti

- GPU test özeti ve benchmark JSON raporu inceleme için bir paste'e yayınlanır.

## [v0.1.24] - 2026-12-17

Release: [v0.1.24](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.24)

### Eklendi

- Cihazda kalan GPU zincirleri, activation/norm/pool/embedding/attention kernel'leri ve yerleşik sentez benchmark'ı.
- Linux CI derlemelerinde sentez benchmark'ı çalışır.

## [v0.1.23] - 2026-12-17

Release: [v0.1.23](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.23)

### Düzeltildi

- GRU gizli durumu workgroup belleğinde tutulur; DX12 bariyerleri doğru sırayı verir.

## [v0.1.19] - 2026-12-16

Release: [v0.1.19](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.19)

- Doğrulanabilir kullanıcı değişikliği yok; Build akışı düzenlemesi.

## [v0.1.18] - 2026-12-16

Release: [v0.1.18](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.18)

### Düzeltildi

- GRU gölgelendiricisindeki ayrılmış WGSL adı yeniden adlandırıldı.

## [v0.1.17] - 2026-12-16

Release: [v0.1.17](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.17)

- Doğrulanabilir yeni değişiklik yok; GPU motoru v2 yama parçaları.

## [v0.1.16] - 2026-12-16

Release: [v0.1.16](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.16)

### Değişti

- GPU motoru v2: döşenmiş GEMM, GPU conv/transposed conv/GRU, tampon yeniden kullanımı ve zamanlama günlüğü.
- Linux CI'da yazılım Vulkan kurulur.

## [v0.1.15] - 2026-12-15

Release: [v0.1.15](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.15)

### Değişti

- README, sentez motorunun GPU hesaplama yolunu anlatır.

## [v0.1.14] - 2026-12-15

Release: [v0.1.14](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.14)

### Değişti

- GPU affine gönderimi motora bağlandı ve Compute Device tercihiyle sürülür.

## [v0.1.12] - 2026-12-15

Release: [v0.1.12](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.12)

- Doğrulanabilir kullanıcı değişikliği yok; GPU motoru yama iş akışı.

## [v0.1.11] - 2026-12-15

Release: [v0.1.11](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.11)

### Eklendi

- GPU motoru modülü: wgpu compute affine gönderimi ve CPU yedeği.

## [v0.1.10] - 2026-12-15

Release: [v0.1.10](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.10)

### Eklendi

- wgpu compute arka uç modülü ve motor affine katmanları için GEMM gölgelendiricisi.

## [v0.1.9] - 2026-12-16

Release: [v0.1.9](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.9)

### Eklendi

- Hesaplama aygıtı seçimi, render hızı ön ayarı, otomatik kayıt kurtarma akışı, son dosya sınırı 10 ve pencere durumu kaydı.

## [v0.1.8] - 2026-12-15

Release: [v0.1.8](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.8)

- Doğrulanabilir yeni değişiklik yok; QoL yama işi çalıştı.

## [v0.1.7] - 2026-12-15

Release: [v0.1.7](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.7)

- Doğrulanabilir yeni değişiklik yok; QoL kurtarma modülü hazırlandı.

## [v0.1.6] - 2026-12-15

Release: [v0.1.6](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.6)

### Eklendi

- Hesaplama aygıtı seçimi, render hızı ön ayarı ve pencere durumu tercihi tipleri.

## [v0.1.5] - 2026-12-15

Release: [v0.1.5](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.5)

### Değişti

- README ortalanmış başlık, rozetler, hızlı bağlantılar ve bölüm düzeniyle yenilendi.

## [v0.1.4] - 2026-12-15

Release: [v0.1.4](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.1.4)

### Eklendi

- İlk Windows x64 ve Linux x64 bulut derlemesi; Windows zip ve Linux tar.gz yayınlandı.

### Değişti

- Model gerektiren audio2score testleri model yoksa atlanır; paket adı `vokaledit` olarak yenilendi.
