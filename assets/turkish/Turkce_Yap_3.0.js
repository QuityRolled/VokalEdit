function getClientInfo() {
    return {
        "name": "Turn to Turkish",
        "category": "Language",
        "author": "Nobody",
        "versionNumber": 1,
        "minEditorVersion": 0
    };
}

function main() {
    var notes = SV.getMainEditor().getSelection().getSelectedNotes();

    if (notes.length === 0) {
        SV.finish();
        return;
    }

    for (var i = 0; i < notes.length; i++) {
        var note = notes[i];
        var lyric = (note.getLyrics() || "").toLowerCase();

	if (lyric.indexOf("lae") !== -1 || lyric.indexOf("lEl") !== -1) {
            note.setLanguageOverride("japanese");
        }
        else if (lyric.indexOf("el") !== -1 || lyric.indexOf("lue") !== -1) {
            note.setLanguageOverride("japanese");
        }
        else if (lyric.indexOf("loe") !== -1 || lyric.indexOf("li") !== -1) {
            note.setLanguageOverride("japanese");
        }
        else if (lyric.indexOf("il") !== -1 || lyric.indexOf("lE") !== -1) {
            note.setLanguageOverride("japanese");
        }
        else if (lyric.indexOf("leu") !== -1 || lyric.indexOf("leuu") !== -1) {
            note.setLanguageOverride("mandarin");
        }
        else if (lyric.indexOf("El") !== -1 || lyric.indexOf("le") !== -1) {
            note.setLanguageOverride("japanese");
        }
        else if (lyric.indexOf("ae") !== -1 || lyric.indexOf("j") !== -1) {
            note.setLanguageOverride("english");
        }
        else if (lyric.indexOf("eu") !== -1 || lyric.indexOf("ue") !== -1) {
            note.setLanguageOverride("mandarin");
        }
        else if (lyric.indexOf("oe") !== -1) {
            note.setLanguageOverride("cantonese");
        }
        else if (lyric.indexOf("e") !== -1) {
            note.setLanguageOverride("japanese");
        }
        else if (lyric.indexOf("a") !== -1) {
            note.setLanguageOverride("english");
        }
        else if (lyric.indexOf("u") !== -1) {
            note.setLanguageOverride("spanish");
        }
        else if (letterFind(lyric, "c", "h", true)) {
            note.setLanguageOverride("english");
        }
    }

    SV.finish();
}

function letterFind(lyric, letter, ban, isAfter) {
    if (lyric.indexOf(letter) === -1) {
        return false;
    }
    var banOffset = -1 + isAfter * 2;
    for (var l = lyric.indexOf(letter); ;) {
        if (lyric[l + banOffset] !== ban) {
            return true;
        }
        if (lyric.substring(l + 1).indexOf(letter) === -1) {
            return false;
        }
        l = lyric.substring(l + 1).indexOf(letter) + l + 1;
    }
}
