# Turkish vocal assets

These files support Turkish lyrics in VokalEdit.

- `TurkceTamlar.json`: the syllable dictionary used at runtime (13,726 entries).
  `w` is the ASCII spelling of a Turkish syllable: `ç=ch`, `ş=sh`, `ö=oe`,
  `ü=ue`, `ı=eu`, `ğ=g`. `p` is the space-separated universal phoneme tokens.
- `jp.json`, `en.json`, `es.json`: source tables for the universal Turkish
  tokens. The runtime maps these tokens to the selected voicebank's real
  phoneme inventory (`src/synthesis/score/lyrics/turkish.rs` and `mod.rs`), not
  directly to a fixed language.
- `Turkce_Yap_3.0.js`: the original SynthV Flat script. Its spelling-based
  language override is **not** used anymore; Turkish rules apply only when the
  selected track/note language is Turkish. The target language comes from the
  voicebank's phoneme inventory and is validated against that inventory.
- Japanese banks use a deterministic realization pass: internal clusters get a
  short vowel (preferring the previous vowel; a coda `r` prefers `u`), a
  word-final consonant stays a consonant so no extra syllable is sung, Turkish
  `l` and `r` both stay `r` and are never dropped, and `n`/`m` codas become `N`.
  A coda consonant stacked after `N` stays consonant-only. Turkish `ü` maps to
  `uw` in English banks and to the `y u` ("yu") sequence in Japanese banks.

Do not edit the JSON files by hand. The runtime embeds them with `include_str!`.
