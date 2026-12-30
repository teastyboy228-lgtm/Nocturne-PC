//! Обращения в интернет, только по кнопке: тексты из LRCLIB, Unison, lrc.red, NetEase и KuGou, теги и обложки из iTunes, Deezer и MusicBrainz.
//! Используется HTTP-клиент самой Windows.

pub struct Found { pub title: String, pub artist: String, pub album: String, pub cover: Option<Vec<u8>> }

pub struct Details { pub album: String, pub genre: String, pub year: String }

#[cfg(windows)]
mod web {
    use super::{Details, Found};
    use crate::matching;
    use windows::{core::{Result, HSTRING}, Data::Json::{JsonArray, JsonObject, JsonValueType}, Foundation::Uri, Storage::Streams::DataReader, Web::Http::HttpClient};

    fn enc(t: &str) -> String {
        t.bytes().map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        }).collect()
    }

    fn client() -> Result<HttpClient> {
        let c = HttpClient::new()?;
        c.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("Nocturne-PC/0.1"))?;
        Ok(c)
    }

    fn uri(url: &str) -> Result<Uri> { Uri::CreateUri(&HSTRING::from(url)) }

    fn text(o: &JsonObject, key: &str) -> String {
        o.GetNamedString(&HSTRING::from(key)).map(|v| v.to_string_lossy()).unwrap_or_default()
    }

    pub fn lyrics(artist: &str, title: &str, seconds: f64) -> Result<Option<String>> {
        let url = format!("https://lrclib.net/api/search?artist_name={}&track_name={}", enc(artist), enc(title));
        let list = JsonArray::Parse(&client()?.GetStringAsync(&uri(&url)?)?.join()?)?;
        for i in 0..list.Size()? {
            let o = list.GetObjectAt(i)?;
            let v = o.GetNamedValue(&HSTRING::from("syncedLyrics"))?;
            // только та же запись: длительность отличается не больше чем на 3 секунды
            if v.ValueType()? == JsonValueType::String && (o.GetNamedNumber(&HSTRING::from("duration"))? - seconds).abs() <= 3.0 {
                return Ok(Some(v.GetString()?.to_string_lossy()));
            }
        }
        Ok(None)
    }

    fn get(url: &str) -> Result<JsonObject> {
        JsonObject::Parse(&client()?.GetStringAsync(&uri(url)?)?.join()?)
    }

    fn number(o: &JsonObject, key: &str) -> f64 {
        o.GetNamedNumber(&HSTRING::from(key)).unwrap_or(0.0)
    }

    fn array(o: &JsonObject, key: &str) -> Result<JsonArray> { o.GetNamedArray(&HSTRING::from(key)) }

    pub fn unison(artist: &str, title: &str, seconds: f64) -> Result<Option<String>> {
        let url = format!("https://unison.betterlyrics.org/lyrics?song={}&artist={}&duration={}", enc(title), enc(artist), seconds.round() as u64);
        let Ok(reply) = get(&url) else { return Ok(None) }; // «не найдено» приходит ошибкой HTTP
        if !reply.GetNamedBoolean(&HSTRING::from("success")).unwrap_or(false) { return Ok(None); }
        let data = reply.GetNamedObject(&HSTRING::from("data"))?;
        let raw = text(&data, "lyrics");
        let lrc = if text(&data, "format") == "ttml" { matching::ttml(&raw) } else { Some(raw) };
        // сервис просит указывать источник рядом с текстом
        Ok(lrc.and_then(|t| matching::synced(&t)).map(|t| format!("{t}\nLyrics from Unison (unison.betterlyrics.org)")))
    }

    /// lrc.red просит называть в запросах приложение и контакт.
    const CONTACT: &str = "Nocturne-PC/0.1 (+https://github.com/teastyboy228-lgtm/Nocturne-PC; teastyboy228-lgtm@users.noreply.github.com)";

    fn lrcred_get(url: &str) -> Result<HSTRING> {
        let c = HttpClient::new()?;
        c.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from(CONTACT))?;
        c.GetStringAsync(&uri(url)?)?.join()
    }

    pub fn lrcred(artist: &str, title: &str, seconds: f64) -> Result<Option<String>> {
        let reply = lrcred_get(&format!("https://lrc.red/search.json?q={}", enc(&format!("{artist} {title}"))))?;
        let hits = array(&JsonObject::Parse(&reply)?, "hits")?;
        // сначала тексты, набранные людьми, потом самая близкая длительность
        let mut best: Option<(bool, f64, String)> = None;
        for i in 0..hits.Size()? {
            let o = hits.GetObjectAt(i)?;
            let off = (number(&o, "duration") - seconds).abs();
            let isrc = text(&o, "isrc");
            if off > 3.0 || isrc.len() != 12 || !isrc.bytes().all(|b| b.is_ascii_alphanumeric())
                || !matching::same_song(artist, title, &text(&o, "artist"), &text(&o, "title")) { continue; }
            let model = o.GetNamedBoolean(&HSTRING::from("byModel")).unwrap_or(false);
            if best.as_ref().is_none_or(|b| (model, off) < (b.0, b.1)) { best = Some((model, off, isrc)); }
        }
        let Some((_, _, isrc)) = best else { return Ok(None) };
        let ttml = lrcred_get(&format!("https://lrc.red/s/{isrc}.ttml"))?.to_string_lossy();
        // условие сервиса: ссылка на источник рядом с текстом
        Ok(matching::ttml(&ttml).and_then(|t| matching::synced(&t)).map(|t| format!("{t}\nLyrics from lrc.red (lrc.red/s/{isrc})")))
    }

    pub fn netease(artist: &str, title: &str, seconds: f64) -> Result<Option<String>> {
        let url = format!("https://music.163.com/api/search/get?type=1&limit=10&s={}", enc(&format!("{artist} {title}")));
        let songs = array(&get(&url)?.GetNamedObject(&HSTRING::from("result"))?, "songs")?;
        for i in 0..songs.Size()? {
            let song = songs.GetObjectAt(i)?;
            let people = array(&song, "artists")?;
            let mut names = String::new();
            for j in 0..people.Size()? { names += &format!("{} ", text(&people.GetObjectAt(j)?, "name")); }
            if !matching::same_song(artist, title, &names, &text(&song, "name")) || (number(&song, "duration") / 1000.0 - seconds).abs() > 3.0 { continue; }
            let reply = get(&format!("https://music.163.com/api/song/lyric?lv=1&id={}", number(&song, "id") as u64))?;
            let lrc = reply.GetNamedObject(&HSTRING::from("lrc"))?;
            if let Some(found) = matching::synced(&text(&lrc, "lyric")) { return Ok(Some(found)); }
        }
        Ok(None)
    }

    pub fn kugou(artist: &str, title: &str, seconds: f64) -> Result<Option<String>> {
        let url = format!("https://krcs.kugou.com/search?ver=1&man=yes&client=mobi&keyword={}&duration={}",
            enc(&format!("{artist} {title}")), (seconds * 1000.0) as u64);
        let list = array(&get(&url)?, "candidates")?;
        for i in 0..list.Size()? {
            let o = list.GetObjectAt(i)?;
            if !matching::same_song(artist, title, &text(&o, "singer"), &text(&o, "song")) || (number(&o, "duration") / 1000.0 - seconds).abs() > 3.0 { continue; }
            let reply = get(&format!("https://lyrics.kugou.com/download?ver=1&client=pc&fmt=lrc&charset=utf8&id={}&accesskey={}",
                enc(&text(&o, "id")), enc(&text(&o, "accesskey"))))?;
            let decoded = String::from_utf8_lossy(&matching::base64(&text(&reply, "content"))).into_owned();
            if let Some(found) = matching::synced(&decoded) { return Ok(Some(found)); }
        }
        Ok(None)
    }

    pub fn details(artist: &str, title: &str, seconds: f64) -> Result<Option<Details>> {
        // русские записи чаще есть в российском каталоге
        let cyrillic = artist.chars().chain(title.chars()).any(|c| ('а'..='я').contains(&c.to_lowercase().next().unwrap_or(c)));
        let url = format!("https://itunes.apple.com/search?entity=song&limit=15&country={}&term={}",
            if cyrillic { "ru" } else { "us" }, enc(&format!("{artist} {title}")));
        let list = array(&get(&url)?, "results")?;
        for i in 0..list.Size()? {
            let o = list.GetObjectAt(i)?;
            if (number(&o, "trackTimeMillis") / 1000.0 - seconds).abs() > 5.0
                || !matching::same_song(artist, title, &text(&o, "artistName"), &text(&o, "trackName")) { continue; }
            let year = text(&o, "releaseDate").chars().take(4).collect();
            return Ok(Some(Details { album: text(&o, "collectionName"), genre: text(&o, "primaryGenreName"), year }));
        }
        Ok(None)
    }

    fn download(url: &str) -> Result<Vec<u8>> {
        let buffer = client()?.GetBufferAsync(&uri(url)?)?.join()?;
        let mut bytes = vec![0; buffer.Length()? as usize];
        DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
        Ok(bytes)
    }

    pub fn deezer(query: &str, seconds: f64) -> Result<Option<Found>> {
        let list = array(&get(&format!("https://api.deezer.com/search?limit=10&q={}", enc(query)))?, "data")?;
        for i in 0..list.Size()? {
            let o = list.GetObjectAt(i)?;
            if (number(&o, "duration") - seconds).abs() > 7.0 { continue; }
            let album = o.GetNamedObject(&HSTRING::from("album"))?;
            let artist = text(&o.GetNamedObject(&HSTRING::from("artist"))?, "name");
            return Ok(Some(Found { title: text(&o, "title"), artist, album: text(&album, "title"), cover: download(&text(&album, "cover_xl")).ok() }));
        }
        Ok(None)
    }

    /// MusicBrainz просит называть приложение и контакт и спрашивать не чаще раза в секунду.
    pub fn musicbrainz(query: &str, seconds: f64) -> Result<Option<Found>> {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let http = HttpClient::new()?;
        http.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("Nocturne-PC/0.1 (https://github.com/teastyboy228-lgtm/Nocturne-PC)"))?;
        // служебные знаки языка запросов убираются
        let words: String = query.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        let url = format!("https://musicbrainz.org/ws/2/recording?fmt=json&limit=10&query={}", enc(&words));
        let list = array(&JsonObject::Parse(&http.GetStringAsync(&uri(&url)?)?.join()?)?, "recordings")?;
        for i in 0..list.Size()? {
            let o = list.GetObjectAt(i)?;
            if (number(&o, "length") / 1000.0 - seconds).abs() > 7.0 { continue; }
            let (Ok(people), Ok(releases)) = (array(&o, "artist-credit"), array(&o, "releases")) else { continue };
            if people.Size()? == 0 || releases.Size()? == 0 { continue; }
            let release = releases.GetObjectAt(0)?;
            let cover = download(&format!("https://coverartarchive.org/release/{}/front-500", text(&release, "id"))).ok()
                .filter(|d| d.starts_with(&[0xff, 0xd8]) || d.starts_with(b"\x89PNG"));
            return Ok(Some(Found { title: text(&o, "title"), artist: text(&people.GetObjectAt(0)?, "name"), album: text(&release, "title"), cover }));
        }
        Ok(None)
    }

    pub fn tags(query: &str, seconds: f64) -> Result<Option<Found>> {
        let url = format!("https://itunes.apple.com/search?entity=song&limit=10&term={}", enc(query));
        let root = JsonObject::Parse(&client()?.GetStringAsync(&uri(&url)?)?.join()?)?;
        let list = root.GetNamedArray(&HSTRING::from("results"))?;
        for i in 0..list.Size()? {
            let o = list.GetObjectAt(i)?;
            let length = o.GetNamedNumber(&HSTRING::from("trackTimeMillis")).unwrap_or(0.0) / 1000.0;
            if (length - seconds).abs() > 7.0 { continue; }
            let art = text(&o, "artworkUrl100").replace("100x100", "600x600");
            return Ok(Some(Found { title: text(&o, "trackName"), artist: text(&o, "artistName"), album: text(&o, "collectionName"), cover: download(&art).ok() }));
        }
        Ok(None)
    }
}

fn failed(e: impl std::fmt::Display) -> String { format!("Ошибка сети: {e}") }

/// Источники по очереди: сбой или пустой ответ одного не мешает остальным.
#[cfg(windows)]
pub fn synced_lyrics(artist: &str, title: &str, seconds: f64) -> Result<String, String> {
    let mut error = None;
    let mut answered = false;
    // порядок тот же, что в words::SOURCES
    let sources = [web::lyrics, web::unison, web::lrcred, web::kugou, web::netease];
    let on = crate::words::enabled();
    if !on.contains(&true) { return Err("Все источники текстов выключены".into()); }
    for source in sources.into_iter().zip(on).filter(|v| v.1).map(|v| v.0) {
        match source(artist, title, seconds) {
            Ok(Some(text)) => return Ok(text),
            Ok(None) => answered = true,
            Err(e) => error = Some(e),
        }
    }
    match error {
        Some(e) if !answered => Err(failed(e)),
        _ => Err(crate::words::NOT_FOUND.into()),
    }
}

#[cfg(windows)]
pub fn find_details(artist: &str, title: &str, seconds: f64) -> Result<Option<Details>, String> {
    web::details(artist, title, seconds).map_err(failed)
}

#[cfg(not(windows))]
pub fn find_details(_: &str, _: &str, _: f64) -> Result<Option<Details>, String> { Err(failed("только Windows")) }

#[cfg(windows)]
pub fn find_tags(query: &str, seconds: f64) -> Result<Found, String> {
    let mut error = None;
    for source in [web::tags, web::deezer, web::musicbrainz] {
        match source(query, seconds) {
            Ok(Some(found)) => return Ok(found),
            Ok(None) => {}
            Err(e) => error = Some(e),
        }
    }
    Err(error.map_or_else(|| "Ничего подходящего не найдено".into(), failed))
}

/// Обложка только при совпадении исполнителя, названия и альбома.
#[cfg(windows)]
pub fn find_cover(artist: &str, title: &str, album: &str, seconds: f64) -> Option<Vec<u8>> {
    let query = format!("{artist} {title}");
    [web::tags, web::deezer, web::musicbrainz].into_iter().find_map(|source| {
        let found = source(&query, seconds).ok()??;
        let same = found.album.to_lowercase() == album.trim().to_lowercase() && crate::matching::same_song(artist, title, &found.artist, &found.title);
        found.cover.filter(|_| same)
    })
}

#[cfg(not(windows))]
pub fn find_cover(_: &str, _: &str, _: &str, _: f64) -> Option<Vec<u8>> { None }

#[cfg(not(windows))]
pub fn synced_lyrics(_: &str, _: &str, _: f64) -> Result<String, String> { Err(failed("только Windows")) }
#[cfg(not(windows))]
pub fn find_tags(_: &str, _: f64) -> Result<Found, String> { Err(failed("только Windows")) }
