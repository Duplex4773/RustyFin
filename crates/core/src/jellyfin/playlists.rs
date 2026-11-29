use super::*;
use crate::preferences;
use std::collections::BTreeSet;

pub struct TitleOrganization {
    pub watch_later: bool,
    pub playlists: Result<Vec<Item>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaylistAction {
    MoveUp(usize),
    MoveDown(usize),
    Remove,
}

impl PlaylistAction {
    pub fn for_entry(index: usize, total: usize) -> impl Iterator<Item = Self> {
        [
            index.checked_sub(1).map(Self::MoveUp),
            index
                .checked_add(1)
                .filter(|next| *next < total)
                .map(Self::MoveDown),
            Some(Self::Remove),
        ]
        .into_iter()
        .flatten()
    }

    pub fn destination(self) -> Option<usize> {
        match self {
            Self::MoveUp(index) | Self::MoveDown(index) => Some(index),
            Self::Remove => None,
        }
    }
}

impl Server {
    pub fn title_organization(&self, item: &Item) -> Result<TitleOrganization> {
        self.ensure_origin(item)?;
        Ok(TitleOrganization {
            watch_later: self.watch_later()?.contains(&item.id),
            playlists: self.playlists(),
        })
    }

    pub fn set_title_watch_later(&self, item: &Item, add: bool) -> Result<()> {
        self.ensure_origin(item)?;
        self.set_watch_later(&item.id, add)
    }

    pub fn watch_later(&self) -> Result<BTreeSet<String>> {
        preferences::load(&self.profile_path()?.join("watch-later.json"))
    }
    pub fn set_watch_later(&self, id: &str, add: bool) -> Result<()> {
        let dir = self.profile_path()?;
        std::fs::create_dir_all(&dir)?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join("watch-later.lock"))?;
        file.lock()?;
        let mut ids = self.watch_later()?;
        if add {
            ids.insert(id.into());
        } else {
            ids.remove(id);
        }
        preferences::save(&dir.join("watch-later.json"), &ids)
    }
    pub fn playlists(&self) -> Result<Vec<Item>> {
        let q = CatalogQuery {
            kind: "Playlist",
            ..Default::default()
        };
        let mut items = vec![];
        loop {
            let page = self.catalog(&q, None, items.len(), 100)?;
            let empty = page.items.is_empty();
            items.extend(page.items);
            if empty || items.len() >= page.total_record_count {
                return Ok(items);
            }
        }
    }
    pub fn add_to_playlist(&self, list: Option<&str>, name: &str, item: &Item) -> Result<()> {
        self.ensure_origin(item)?;
        let request = match list {
            Some(id) => self
                .post(&["Playlists", id, "Items"])
                .query(&[("ids", item.id.as_str()), ("userId", self.user_id()?)]),
            None => return self.create_playlist(name, std::slice::from_ref(&item.id)),
        };
        request
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url())?;
        Ok(())
    }
    pub fn create_playlist(&self, name: &str, ids: &[String]) -> Result<()> {
        ensure!(!name.trim().is_empty(), "Enter a playlist name.");
        ensure!(!ids.is_empty(), "Choose at least one item.");
        self.post(&["Playlists"])
            .json(&json!({"Name":name.trim(),"Ids":ids,"UserId":self.user_id()?,"IsPublic":false}))
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url())?;
        Ok(())
    }
    pub fn edit_playlist_entry(
        &self,
        list: &str,
        entry: &str,
        destination: Option<usize>,
    ) -> Result<()> {
        let request = match destination {
            Some(index) => self.post(&[
                "Playlists",
                list,
                "Items",
                entry,
                "Move",
                &index.to_string(),
            ]),
            None => self
                .request(reqwest::Method::DELETE, &["Playlists", list, "Items"])
                .query(&[("entryIds", entry)]),
        };
        request
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    #[test]
    fn authenticated_edits_use_entry_ids_and_preserve_queue_order() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server::restore(
            Account {
                server: format!("http://{}", listener.local_addr().unwrap()),
                device: "test".into(),
                user: "profile".into(),
                username: None,
                token: "fixture".into(),
            },
            test_config(),
        )
        .unwrap();
        let worker = std::thread::spawn(move || {
            let mut requests = vec![];
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut len = 0;
                let mut authenticated = false;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some((key, val)) = header.split_once(':') {
                        if key.eq_ignore_ascii_case("content-length") {
                            len = val.trim().parse().unwrap()
                        }
                        if key.eq_ignore_ascii_case("authorization") {
                            authenticated = val.contains("Token=\"fixture\"")
                        }
                    }
                }
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                requests.push((first, body, authenticated));
                stream
                    .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                    .unwrap();
            }
            requests
        });
        let item: Item = serde_json::from_value(json!({"Id":"movie","Name":"Film"})).unwrap();
        server
            .create_playlist(
                " Weekend ",
                &["movie".into(), "second".into(), "movie".into()],
            )
            .unwrap();
        server.add_to_playlist(Some("weekend"), "", &item).unwrap();
        server
            .edit_playlist_entry("weekend", "copy-3", Some(0))
            .unwrap();
        server
            .edit_playlist_entry("weekend", "copy-3", None)
            .unwrap();
        let log = worker.join().unwrap();
        assert!(log.iter().all(|(_, _, auth)| *auth));
        let body: serde_json::Value = serde_json::from_slice(&log[0].1).unwrap();
        assert_eq!(
            body,
            json!({"Name":"Weekend","Ids":["movie","second","movie"],"IsPublic":false,"UserId":"profile"})
        );
        assert!(
            log[1]
                .0
                .starts_with("POST /Playlists/weekend/Items?ids=movie&userId=profile ")
        );
        assert!(
            log[2]
                .0
                .starts_with("POST /Playlists/weekend/Items/copy-3/Move/0 ")
        );
        assert!(
            log[3]
                .0
                .starts_with("DELETE /Playlists/weekend/Items?entryIds=copy-3 ")
        );
    }
}
