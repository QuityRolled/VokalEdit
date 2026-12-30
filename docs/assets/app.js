/* VokalEdit website — thin live-release script. Static HTML stays as the fallback (v0.2.12). */
(function () {
  'use strict';

  var REPO = 'QuityRolled/VokalEdit';
  var API = 'https://api.github.com/repos/' + REPO + '/releases/latest';
  var LANG = (document.documentElement.lang || 'en').toLowerCase().indexOf('tr') === 0 ? 'tr' : 'en';

  var root = document.querySelector('[data-release]');
  /* The download page has the full release card; the home page only has tag, size and link hooks. */
  if (!root && !document.querySelector('[data-rel], [data-asset], [data-asset-size]')) return;

  /* Tag of the static fallback notes that are already in the HTML. */
  var versionEl = document.querySelector('.release-version');
  var fallbackTag = versionEl ? versionEl.textContent.trim() : '';

  var DL_ICON = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3v12"/><path d="M7 10l5 5 5-5"/><path d="M5 21h14"/></svg>';
  var SHIELD_ICON = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 3l8 3v6c0 4.5-3.2 7.8-8 9-4.8-1.2-8-4.5-8-9V6l8-3z"/><path d="M9 12l2 2 4-4"/></svg>';

  function esc(s) {
    return String(s).replace(/[&<>"]/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c];
    });
  }
  function inline(s) {
    return esc(s).replace(/`([^`]+)`/g, '<code>$1</code>').replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  }
  function fmtSize(bytes) {
    if (bytes == null || isNaN(bytes)) return '';
    if (bytes >= 1e9) return (bytes / 1e9).toFixed(2) + ' GB';
    if (bytes >= 1e6) return Math.round(bytes / 1e6) + ' MB';
    if (bytes >= 1e3) return Math.round(bytes / 1e3) + ' KB';
    return bytes + ' B';
  }
  function fmtDate(iso) {
    var d = new Date(iso);
    if (isNaN(d.getTime())) return iso || '';
    try {
      return d.toLocaleDateString(LANG === 'tr' ? 'tr-TR' : 'en-GB', {
        day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC'
      });
    } catch (e) {
      return d.toISOString().slice(0, 10);
    }
  }

  /* Bullet lines of the current language from the release body. */
  function notesFromBody(text) {
    if (!text) return [];
    var lines = String(text).replace(/\r/g, '').split('\n');
    var start = LANG === 'tr' ? /^###\s+Türkçe/i : /^###\s+English/i;
    var end = LANG === 'tr' ? /^###\s+Downloads/i : /^###\s+Türkçe/i;
    var out = [];
    var on = false;
    for (var i = 0; i < lines.length; i++) {
      var line = lines[i].trim();
      if (!on) {
        if (start.test(line)) on = true;
        continue;
      }
      if (end.test(line) || /^##\s/.test(line)) break;
      if (/^#{3,4}\s/.test(line)) continue;
      if (/^[-*]\s+/.test(line)) out.push(line.replace(/^[-*]\s+/, ''));
    }
    return out;
  }

  function metaFor(name, size) {
    if (/win-x64\.zip$/i.test(name)) {
      return fmtSize(size) + (LANG === 'tr' ? ' · Windows x64 · ana indirme' : ' · Windows x64 · main download');
    }
    if (/setup\.exe$/i.test(name)) {
      return fmtSize(size) + (LANG === 'tr' ? ' · Windows x64 · kurucu (mevcut kullanıcı)' : ' · Windows x64 · installer (current user)');
    }
    if (/linux-x64\.tar\.gz$/i.test(name)) {
      return fmtSize(size) + ' · Linux x64';
    }
    if (/^SHA256SUMS/i.test(name)) {
      return fmtSize(size) + (LANG === 'tr' ? ' · tüm dosyaların sağlama toplamları' : ' · checksums for every file');
    }
    return fmtSize(size);
  }

  function renderFiles(assets) {
    var box = document.querySelector('[data-rel="files"]');
    if (!box || !assets || !assets.length) return;
    var order = function (n) {
      if (/win-x64\.zip$/i.test(n)) return 0;
      if (/setup\.exe$/i.test(n)) return 1;
      if (/linux-x64\.tar\.gz$/i.test(n)) return 2;
      if (/^SHA256SUMS/i.test(n)) return 3;
      return 4;
    };
    var list = assets.slice().sort(function (a, b) { return order(a.name) - order(b.name); });
    box.innerHTML = list.map(function (a) {
      var icon = /^SHA256SUMS/i.test(a.name) ? SHIELD_ICON : DL_ICON;
      return '<a class="file-row" href="' + esc(a.browser_download_url) + '">' +
        '<span class="file-icon">' + icon + '</span>' +
        '<span class="file-info">' +
          '<span class="file-name">' + esc(a.name) + '</span>' +
          '<span class="file-meta">' + esc(metaFor(a.name, a.size)) + '</span>' +
        '</span>' +
      '</a>';
    }).join('');
  }

  function apply(rel) {
    var tag = rel.tag_name || '';
    document.querySelectorAll('[data-rel="tag"]').forEach(function (el) { el.textContent = tag; });
    document.querySelectorAll('[data-rel="date"]').forEach(function (el) { el.textContent = fmtDate(rel.published_at); });
    if (rel.html_url) {
      document.querySelectorAll('[data-rel="url"]').forEach(function (el) { el.setAttribute('href', rel.html_url); });
    }
    var assets = rel.assets || [];
    assets.forEach(function (a) {
      document.querySelectorAll('[data-asset="' + a.name + '"]').forEach(function (el) {
        el.setAttribute('href', a.browser_download_url);
      });
      document.querySelectorAll('[data-asset-size="' + a.name + '"]').forEach(function (el) {
        el.textContent = fmtSize(a.size);
      });
    });
    renderFiles(assets);
    var notes = notesFromBody(rel.body);
    var ul = document.querySelector('[data-rel="notes"]');
    /* Keep the richer static v0.2.12 notes for that tag only; for any other release use the live body. */
    if (ul && notes.length && !(tag === fallbackTag && notes.length < 3)) {
      ul.innerHTML = notes.map(function (t) { return '<li>' + inline(t) + '</li>'; }).join('');
    }
    if (root) root.setAttribute('data-live', '1');
  }

  fetch(API, { headers: { 'Accept': 'application/vnd.github+json' } })
    .then(function (r) {
      if (!r.ok) throw new Error('HTTP ' + r.status);
      return r.json();
    })
    .then(function (rel) {
      if (!rel || !rel.tag_name) throw new Error('Bad release data');
      apply(rel);
    })
    .catch(function () {
      /* Keep the static v0.2.12 data that is already in the page. */
    });
})();
