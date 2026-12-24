# Turkish vocal assets

These files support Turkish lyrics in VokalEdit.

- `TurkceTamlar.json`: the syllable dictionary used at runtime (13,726 entries).
  `w` is the ASCII spelling of a Turkish syllable: `ç=ch`, `ş=sh`, `ö=oe`,
  `ü=ue`, `ı=eu`, `ğ=g`. `p` is the space-separated universal phoneme tokens.
- `jp.json`, `en.json`, `es.json`: source phoneme tables used to map universal
  Turkish tokens onto the target language symbols. Mandarin and Cantonese use
  the universal token values directly.
- `Turkce_Yap_3.0.js`: the original SynthV Flat script. The automatic language
  override order in `src/synthesis/score/lyrics/turkish.rs` follows this script.

Do not edit the JSON files by hand. The runtime embeds them with `include_str!`.
