use std::collections::HashMap;
use std::time::Duration;

use once_cell::sync::Lazy;
use reqwest::Client;
use serde_json::Value;
use tokio::sync::RwLock;

static TRANS_CLIENT: Lazy<Client> = Lazy::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .expect("Failed to create translation HTTP client")
});

static TRANS_CACHE: Lazy<RwLock<HashMap<String, String>>> =
    Lazy::new(|| RwLock::new(HashMap::new()));

/// Primary free endpoint: Google Chrome extension dictionary API (`clients5.google.com`)
/// Supports `sl=auto`, preserves `\n` line breaks, requires zero API keys.
async fn google_clients5_translate_raw(text: &str, target_lang: &str) -> Result<String, String> {
    let resp = TRANS_CLIENT
        .get("https://clients5.google.com/translate_a/t")
        .query(&[
            ("client", "dict-chrome-ex"),
            ("sl", "auto"),
            ("tl", target_lang),
            ("q", text),
        ])
        .send()
        .await
        .map_err(|e| format!("Ошибка сети clients5: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("clients5 HTTP {}", resp.status()));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Ошибка JSON clients5: {e}"))?;

    // Format can be `[["translated text", "en"]]` OR `["translated text", "en"]`
    if let Some(arr) = val.as_array() {
        if let Some(first_str) = arr.first().and_then(|v| v.as_str()) {
            if !first_str.is_empty() {
                return Ok(first_str.to_string());
            }
        }
        if let Some(nested) = arr.first().and_then(|v| v.as_array()) {
            if let Some(s) = nested.first().and_then(|v| v.as_str()) {
                if !s.is_empty() {
                    return Ok(s.to_string());
                }
            }
        }
    }
    Err("Пустой ответ clients5".to_string())
}

async fn google_gtx_translate_raw(text: &str, target_lang: &str) -> Result<String, String> {
    let resp = TRANS_CLIENT
        .get("https://translate.googleapis.com/translate_a/single")
        .query(&[
            ("client", "gtx"),
            ("sl", "auto"),
            ("tl", target_lang),
            ("dt", "t"),
            ("q", text),
        ])
        .send()
        .await
        .map_err(|e| format!("Ошибка сети gtx: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("gtx HTTP {}", resp.status()));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("Ошибка JSON gtx: {e}"))?;

    let mut out = String::new();
    if let Some(arr) = val.get(0).and_then(|v| v.as_array()) {
        for seg in arr {
            if let Some(part) = seg.get(0).and_then(|v| v.as_str()) {
                out.push_str(part);
            }
        }
    }
    if out.is_empty() {
        return Err("Пустой ответ gtx".to_string());
    }
    Ok(out)
}

async fn mymemory_translate_line(text: &str, target_lang: &str) -> Option<String> {
    // Detect Cyrillic -> ru|target, otherwise en|target
    let has_cyrillic = text.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c));
    let src = if has_cyrillic && target_lang != "ru" {
        "ru"
    } else if target_lang == "en" {
        "ru"
    } else {
        "en"
    };
    let pair = format!("{src}|{target_lang}");
    let resp = TRANS_CLIENT
        .get("https://api.mymemory.translated.net/get")
        .query(&[("q", text), ("langpair", pair.as_str())])
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    let tr = val
        .pointer("/responseData/translatedText")
        .and_then(|v| v.as_str())?
        .trim()
        .to_string();
    if tr.is_empty() { None } else { Some(tr) }
}

async fn translate_block_free(text: &str, target_lang: &str) -> Result<String, String> {
    if let Ok(res) = google_clients5_translate_raw(text, target_lang).await {
        return Ok(res);
    }
    google_gtx_translate_raw(text, target_lang).await
}

/// Free, zero-API-key batch lyrics translation using `clients5.google.com` -> `gtx` -> `MyMemory`
/// (with in-memory caching and automatic 1:1 line-count preservation).
pub async fn translate_lyrics_lines(
    lines: Vec<String>,
    target_lang: &str,
) -> Result<Vec<String>, String> {
    let lang = target_lang.trim();
    if lang.is_empty() {
        return Err("Не указан язык перевода".to_string());
    }
    if lines.is_empty() {
        return Ok(Vec::new());
    }

    let mut results: Vec<Option<String>> = vec![None; lines.len()];
    let mut missing_indices: Vec<usize> = Vec::new();

    {
        let cache = TRANS_CACHE.read().await;
        for (idx, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                results[idx] = Some(String::new());
                continue;
            }
            let key = format!("{lang}|{trimmed}");
            if let Some(hit) = cache.get(&key) {
                results[idx] = Some(hit.clone());
            } else {
                missing_indices.push(idx);
            }
        }
    }

    if missing_indices.is_empty() {
        return Ok(results.into_iter().map(|o| o.unwrap_or_default()).collect());
    }

    let mut batches: Vec<Vec<usize>> = Vec::new();
    let mut cur_batch: Vec<usize> = Vec::new();
    let mut cur_chars: usize = 0;
    for idx in missing_indices {
        let len = lines[idx].trim().len() + 2;
        if !cur_batch.is_empty() && (cur_batch.len() >= 18 || cur_chars + len > 1300) {
            batches.push(std::mem::take(&mut cur_batch));
            cur_chars = 0;
        }
        cur_batch.push(idx);
        cur_chars += len;
    }
    if !cur_batch.is_empty() {
        batches.push(cur_batch);
    }

    let futs = batches.into_iter().map(|batch| {
        let texts: Vec<String> = batch.iter().map(|&i| lines[i].trim().to_string()).collect();
        let lang_owned = lang.to_string();
        async move {
            let joined = texts.join("\n");
            let translated_vec = match translate_block_free(&joined, &lang_owned).await {
                Ok(joined_tr) => {
                    let split: Vec<String> = joined_tr
                        .lines()
                        .map(|s| s.trim().to_string())
                        .collect();
                    if split.len() == texts.len() {
                        split
                    } else {
                        let mut single = Vec::with_capacity(texts.len());
                        for t in &texts {
                            if let Ok(val) = translate_block_free(t, &lang_owned).await {
                                single.push(val.trim().to_string());
                            } else if let Some(fb) = mymemory_translate_line(t, &lang_owned).await {
                                single.push(fb);
                            } else {
                                single.push(String::new());
                            }
                        }
                        single
                    }
                }
                Err(_) => {
                    let mut single = Vec::with_capacity(texts.len());
                    for t in &texts {
                        if let Some(fb) = mymemory_translate_line(t, &lang_owned).await {
                            single.push(fb);
                        } else {
                            single.push(String::new());
                        }
                    }
                    single
                }
            };
            (batch, texts, translated_vec)
        }
    });

    let batch_outputs = futures::future::join_all(futs).await;
    {
        let mut cache = TRANS_CACHE.write().await;
        for (batch, origs, trs) in batch_outputs {
            for ((idx, orig), tr) in batch.into_iter().zip(origs.into_iter()).zip(trs.into_iter()) {
                if !tr.is_empty() {
                    cache.insert(format!("{lang}|{orig}"), tr.clone());
                }
                results[idx] = Some(tr);
            }
        }
    }

    Ok(results.into_iter().map(|o| o.unwrap_or_default()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn live_verify_free_translation() {
        let input = vec![
            "I said ooh I'm blinded by the lights".to_string(),
            "No I can't sleep until I feel your touch".to_string(),
        ];
        let out = translate_lyrics_lines(input, "ru")
            .await
            .expect("free translation failed");
        println!("FREE TRANSLATION LIVE => {:?}", out);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|s| !s.is_empty()));
    }
}
