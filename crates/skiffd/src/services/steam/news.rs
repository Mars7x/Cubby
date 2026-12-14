//! A Steam game's news (`Request::News`): its developer's own posts from
//! Steam's public news feed, patch notes among them, their markup (Steam's
//! BBCode) made into headings, paragraphs and list items. The feed also
//! carries the press's posts, in whatever language: those are left out.
//! Kept a while, so going back to a game doesn't ask again.

use super::appid;
use crate::Service;
use skiff_core::{GameId, UnixTime};
use skiff_proto::{Error, ErrorKind, NewsBlock, NewsPost, Response};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How many posts a game's news shows.
const POSTS: usize = 12;
/// How long a game's news is kept before it's asked for again.
const KEPT_FOR: Duration = Duration::from_secs(30 * 60);
/// The feed of the developer's own announcements.
const OWN_FEED: &str = "steam_community_announcements";

/// Each game's news, and when it was fetched.
#[derive(Debug, Default)]
pub(crate) struct NewsKept(Mutex<HashMap<u32, (Instant, Vec<NewsPost>)>>);

impl Service {
    /// `game`'s news, from what's kept if it's recent.
    pub(crate) fn steam_news(&self, game: &GameId) -> Result<Response, Error> {
        let appid = appid(game)?;
        let kept = &self.services.steam.news.0;
        if let Some((at, posts)) = crate::util::lock(kept).get(&appid)
            && at.elapsed() < KEPT_FOR
        {
            return Ok(Response::News(posts.clone()));
        }
        let url = format!(
            "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid={appid}&count=40&maxlength=0&feeds={OWN_FEED}&format=json"
        );
        let text = ureq::get(&url)
            .call()
            .map_err(|err| Error::new(ErrorKind::Store, format!("couldn't fetch its news: {err}")))?
            .body_mut()
            .with_config()
            .limit(16 * 1024 * 1024)
            .read_to_string()
            .map_err(|err| Error::new(ErrorKind::Store, err.to_string()))?;
        let posts = posts(&text);
        crate::util::lock(kept).insert(appid, (Instant::now(), posts.clone()));
        Ok(Response::News(posts))
    }
}

/// The developer's own posts in a news feed's answer, newest first.
fn posts(answer: &str) -> Vec<NewsPost> {
    let Ok(answer) = serde_json::from_str::<serde_json::Value>(answer) else {
        return Vec::new();
    };
    let Some(items) = answer["appnews"]["newsitems"].as_array() else {
        return Vec::new();
    };
    let mut posts: Vec<NewsPost> = items
        .iter()
        .filter(|item| item["feedname"].as_str() == Some(OWN_FEED))
        .filter_map(|item| {
            let tags: Vec<&str> = item["tags"]
                .as_array()
                .map(|tags| tags.iter().filter_map(|tag| tag.as_str()).collect())
                .unwrap_or_default();
            Some(NewsPost {
                title: item["title"].as_str()?.trim().to_owned(),
                date: UnixTime(item["date"].as_u64()?),
                patch_notes: tags.contains(&"patchnotes"),
                url: item["url"].as_str().unwrap_or_default().to_owned(),
                blocks: blocks(item["contents"].as_str().unwrap_or_default()),
            })
        })
        .collect();
    posts.sort_by_key(|post| std::cmp::Reverse(post.date.0));
    posts.truncate(POSTS);
    posts
}

/// Steam's BBCode as blocks: `[h1]`–`[h3]` headings, `[*]` list items,
/// `[p]` (or blank lines, in older posts) paragraphs. Pictures, videos and
/// other markup are left out; `\[` is a bracket of the text's own.
pub(crate) fn blocks(text: &str) -> Vec<NewsBlock> {
    /// Stands for an escaped bracket while tags are read.
    const BRACKET: char = '\u{E000}';
    let text = text.replace("\\[", &BRACKET.to_string());
    let mut blocks = Vec::new();
    let mut current = String::new();
    // What the text being gathered becomes: a list item, a heading, or a
    // paragraph.
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Paragraph,
        Heading,
        Item,
    }
    let mut kind = Kind::Paragraph;
    // Inside a picture, video or the like: its contents aren't text.
    let mut skipping: Option<String> = None;
    let flush = |current: &mut String, kind: Kind, blocks: &mut Vec<NewsBlock>| {
        // Older posts list things as lines starting with a dash.
        let mut pieces: Vec<(Kind, String)> = vec![(kind, String::new())];
        for line in current.lines() {
            let trimmed = line.trim_start();
            let listed = (kind == Kind::Paragraph)
                .then(|| {
                    ["- ", "* ", "\u{2022} "]
                        .iter()
                        .find_map(|mark| trimmed.strip_prefix(mark))
                })
                .flatten();
            match listed {
                Some(rest) => pieces.push((Kind::Item, rest.to_owned())),
                None => {
                    let last = pieces.last_mut().expect("starts with one");
                    last.1.push(' ');
                    last.1.push_str(line);
                }
            }
        }
        current.clear();
        for (kind, text) in pieces {
            let words: Vec<&str> = text.split_whitespace().collect();
            let line = words.join(" ").replace(BRACKET, "[");
            if line.is_empty() {
                continue;
            }
            blocks.push(match kind {
                Kind::Heading => NewsBlock::Heading(line),
                Kind::Item => NewsBlock::Item(line),
                Kind::Paragraph => NewsBlock::Paragraph(line),
            });
        }
    };
    let mut rest = text.as_str();
    while !rest.is_empty() {
        // Text up to the next tag (or the end); in older posts, a blank
        // line ends a paragraph.
        let open = rest.find('[').unwrap_or(rest.len());
        if skipping.is_none() {
            let mut parts = rest[..open].split("\n\n").peekable();
            while let Some(part) = parts.next() {
                current.push_str(part);
                if parts.peek().is_some() {
                    flush(&mut current, kind, &mut blocks);
                    if kind == Kind::Heading {
                        kind = Kind::Paragraph;
                    }
                }
            }
        }
        if open == rest.len() {
            break;
        }
        let Some(close) = rest[open..].find(']') else {
            break;
        };
        let tag = rest[open + 1..open + close].trim().to_lowercase();
        rest = &rest[open + close + 1..];
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c == '=' || c.is_whitespace())
            .next()
            .unwrap_or_default()
            .to_owned();
        let closing = tag.starts_with('/');
        if let Some(skipped) = &skipping {
            if closing && *skipped == name {
                skipping = None;
            }
            continue;
        }
        match (name.as_str(), closing) {
            ("img" | "video" | "previewyoutube" | "dynamiclink" | "table", false) => {
                skipping = Some(name);
            }
            ("h1" | "h2" | "h3", false) => {
                flush(&mut current, kind, &mut blocks);
                kind = Kind::Heading;
            }
            ("h1" | "h2" | "h3", true) => {
                flush(&mut current, kind, &mut blocks);
                kind = Kind::Paragraph;
            }
            ("*", false) => {
                flush(&mut current, kind, &mut blocks);
                kind = Kind::Item;
            }
            ("list" | "olist", _) => {
                flush(&mut current, kind, &mut blocks);
                kind = Kind::Paragraph;
            }
            // A list item's text may come in a paragraph of its own.
            ("p", false) if kind != Kind::Item => {
                flush(&mut current, kind, &mut blocks);
                kind = Kind::Paragraph;
            }
            ("p", true) if kind != Kind::Item => {
                flush(&mut current, kind, &mut blocks);
            }
            ("hr" | "br", _) if kind == Kind::Paragraph => {
                flush(&mut current, kind, &mut blocks);
            }
            _ => {}
        }
    }
    flush(&mut current, kind, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_notes_read_as_headings_and_items() {
        let text = r"[p]\[ MAPS ][/p][p]Cobblestone[/p][list][*][p]Fixed a spot in Princess tower.[/p][*][p]Fixed a ledge.[/p][/list][h2]Other[/h2]Thanks, [b]everyone[/b]![img]{STEAM_CLAN_IMAGE}/x.png[/img]";
        assert_eq!(
            blocks(text),
            vec![
                NewsBlock::Paragraph("[ MAPS ]".into()),
                NewsBlock::Paragraph("Cobblestone".into()),
                NewsBlock::Item("Fixed a spot in Princess tower.".into()),
                NewsBlock::Item("Fixed a ledge.".into()),
                NewsBlock::Heading("Other".into()),
                NewsBlock::Paragraph("Thanks, everyone!".into()),
            ]
        );
    }

    #[test]
    fn older_posts_split_at_blank_lines() {
        assert_eq!(
            blocks("First line\nstill first.\n\nSecond."),
            vec![
                NewsBlock::Paragraph("First line still first.".into()),
                NewsBlock::Paragraph("Second.".into()),
            ]
        );
    }

    #[test]
    fn dashed_lines_are_list_items() {
        assert_eq!(
            blocks("An update:\n- Fixed one.\n- Fixed\ntwo."),
            vec![
                NewsBlock::Paragraph("An update:".into()),
                NewsBlock::Item("Fixed one.".into()),
                NewsBlock::Item("Fixed two.".into()),
            ]
        );
    }

    #[test]
    fn only_the_developers_own_posts_newest_first() {
        let answer = r#"{"appnews":{"newsitems":[
            {"title":"Older","date":10,"feedname":"steam_community_announcements","url":"u1","contents":"a","tags":["patchnotes"]},
            {"title":"Press","date":30,"feedname":"PlayGround.ru","url":"u2","contents":"b"},
            {"title":"Newer","date":20,"feedname":"steam_community_announcements","url":"u3","contents":"c"}
        ]}}"#;
        let found = posts(answer);
        assert_eq!(
            found
                .iter()
                .map(|post| post.title.as_str())
                .collect::<Vec<_>>(),
            ["Newer", "Older"]
        );
        assert!(found[1].patch_notes);
        assert!(!found[0].patch_notes);
    }
}
