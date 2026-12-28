//! Обращения в интернет, только по кнопке: тексты из LRCLIB, теги и обложки из iTunes.
//! Используется HTTP-клиент самой Windows.

pub struct Found { pub title: String, pub artist: String, pub album: String, pub cover: Option<Vec<u8>> }

#[cfg(windows)]
mod web {
    use super::Found;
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

    fn download(url: &str) -> Result<Vec<u8>> {
        let buffer = client()?.GetBufferAsync(&uri(url)?)?.join()?;
        let mut bytes = vec![0; buffer.Length()? as usize];
        DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
        Ok(bytes)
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

#[cfg(windows)]
pub fn synced_lyrics(artist: &str, title: &str, seconds: f64) -> Result<String, String> {
    web::lyrics(artist, title, seconds).map_err(failed)?.ok_or_else(|| "Синхронный текст не найден".into())
}

#[cfg(windows)]
pub fn find_tags(query: &str, seconds: f64) -> Result<Found, String> {
    web::tags(query, seconds).map_err(failed)?.ok_or_else(|| "Ничего подходящего не найдено".into())
}

#[cfg(not(windows))]
pub fn synced_lyrics(_: &str, _: &str, _: f64) -> Result<String, String> { Err(failed("только Windows")) }
#[cfg(not(windows))]
pub fn find_tags(_: &str, _: f64) -> Result<Found, String> { Err(failed("только Windows")) }
