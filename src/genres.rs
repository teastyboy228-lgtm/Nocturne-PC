//! Группировка жанров, перенесённая из мобильной версии: синонимы и поджанры собираются в понятные группы.

/// (группа, семейство, признаки). Порядок важен: берётся первое совпадение.
const GROUPS: &[(&str, &str, &[&str])] = &[
    ("K-Pop & J-Pop", "Pop", &["kpop", "jpop", "jrock", "cpop", "anime", "anisong", "vocaloid", "visualkei", "аниме", "anison", "mandopop", "cantopop", "kayōkyoku"]),
    ("Phonk", "Hip-Hop", &["phonk", "фонк"]),
    ("Nightcore", "Electronic", &["nightcore"]),
    ("Remix", "Electronic", &["remix", "mashup", "spedup", "slowed"]),
    ("Soundtrack", "Classical & Soundtrack", &["soundtrack", "саундтрек", "filmscore", "videogame", "gamemusic", "musical", "showtunes", "stage&screen"]),
    ("Chanson", "Folk & World", &["chanson", "шансон", "авторскаяпесня", "бард"]),
    ("Pop", "Pop", &["electropop", "synthpop", "dancepop", "artpop", "powerpop"]),
    ("Metal", "Metal", &["metal", "метал", "deathcore", "djent", "grindcore", "thrash", "doom", "sludge"]),
    ("Electronic", "Electronic", &["hardstyle", "happyhardcore", "gabber", "hardcoretechno"]),
    ("Hip-Hop", "Hip-Hop", &["hiphop", "trap", "drill", "grime", "boombap", "gangsta", "horrorcore", "crunk", "рэп", "хипхоп"]),
    ("Alternative", "Rock", &["indie", "инди", "dreampop", "shoegaze", "bedroompop", "nugaze", "alternative", "альтернатив", "postpunk", "postrock", "grunge", "newwave", "darkwave", "coldwave", "goth", "industrial", "britpop", "mathrock"]),
    ("Punk & Hardcore", "Rock", &["punk", "панк", "hardcore", "screamo", "emocore"]),
    ("Rock", "Rock", &["rock", "рок", "psychedelic"]),
    ("Ambient & Chill", "Electronic", &["ambient", "амбиент", "lofi", "chill", "downtempo", "triphop", "newage", "meditat", "lounge", "drone"]),
    ("Latin", "Folk & World", &["latin", "reggaeton", "salsa", "bachata", "flamenco", "tango"]),
    ("Reggae", "Jazz & Soul", &["reggae", "регги", "dancehall", "rocksteady"]),
    ("Electronic", "Electronic", &["drum&bass", "drumnbass", "drumandbass", "dnb", "dubstep", "breakbeat", "breakcore", "jungle", "futurebass", "neurofunk", "liquidfunk", "ukgarage", "bassmusic", "house", "хаус", "techno", "техно", "trance", "транс", "dance", "disco", "rave", "танцевальн", "electro", "электрон", "synth", "edm", "idm", "ebm", "vaporwave", "glitch", "wave"]),
    ("R&B & Soul", "Jazz & Soul", &["r&b", "rnb", "soul", "funk", "gospel", "motown"]),
    ("Jazz & Blues", "Jazz & Soul", &["jazz", "джаз", "blues", "блюз", "swing", "bossanova"]),
    ("Folk & Country", "Folk & World", &["folk", "фолк", "country", "кантри", "bluegrass", "americana", "celtic", "ethnic", "worldmusic", "народн", "этно"]),
    ("Classical", "Classical & Soundtrack", &["classical", "классич", "классика", "orchestr", "opera", "baroque", "symphony", "modernclassic"]),
    ("Pop", "Pop", &["pop", "поп", "эстрад"]),
];

/// Названия, которые по частям читаются неверно.
const EXACT: &[(&str, &str)] = &[
    ("classicrock", "Rock"),
    ("symphonicrock", "Rock"),
    ("rocknroll", "Rock"),
    ("rock&roll", "Rock"),
    ("trapmetal", "Hip-Hop"),
    ("rapcore", "Alternative"),
    ("raprock", "Alternative"),
    ("rapmetal", "Metal"),
    ("rap", "Hip-Hop"),
    ("рап", "Hip-Hop"),
    ("emorap", "Hip-Hop"),
    ("cloudrap", "Hip-Hop"),
    ("emo", "Punk & Hardcore"),
    ("midwestemo", "Punk & Hardcore"),
    ("ska", "Punk & Hardcore"),
    ("adultcontemporary", "Pop"),
    ("современнаямузыкадлявзрослых", "Pop"),
    ("ost", "Soundtrack"),
    ("score", "Soundtrack"),
    ("dub", "Reggae"),
    ("world", "Folk & Country"),
    ("classic", "Classical"),
    ("барокко", "Classical"),
    ("alternativerock", "Rock"),
    ("glam", "Rock"),
    ("aor", "Rock"),
    ("game", "Soundtrack"),
    ("theme", "Soundtrack"),
    ("schlager", "Pop"),
    ("bubblegum", "Pop"),
    ("handsup", "Electronic"),
    ("eurobeat", "Electronic"),
    ("hinrg", "Electronic"),
    ("minimal", "Electronic"),
    ("berlinschool", "Electronic"),
    ("hiphouse", "Hip-Hop"),
    ("gfunk", "Hip-Hop"),
    ("conscious", "Hip-Hop"),
    ("renaissance", "Classical"),
    ("noise", "Alternative"),
    ("noisecore", "Punk & Hardcore"),
    ("boogie", "R&B & Soul"),
    ("honkytonk", "Folk & Country"),
    ("freeimprovisation", "Jazz & Blues"),
];

/// Не жанры, а пометки о записи.
const DESCRIPTORS: &[&str] = &["ballad", "acoustic", "vocal", "experimental", "christian", "comedy", "singer&songwriter", "musicvideo", "radioplay", "музыканарусскомязыке"];

fn squash(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let rest = ["russian", "rus ", "русский", "русская", "русское"].iter().find_map(|m| lower.strip_prefix(m)).unwrap_or(&lower);
    rest.chars().filter(|c| c.is_alphanumeric() || *c == '&').collect()
}

fn group_of(name: &str) -> Option<(&'static str, &'static str)> {
    let key = squash(name);
    if key.is_empty() || DESCRIPTORS.contains(&key.as_str()) { return None; }
    let exact = EXACT.iter().find(|e| e.0 == key).map(|e| e.1)
        .or_else(|| (key.ends_with("rap") || key.ends_with("рэп")).then_some("Hip-Hop"));
    match exact {
        Some(found) => GROUPS.iter().find(|g| g.0 == found).map(|g| (g.0, g.1)),
        None => GROUPS.iter().find(|g| g.2.iter().any(|p| key.contains(p))).map(|g| (g.0, g.1)),
    }
}

/// Под каким названием показать жанр из тега. 0 — крупно, 1 — обычно, 2 — как найдено.
pub fn label(raw: &str, level: u8) -> String {
    if level == 2 { return raw.into(); }
    let found: Vec<_> = raw.split([';', '/', ',', '|']).filter_map(group_of).collect();
    // пометки версии решают, только если других жанров нет
    let pick = found.iter().find(|g| g.0 != "Remix" && g.0 != "Nightcore").or(found.first());
    pick.map_or_else(|| raw.into(), |g| if level == 0 { g.1.into() } else { g.0.into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouping() {
        for (raw, group) in [("Hip-Hop/Rap", "Hip-Hop"), ("Alternative Metal", "Metal"), ("Russian Rock", "Rock"), ("Southern Rap", "Hip-Hop"),
            ("Pop Punk", "Punk & Hardcore"), ("Drum & Bass", "Electronic"), ("Remix; Rock", "Rock"), ("Мой жанр", "Мой жанр"), ("", "")] {
            assert_eq!(label(raw, 1), group, "{raw}");
        }
        assert_eq!(label("Metalcore", 0), "Metal");
        assert_eq!(label("Jazz", 0), "Jazz & Soul");
        assert_eq!(label("Metalcore", 2), "Metalcore");
    }
}
