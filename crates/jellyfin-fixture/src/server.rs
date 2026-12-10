use crate::playback::{EMBEDDED_SUBTITLE, ENGLISH_AUDIO, EXTERNAL_SUBTITLE, SPANISH_AUDIO};
use serde_json::{Value, json};
use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tiny_http::{Header, Request, Response, Server, StatusCode};

pub type Report = (String, String, Value);
#[derive(Clone)]
pub struct Call {
    pub account: String,
    pub route: String,
    pub byte_range: String,
    pub selected_source: Option<String>,
    pub enable_transcoding: Option<bool>,
    pub max_streaming_bitrate: Option<u64>,
    pub resolution_limit: Option<(u32, u32)>,
    pub progress: Option<(u64, bool)>,
    pub device: String,
    pub installation: String,
    pub version: String,
}
pub struct Fixture {
    address: SocketAddr,
    reports: Arc<Mutex<Vec<Report>>>,
    calls: Arc<Mutex<Vec<Call>>>,
    shutdown: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Fixture {
    pub fn start() -> io::Result<Self> {
        Self::bind("127.0.0.1:0".parse().unwrap())
    }
    pub fn bind(address: SocketAddr) -> io::Result<Self> {
        if !address.ip().is_loopback() {
            return Err(io::Error::other("Choose a loopback address"));
        }
        let server = Server::http(address).map_err(io::Error::other)?;
        let address = server.server_addr().to_ip().unwrap();
        let reports = Arc::new(Mutex::new(Vec::new()));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let (events, requests, stop) = (
            Arc::clone(&reports),
            Arc::clone(&calls),
            Arc::clone(&shutdown),
        );
        let worker = thread::spawn(move || {
            while !stop.load(Ordering::Acquire) {
                match server.recv_timeout(Duration::from_millis(50)) {
                    Ok(Some(request)) => {
                        let _ = serve(request, &events, &requests);
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            address,
            reports,
            calls,
            shutdown,
            worker: Some(worker),
        })
    }
    pub fn url(&self, account: &str) -> String {
        format!("http://{}/{account}", self.address)
    }
    pub fn reports(&self) -> Vec<Report> {
        self.reports.lock().unwrap().clone()
    }
    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
const MEDIA: &[u8] = include_bytes!("../assets/episode.mkv");

fn source(id: &str) -> Value {
    let mut source = json!({"Id":match id {"episode-1"=>"ep-cut-1","episode-2"=>"ep-cut-2",_=>"cut"},"Container":"mkv","RunTimeTicks":1200000000,"SupportsDirectPlay":true,"MediaStreams":[{"Type":"Video","Index":0,"Codec":"h264"},{"Type":"Audio","Index":1,"Codec":"aac"}]});
    if id.starts_with("episode-") {
        source["Bitrate"] = json!(5_400_000);
        // Sidecar-first numbering as returned by Jellyfin 10.11. Inside the MKV the
        // video, English audio, Spanish audio and embedded SRT have indices 0–3.
        source["DefaultAudioStreamIndex"] = json!(ENGLISH_AUDIO);
        source["MediaStreams"] = json!([
            {"Type":"Subtitle","Index":EXTERNAL_SUBTITLE,"Codec":"subrip","IsExternal":true,"IsTextSubtitleStream":true,"Language":"eng","DisplayTitle":"English (SRT)"},
            {"Type":"Video","Index":1,"Codec":"h264","Width":128,"Height":72,"RealFrameRate":30,"BitDepth":8,"VideoRange":"SDR","VideoRangeType":"SDR"},
            {"Type":"Audio","Index":ENGLISH_AUDIO,"Codec":"aac","Language":"eng","IsDefault":true,"DisplayTitle":"English AAC"},
            {"Type":"Audio","Index":SPANISH_AUDIO,"Codec":"aac","Language":"spa","DisplayTitle":"Spanish AAC"},
            {"Type":"Subtitle","Index":EMBEDDED_SUBTITLE,"Codec":"subrip","IsExternal":false,"IsTextSubtitleStream":true,"Language":"eng","DisplayTitle":"Embedded (SRT)"}
        ]);
    }
    source
}
fn item(prefix: &str, id: &str) -> Value {
    let mut data = json!({"Id":id,"ImageTags":{"Primary":"fixture-art"},"BackdropImageTags":["fixture-art"],"Type":"Movie","Name":prefix,"RunTimeTicks":1200000000,"UserData":{"PlaybackPositionTicks":420000000},"Chapters":[{"Name":"Opening","StartPositionTicks":0}]});
    if id == "collection" {
        data["Type"] = json!("BoxSet");
        data["Name"] = json!(format!("{prefix} fixture collection"));
    } else if id == "fallback-film" {
        data["MediaSources"] = fallback_sources();
    } else if id.starts_with("episode-") {
        let index = if id == "episode-1" { 1 } else { 2 };
        data["MediaSources"] = json!([source(id)]);
        data["Type"] = json!("Episode");
        data["Name"] = json!(format!("Fixture episode {index}"));
        data["SeriesId"] = json!("series");
        data["ParentId"] = json!("season-1");
        data["SeasonId"] = json!("season-1");
        data["SeriesName"] = json!("Fixture series");
        data["ParentIndexNumber"] = json!(1);
        data["IndexNumber"] = json!(index);
    } else if id == "season-1" {
        data["Type"] = json!("Season");
        data["Name"] = json!("Season 1");
        data["SeriesId"] = json!("series");
        data["ParentId"] = json!("series");
        data["IndexNumber"] = json!(1);
    } else if id == "series" {
        data["Type"] = json!("Series");
        data["Name"] = json!("Fixture series");
    }
    data
}

fn fallback_sources() -> Value {
    json!([
        {"Id": "unsupported-cut", "Container": "mkv", "SupportsDirectPlay": false, "MediaStreams": [
            {"Type": "Video", "Index": 0, "Codec": "hevc", "VideoRangeType": "DOVI", "DvProfile": 5},
            {"Type": "Audio", "Index": 1, "Codec": "aac"},
            {"Type": "Audio", "Index": 3, "Codec": "aac", "Language": "spa"}
        ]},
        source("film")
    ])
}
fn header(req: &Request, key: &str) -> String {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(key))
        .map(|h| h.value.to_string())
        .unwrap_or_default()
}
fn json_response(req: Request, status: u16, data: Value) -> io::Result<()> {
    req.respond(
        Response::from_string(data.to_string())
            .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
            .with_status_code(status),
    )
}

fn serve(
    mut req: Request,
    reports: &Mutex<Vec<Report>>,
    calls: &Mutex<Vec<Call>>,
) -> io::Result<()> {
    let url =
        url::Url::parse(&format!("http://localhost{}", req.url())).map_err(io::Error::other)?;
    if url.path() == "/__fixture/reports" {
        return json_response(req, 200, json!(*reports.lock().unwrap()));
    }
    let mut path = url.path().trim_start_matches('/').split('/');
    let prefix = path.next().unwrap_or_default();
    if !matches!(prefix, "east" | "west") {
        return json_response(req, 404, Value::Null);
    }
    let parts: Vec<_> = path.collect();
    let route = parts.join("/");
    let auth = header(&req, "Authorization");
    let params = |name: &str| {
        auth.trim_start_matches("MediaBrowser ")
            .split(',')
            .filter_map(|x| x.trim().split_once('='))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.trim_matches('"').to_owned())
            .unwrap_or_default()
    };
    let query = |key: &str| {
        url.query_pairs()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.into_owned())
    };
    let secret = format!("secret-{prefix}");
    let public = route.starts_with("QuickConnect/")
        || route.starts_with("Users/Authenticate")
        || route == "System/Info/Public";
    if !public && params("Token") != secret && query("ApiKey").as_deref() != Some(&secret) {
        return json_response(req, 401, Value::Null);
    }

    let mut body = Vec::new();
    req.as_reader().take(1024 * 1024).read_to_end(&mut body)?;
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let resolution_limit = || {
        let conditions = body["DeviceProfile"]["CodecProfiles"][0]["Conditions"].as_array()?;
        let limit = |dimension: &str| -> Option<u32> {
            conditions.iter().find(|condition| {
                condition["Property"] == dimension && condition["Condition"] == "LessThanEqual"
            })?["Value"]
                .as_str()?
                .parse()
                .ok()
        };
        limit("Width").zip(limit("Height"))
    };
    calls.lock().unwrap().push(Call {
        account: prefix.into(),
        route: route.clone(),
        byte_range: header(&req, "Range"),
        selected_source: query("mediaSourceId")
            .or_else(|| body["MediaSourceId"].as_str().map(str::to_owned)),
        enable_transcoding: body["EnableTranscoding"].as_bool(),
        max_streaming_bitrate: body["MaxStreamingBitrate"].as_u64(),
        resolution_limit: resolution_limit(),
        progress: body["PlaybackPositionTicks"]
            .as_u64()
            .zip(body["Played"].as_bool()),
        device: params("Device"),
        installation: params("DeviceId"),
        version: params("Version"),
    });
    let user =
        json!({"ServerId":prefix,"AccessToken":secret,"User":{"Id":"same-user","Name":prefix}});
    let page = |items: Vec<Value>| json!({"TotalRecordCount":items.len(),"Items":items});
    let response = match parts.as_slice() {
        ["System", "Info", "Public"] => {
            json!({"ServerName":prefix,"Id":prefix,"Version":"10.11.0"})
        }
        ["System", "Endpoint"] => json!({"IsLocal":false,"IsInNetwork":prefix == "east"}),
        ["QuickConnect", "Initiate"] => json!({"Code":"123456","Secret":"pairing"}),
        ["QuickConnect", "Connect"] if query("secret").as_deref() == Some("pairing") => {
            json!({"Authenticated":true})
        }
        ["Users", "AuthenticateWithQuickConnect"] if body["Secret"] == "pairing" => user,
        ["Users", "AuthenticateByName"]
            if body["Username"] == prefix && body["Pw"] == "fixture-password" =>
        {
            user
        }
        ["Users", "Me"] => json!({"Id":"same-user","Name":prefix,"ServerId":prefix}),
        ["Users", _] => return json_response(req, 401, Value::Null),
        ["UserViews"] => page(vec![
            json!({"Id":"movies","Name":"Movies","Type":"CollectionFolder","CollectionType":"movies"}),
            json!({"Id":"shows","Name":"Shows","Type":"CollectionFolder","CollectionType":"tvshows"}),
        ]),
        ["Items"] if query("includeItemTypes").as_deref() == Some("Series") => {
            page(vec![item(prefix, "series")])
        }
        ["Items"] if query("includeItemTypes").as_deref() == Some("Movie") => {
            page(vec![item(prefix, "film")])
        }
        ["Items"] if query("includeItemTypes").as_deref() == Some("BoxSet") => {
            page(vec![item(prefix, "collection")])
        }
        ["Items"] if query("parentId").as_deref() == Some("collection") => {
            let offset = query("startIndex")
                .and_then(|index| index.parse().ok())
                .unwrap_or(0);
            let mut sequel = item(prefix, "fallback-film");
            sequel["Name"] = json!("A fixture sequel");
            sequel["ProductionYear"] = json!(2024);
            sequel["PremiereDate"] = json!("2024-10-09T00:00:00Z");
            sequel["Overview"] = json!("The fixture cast returns for a second adventure.");
            sequel["OfficialRating"] = json!("PG");
            if query("fields")
                .is_some_and(|fields| fields.split(',').any(|field| field == "People"))
            {
                sequel["People"] = json!([
                    {"Id":"actor-1","Name":"Fixture actor","Type":"Actor"},
                    {"Id":"director-1","Name":"Fixture director","Type":"Director"}
                ]);
            }
            let mut first = item(prefix, "film");
            first["Name"] = json!("The first fixture film");
            first["ProductionYear"] = json!(2024);
            first["PremiereDate"] = json!("2024-02-08T00:00:00Z");
            first["UserData"]["Played"] = json!(prefix == "west");
            let members = [sequel, item(prefix, "series"), first];
            json!({ "TotalRecordCount": members.len(), "Items": members.into_iter().skip(offset).take(2).collect::<Vec<_>>() })
        }
        ["Items"] if query("parentId").as_deref() == Some("series") => {
            page(vec![item(prefix, "episode-1"), item(prefix, "episode-2")])
        }
        ["Items"] => page(vec![item(prefix, "film"), item(prefix, "series")]),
        ["Shows", "series", "Seasons"] => page(vec![item(prefix, "season-1")]),
        ["Shows", "series", "Episodes"]
            if query("seasonId").as_deref() == Some("season-with-missing") =>
        {
            let offset = query("startIndex")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let limit = query("limit")
                .and_then(|v| v.parse().ok())
                .unwrap_or(usize::MAX);
            let show_missing = query("isMissing").as_deref() != Some("false");
            let ids = (1..=38).filter(|&n| show_missing || n != 2);
            json!({
                "TotalRecordCount": ids.clone().count(),
                "Items": ids.skip(offset).take(limit).map(|n| json!({
                    "Id": format!("season-episode-{n}"),
                    "Name": format!("Episode {n}"),
                    "Type": "Episode",
                    "IndexNumber": n,
                    "IsMissing": n == 2,
                })).collect::<Vec<_>>(),
            })
        }
        ["Shows", "series", "Episodes"] if query("seasonId").is_some_and(|id| id != "season-1") => {
            page(vec![])
        }
        ["Shows", "series", "Episodes"] => {
            page(vec![item(prefix, "episode-1"), item(prefix, "episode-2")])
        }
        ["Shows", "NextUp"] | ["UserItems", "Resume"] => page(vec![item(prefix, "episode-1")]),
        ["Items", "Latest"] => json!([item(prefix, "film")]),
        [
            "Items",
            id @ ("film" | "fallback-film" | "series" | "season-1" | "episode-1" | "episode-2"
            | "collection"),
        ] => item(prefix, id),
        [
            "Videos",
            "episode-1" | "episode-2",
            _,
            "Subtitles",
            "0",
            "0",
            "Stream.srt",
        ] => {
            return req.respond(
                Response::from_string(include_str!("../assets/dock.srt")).with_header(
                    Header::from_bytes("Content-Type", "application/x-subrip").unwrap(),
                ),
            );
        }
        ["MediaSegments", id] => {
            if *id == "film" {
                page(vec![])
            } else {
                page(vec![
                    json!({"Type":"Intro","StartTicks":50000000,"EndTicks":150000000}),
                    json!({"Type":"Outro","StartTicks":1000000000,"EndTicks":1200000000}),
                ])
            }
        }
        ["Items", "fallback-film", "PlaybackInfo"] => match body["EnableTranscoding"].as_bool() {
            Some(true)
                if prefix == "west"
                    && body["EnableDirectPlay"] == false
                    && body["EnableDirectStream"] == false
                    && body["AllowVideoStreamCopy"] == false =>
            {
                let edition = match (
                    body["MediaSourceId"].as_str(),
                    body["AudioStreamIndex"].as_i64(),
                ) {
                    (Some("unsupported-cut"), Some(3)) => "unsupported-cut",
                    (Some("cut"), Some(1)) => "cut",
                    _ => return json_response(req, 400, json!("Unexpected edition or track")),
                };
                let target = &body["DeviceProfile"]["TranscodingProfiles"][0];
                let codec = match (target["VideoCodec"].as_str(), target["Container"].as_str()) {
                    (Some("h264"), Some("ts")) => "h264",
                    (Some("hevc"), Some("ts")) => "hevc",
                    _ => return json_response(req, 400, json!("Unexpected transcode format")),
                };
                json!({"PlaySessionId": "chosen-sdr-session", "MediaSources": [{
                    "Id": edition, "SupportsTranscoding": true,
                    "TranscodingUrl": format!("/Videos/fallback-film/master.m3u8?MediaSourceId={edition}&PlaySessionId=chosen-sdr-session&VideoCodec={codec}&SegmentContainer=ts")
                }]})
            }
            Some(true) if prefix == "east" => {
                json!({"MediaSources": [], "ErrorCode": "NoCompatibleStream"})
            }
            Some(false)
                if body["EnableDirectPlay"] == true && body["EnableDirectStream"] == false =>
            {
                let sources = fallback_sources();
                if query("mediaSourceId").as_deref() == Some("unsupported-cut") {
                    if prefix == "west" {
                        json!({"MediaSources": [], "ErrorCode": "NoCompatibleStream"})
                    } else {
                        json!({"MediaSources": sources})
                    }
                } else {
                    json!({"MediaSources": sources, "PlaySessionId": "direct-session"})
                }
            }
            _ => {
                return json_response(
                    req,
                    400,
                    json!("Unexpected request for the fallback fixture"),
                );
            }
        },
        ["Items", "episode-1", "PlaybackInfo"] if body["EnableTranscoding"] == true => {
            if prefix != "west"
                || body["EnableDirectPlay"] != false
                || body["EnableDirectStream"] != false
                || body["AllowVideoStreamCopy"] != false
                || body["MediaSourceId"] != "ep-cut-1"
                || body["AudioStreamIndex"] != SPANISH_AUDIO
                || body["SubtitleStreamIndex"] != -1
                || body["DeviceProfile"]["TranscodingProfiles"][0]["VideoCodec"] != "h264"
            {
                return json_response(req, 400, json!("Expected the West SDR transcode request"));
            }
            let rate = body["MaxStreamingBitrate"].as_u64().unwrap_or_default();
            if rate
                != body["DeviceProfile"]["MaxStreamingBitrate"]
                    .as_u64()
                    .unwrap_or_default()
                || rate < 500_000
            {
                return json_response(req, 400, json!("Unexpected bitrate limit"));
            }
            let (session, bitrate) = if rate < i32::MAX as u64 {
                (
                    format!("west-sdr-{rate}"),
                    format!("&VideoBitrate={}&AudioBitrate=128000", rate - 128_000),
                )
            } else {
                ("west-sdr-session".to_owned(), String::new())
            };
            json!({"PlaySessionId": session, "MediaSources": [{
                "Id": "ep-cut-1", "SupportsTranscoding": true,
                "TranscodingUrl": format!("/Videos/episode-1/master.m3u8?VideoCodec=h264&MediaSourceId=ep-cut-1&PlaySessionId={session}{bitrate}")
            }]})
        }
        ["Items", id, "PlaybackInfo"] => {
            if body["EnableDirectPlay"] != true
                || body["EnableDirectStream"] != false
                || body["EnableTranscoding"] != false
            {
                return json_response(req, 400, json!("Direct Play required"));
            }
            let source = source(id);
            if *id == "film" {
                let mut source = source;
                source["MediaStreams"][0]["Codec"] = json!("hevc");
                source["MediaStreams"].as_array_mut().unwrap().extend([
                    json!({"Type":"Audio","Index":ENGLISH_AUDIO,"Codec":"aac"}),
                    json!({"Type":"Audio","Index":3,"Codec":"flac"}),
                ]);
                json!({"PlaySessionId":"same-session","MediaSources":[source,{"Id":"other","Container":"mkv","SupportsDirectPlay":true}]})
            } else {
                json!({"PlaySessionId":"same-session","MediaSources":[source]})
            }
        }
        ["UserItems", _, "UserData"]
            if body["PlaybackPositionTicks"].is_u64() && body["Played"].is_boolean() =>
        {
            Value::Null
        }
        ["Sessions", "Playing"] | ["Sessions", "Playing", "Progress" | "Stopped"] => {
            reports.lock().unwrap().push((prefix.into(), route, body));
            Value::Null
        }
        ["Items", _, "Images", _, ..] => {
            let art: &[u8] = if prefix == "east" {
                include_bytes!("../assets/east.jpg")
            } else {
                include_bytes!("../assets/west.jpg")
            };
            return req.respond(
                Response::from_data(art)
                    .with_header(Header::from_bytes("Content-Type", "image/jpeg").unwrap()),
            );
        }
        ["Videos", id, "stream.mkv"] | ["Items", id, "Download"] => {
            let media: &[u8] = if matches!(*id, "film" | "cut" | "other") {
                include_bytes!("../assets/film.mkv")
            } else {
                MEDIA
            };
            let range = header(&req, "Range");
            let mut response = Response::from_data(media);
            if !range.is_empty() {
                let bounds = range
                    .strip_prefix("bytes=")
                    .and_then(|x| x.split_once('-'))
                    .and_then(|(a, b)| {
                        let start = a.parse::<usize>().ok()?;
                        let end = if b.is_empty() {
                            media.len() - 1
                        } else {
                            b.parse::<usize>().ok()?.min(media.len() - 1)
                        };
                        (start <= end).then_some((start, end))
                    });
                let Some((a, b)) = bounds else {
                    return json_response(req, 416, Value::Null);
                };
                response = Response::from_data(&media[a..=b])
                    .with_status_code(StatusCode(206))
                    .with_header(
                        Header::from_bytes(
                            "Content-Range",
                            format!("bytes {a}-{b}/{}", media.len()),
                        )
                        .unwrap(),
                    );
            }
            return req.respond(
                response
                    .with_header(Header::from_bytes("ETag", r#""fixture-v1""#).unwrap())
                    .with_header(Header::from_bytes("Accept-Ranges", "bytes").unwrap())
                    .with_header(Header::from_bytes("Content-Type", "video/x-matroska").unwrap()),
            );
        }
        _ => return json_response(req, 404, Value::Null),
    };
    json_response(req, 200, response)
}
use std::io::Read;
