//! Единственное обращение в интернет: синхронный текст из LRCLIB, только по кнопке.
//! Используется HTTP-клиент самой Windows.

#[cfg(windows)]
pub fn synced_lyrics(artist: &str, title: &str, seconds: f64) -> Result<String, String> {
    use windows::{core::HSTRING, Data::Json::{JsonArray, JsonValueType}, Foundation::Uri, Web::Http::HttpClient};
    let enc = |t: &str| t.bytes().map(|b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect::<String>();
    let url = format!("https://lrclib.net/api/search?artist_name={}&track_name={}", enc(artist), enc(title));
    let found = (|| -> windows::core::Result<Option<String>> {
        let client = HttpClient::new()?;
        client.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("Nocturne-PC/0.1"))?;
        let body = client.GetStringAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?;
        let list = JsonArray::Parse(&body)?;
        for i in 0..list.Size()? {
            let o = list.GetObjectAt(i)?;
            let v = o.GetNamedValue(&HSTRING::from("syncedLyrics"))?;
            // только та же запись: длительность отличается не больше чем на 3 секунды
            if v.ValueType()? == JsonValueType::String && (o.GetNamedNumber(&HSTRING::from("duration"))? - seconds).abs() <= 3.0 {
                return Ok(Some(v.GetString()?.to_string_lossy()));
            }
        }
        Ok(None)
    })();
    found.map_err(|e| format!("Ошибка сети: {}", e.message()))?.ok_or_else(|| "Синхронный текст не найден".into())
}

#[cfg(not(windows))]
pub fn synced_lyrics(_: &str, _: &str, _: f64) -> Result<String, String> { Err("Только для Windows".into()) }
