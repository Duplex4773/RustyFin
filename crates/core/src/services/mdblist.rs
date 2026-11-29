use crate::jellyfin::Item;
use anyhow::{Result, ensure};
use reqwest::blocking::Client;
use serde::Deserialize;
use std::time::Duration;

pub struct Ratings {
    http: Client,
    key: String,
}
#[derive(Clone, Deserialize)]
pub struct Rating {
    pub source: String,
    pub score: Option<f64>,
    pub value: Option<f64>,
}
impl Rating {
    pub fn imdb_score(&self) -> Option<f64> {
        if !self.source.eq_ignore_ascii_case("imdb") {
            return None;
        }
        self.value
            .filter(|&score| score > 0. && score <= 10.)
            .or_else(|| {
                self.score
                    .filter(|&score| score > 0. && score <= 100.)
                    .map(|score| score / 10.)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::Rating;

    #[test]
    fn imdb_score_requires_attribution_and_uses_the_ten_point_scale() {
        let mut rating = Rating {
            source: "tmdb".into(),
            value: Some(8.4),
            score: Some(84.),
        };
        assert_eq!(rating.imdb_score(), None);

        rating.source = "IMDb".into();
        rating.score = Some(83.);
        assert_eq!(rating.imdb_score(), Some(8.4));
        rating.value = None;
        assert_eq!(rating.imdb_score(), Some(8.3));
        rating.score = Some(101.);
        assert_eq!(rating.imdb_score(), None);
    }
}

impl Ratings {
    pub fn new(key: String) -> Result<Self> {
        ensure!(!key.trim().is_empty(), "Enter the MDBList API key.");
        Ok(Self {
            http: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(8))
                .build()?,
            key,
        })
    }
    fn get<T: serde::de::DeserializeOwned>(&self, path: &[&str]) -> Result<T> {
        let mut url = url::Url::parse("https://api.mdblist.com/")?;
        url.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .extend(path.iter().copied());
        self.http
            .get(url)
            .query(&[("apikey", &self.key)])
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json())
            .map_err(|e| e.without_url().into())
    }
    pub fn verify(&self) -> Result<()> {
        let _: serde_json::Value = self.get(&["user"])?;
        Ok(())
    }
    pub fn lookup(&self, item: &Item) -> Result<Vec<Rating>> {
        let kind = match item.kind.as_str() {
            "Movie" => "movie",
            "Series" => "show",
            _ => return Ok(vec![]),
        };
        let Some(ids) = &item.provider_ids else {
            return Ok(vec![]);
        };
        let Some((provider, id)) = ["imdb", "tmdb", "tvdb"].into_iter().find_map(|p| {
            ids.iter()
                .find(|(k, v)| k.eq_ignore_ascii_case(p) && !v.is_empty())
                .map(|(_, v)| (p, v))
        }) else {
            return Ok(vec![]);
        };
        #[derive(Deserialize)]
        struct Detail {
            #[serde(default)]
            ratings: Vec<Rating>,
        }
        let result: Detail = self.get(&[provider, kind, id, ""])?;
        Ok(result
            .ratings
            .into_iter()
            .filter(|r| r.score.is_some() || r.value.is_some())
            .collect())
    }
}
