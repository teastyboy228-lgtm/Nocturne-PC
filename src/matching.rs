//! Сравнение найденного в интернете с треком: чтобы не подставить чужую песню или другую версию.

const VERSIONS: [&str; 10] = ["remix", "nightcore", "cover", "кавер", "live", "slowed", "sped", "acoustic", "instrumental", "karaoke"];

/// Слова названия без «feat.» и скобок вроде «(Remastered)»; пометки версии остаются.
pub fn words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut kept = String::new();
    let mut inside = String::new();
    let mut depth = 0;
    for c in lower.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if VERSIONS.iter().any(|v| inside.contains(v)) { kept.push(' '); kept.push_str(&inside); }
                    inside.clear();
                }
            }
            _ if depth > 0 => inside.push(c),
            _ => kept.push(c),
        }
    }
    let mut out: Vec<String> = kept.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    if let Some(at) = out.iter().position(|w| w == "feat" || w == "ft") { if at > 0 { out.truncate(at); } }
    out.sort();
    out.dedup();
    out
}

/// Названия совпадают не меньше чем на две трети, и есть общий исполнитель.
pub fn same_song(artist: &str, title: &str, found_artist: &str, found_title: &str) -> bool {
    let (a, b) = (words(title), words(found_title));
    let common = a.iter().filter(|w| b.contains(w)).count();
    let all = a.len() + b.len() - common;
    let version = |list: &[String]| VERSIONS.iter().filter(|v| list.iter().any(|w| w == *v)).count();
    let names = words(found_artist);
    !a.is_empty() && common * 3 >= all * 2 && version(&a) == version(&b)
        && (artist.is_empty() || words(artist).iter().any(|w| names.contains(w)))
}

/// Основной исполнитель без приглашённых: «A feat. B» -> «a».
pub fn main_artist(name: &str) -> String {
    let lower = name.to_lowercase();
    let end = [" feat", " ft.", ",", ";", " & ", " x "].iter().filter_map(|m| lower.find(m)).min().unwrap_or(lower.len());
    lower[..end].trim().into()
}

/// Разносит соседние треки одного исполнителя; первый (текущий) остаётся на месте.
pub fn spread(order: &mut [usize], artist: &[String]) {
    for at in 1..order.len() {
        let previous = &artist[order[at - 1]];
        if previous.is_empty() || artist[order[at]] != *previous { continue; }
        // берём ближайший подходящий, сохраняя порядок остальных
        if let Some(found) = (at + 1..order.len().min(at + 50)).find(|&j| artist[order[j]] != *previous) {
            order[at..=found].rotate_right(1);
        }
    }
}

/// «1:02.5», «00:01:02.500» или «62.5s» -> секунды.
fn seconds(text: &str) -> Option<f64> {
    text.trim_end_matches('s').split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.parse::<f64>().ok()?))
}

fn entities(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

/// Построчный LRC из TTML: слова строки склеиваются, переводы и транслитерация пропускаются.
pub fn ttml(xml: &str) -> Option<String> {
    let stamp = |t: f64| { let cs = (t * 100.0).round() as u64; format!("[{:02}:{:02}.{:02}]", cs / 6000, cs / 100 % 60, cs % 100) };
    let (mut out, mut last) = (String::new(), 0.0f64);
    for part in xml.split("</p>") {
        let Some(at) = part.rfind("<p ").map(|i| &part[i..]) else { continue };
        let Some((head, body)) = at.split_once('>') else { continue };
        let Some(begin) = head.split_once("begin=\"").and_then(|(_, r)| r.split_once('"')).and_then(|(t, _)| seconds(t)) else { continue };
        let (mut line, mut rest, mut depth, mut skip) = (String::new(), body, 0, 0);
        while let Some((text, tail)) = rest.split_once('<') {
            if skip == 0 { line.push_str(text); }
            let Some((tag, tail)) = tail.split_once('>') else { break };
            rest = tail;
            if tag.starts_with('/') {
                if skip == depth { skip = 0; }
                depth -= 1;
            } else if !tag.ends_with('/') {
                depth += 1;
                if skip == 0 && (tag.contains("x-translation") || tag.contains("x-roman")) { skip = depth; }
            }
        }
        if skip == 0 { line.push_str(rest); }
        let line = entities(&line.split_whitespace().collect::<Vec<_>>().join(" "));
        if line.is_empty() { continue; }
        last = last.max(begin);
        out += &format!("{}{line}\n", stamp(begin));
    }
    (!out.is_empty()).then(|| out + &stamp(last + 4.0))
}

/// Всё, кроме букв и цифр латиницы, кодируется для адреса.
pub fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Убирает приписки сайтов в конце скопированного текста; строки самой песни не трогает.
pub fn clean_lyrics(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    while let Some(last) = lines.last() {
        let last = last.trim().to_lowercase();
        let junk = last.is_empty() || last.trim_start_matches(|c: char| c.is_ascii_digit()) == "embed"
            || last.starts_with("you might also like") || last.starts_with("источник:") || last.starts_with("source:");
        if !junk { break; }
        lines.pop();
    }
    lines.join("\n").trim_start_matches('\n').to_string()
}

pub fn base64(text: &str) -> Vec<u8> {
    let (mut out, mut buffer, mut bits) = (Vec::new(), 0u32, 0);
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((buffer >> bits) as u8); }
    }
    out
}

/// Убирает строки с авторами из китайских источников; None, если меток времени нет.
pub fn synced(text: &str) -> Option<String> {
    const CREDITS: [&str; 5] = ["作词", "作曲", "编曲", "制作人", "纯音乐"];
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().filter(|l| !CREDITS.iter().any(|c| l.contains(c))).collect();
    let timed = lines.iter().filter(|l| {
        let l = l.trim_start();
        l.starts_with('[') && l[1..].starts_with(|c: char| c.is_ascii_digit()) && l.split_once(']').is_some_and(|(_, t)| !t.trim().is_empty())
    }).count();
    (timed > 3).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs() {
        assert!(same_song("Kino", "Gruppa krovi", "KINO", "Gruppa Krovi (Remastered)"));
        assert!(same_song("Starset", "My Demons", "STARSET", "My Demons (feat. X)"));
        assert!(!same_song("Starset", "My Demons", "Starset", "My Demons (Remix)"));
        assert!(!same_song("Starset", "My Demons", "Other", "My Demons"));
        assert!(!same_song("Kino", "Song", "Kino", "Another Song Entirely"));
    }

    #[test]
    fn spacing() {
        let names: Vec<String> = ["a", "a", "b", "a", "c"].map(String::from).into();
        let mut order = [0, 1, 2, 3, 4];
        spread(&mut order, &names);
        assert_eq!(order, [0, 2, 1, 4, 3]);
        assert_eq!(main_artist("Starset feat. X"), "starset");
    }

    #[test]
    fn pasted() {
        assert_eq!(clean_lyrics("\nПривет \r\nмир\n\n12Embed\nИсточник: сайт\n"), "Привет\nмир");
        assert_eq!(clean_lyrics("Embed me\nx"), "Embed me\nx");
        assert_eq!(encode("a b&я"), "a%20b%26%D1%8F");
    }

    #[test]
    fn timed() {
        let xml = r#"<tt><body><div><p begin="00:01.500" end="3"><span begin="1">Hel</span><span begin="2">lo</span> <span begin="2">&amp; bye</span><span ttm:role="x-translation"><span>пока</span></span></p>
            <p begin="62.5s">Дальше</p></div></body></tt>"#;
        assert_eq!(ttml(xml).unwrap(), "[00:01.50]Hello & bye\n[01:02.50]Дальше\n[01:06.50]");
        assert!(ttml("<tt></tt>").is_none());
    }

    #[test]
    fn text() {
        assert_eq!(base64("0J/RgNC40LLQtdGC"), "Привет".as_bytes());
        assert_eq!(base64("aGk="), b"hi");
        assert!(synced("[00:01.0]a\n[00:02.0]b\n[00:03.0]c\n[00:04.0]d").is_some());
        assert!(synced("просто слова\nещё").is_none());
        assert!(synced("[00:00.0] 作词 : x\n[00:01.0]纯音乐，请欣赏").is_none());
    }
}
