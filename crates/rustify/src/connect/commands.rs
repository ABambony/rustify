use super::*;
use state::{item, valid_id};

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn from_gid(bytes: &[u8]) -> Option<String> {
    let mut id = u128::from_be_bytes(bytes.try_into().ok()?);
    let mut digits = [0u8; 22];
    for digit in digits.iter_mut().rev() {
        *digit =
            b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ"[(id % 62) as usize];
        id /= 62;
    }
    Some(format!(
        "spotify:track:{}",
        std::str::from_utf8(&digits).ok()?
    ))
}

fn route(uri: &str) -> Option<Route> {
    if uri == LIKED || (uri.starts_with("spotify:user:") && uri.ends_with(":collection")) {
        return Some(Route::item(LIKED));
    }
    let (kind, id) = uri.rsplit_once(':')?;
    (valid_id(id)
        && (item(uri)
            || matches!(
                kind,
                "spotify:album" | "spotify:artist" | "spotify:playlist" | "spotify:show"
            )))
    .then(|| Route::item(uri))
}

#[derive(Default)]
struct Selection {
    context: String,
    uri: String,
    uid: String,
    index: Option<usize>,
    position: u64,
    paused: bool,
    options: Value,
    queue: Vec<String>,
}

impl Selection {
    fn play(c: &Value) -> Self {
        let opts = &c["options"];
        let skip = &opts["skip_to"];
        let index = skip["track_index"].as_u64().map(|n| n as usize);
        let mut uri = text(&skip["track_uri"]);
        let uid = text(&skip["track_uid"]);
        let context = text(&c["context"]["uri"]);
        if uri.is_empty() && route(context).is_none() {
            let tracks = &c["context"]["pages"][0]["tracks"];
            let target = tracks
                .as_array()
                .and_then(|ts| ts.iter().find(|t| !uid.is_empty() && t["uid"] == uid))
                .unwrap_or(&tracks[index.unwrap_or_default()]);
            uri = text(&target["uri"]);
        }
        Self {
            context: context.into(),
            uri: uri.into(),
            uid: uid.into(),
            index,
            position: opts["seek_to"].as_u64().unwrap_or_default(),
            paused: opts["initially_paused"].as_bool().unwrap_or(false),
            options: opts["player_options_override"].clone(),
            ..Default::default()
        }
    }

    fn transfer(c: &Value, now: u64) -> Option<Self> {
        let data = TransferState::parse_from_bytes(&payload(&c["data"])?).ok()?;
        let p = data.playback.as_ref()?;
        let t = &p.current_track;
        let mut uri = t.uri.clone();
        if uri.is_empty() {
            uri = from_gid(&t.gid)?;
        }
        if !item(&uri) {
            return None;
        }
        let paused = match text(&c["options"]["restore_paused"])
            .to_ascii_lowercase()
            .as_str()
        {
            "pause" => true,
            "resume" => false,
            _ => p.is_paused,
        };
        let elapsed = now.saturating_sub(p.timestamp.max(0) as u64);
        let mut position = p.position_as_of_timestamp.max(0) as u64;
        let speed = if p.playback_speed > 0. { p.playback_speed } else { 1. };
        if !p.is_paused
            && elapsed < 300_000
            && !text(&c["options"]["restore_position"]).eq_ignore_ascii_case("last_known")
        {
            position = position.saturating_add((elapsed as f64 * speed) as u64);
        }
        let opts = &data.options;
        Some(Self {
            context: data.current_session.context.uri.clone(),
            uri,
            uid: t.uid.clone(),
            position,
            paused,
            options: json!({"shuffling_context":opts.shuffling_context,
                "repeating_track":opts.repeating_track, "repeating_context":opts.repeating_context}),
            queue: data
                .queue
                .tracks
                .iter()
                .filter(|t| item(&t.uri))
                .map(|t| t.uri.clone())
                .collect(),
            ..Default::default()
        })
    }

    fn cached_transfer(&self,jobs:&Jobs,cluster:Option<&ClusterView>)->Option<(PlayerCommand,Vec<Track>)>{
        let cache=jobs.tracks.lock().ok()?;
        self.cached_transfer_from(&cache,cluster)
    }

    fn cached_transfer_from(&self,cache:&HashMap<String,Track>,cluster:Option<&ClusterView>)->Option<(PlayerCommand,Vec<Track>)>{
        // A cache of the current URI and a window of upcoming tracks is not
        // proof of a complete album/playlist. Only optimize an explicit
        // standalone track/episode; never collapse repeated queue entries.
        if self.context!=self.uri||!item(&self.uri)||self.index.is_some_and(|i|i!=0){return None;}
        if cluster.is_some_and(|c|c.player.context_uri!=self.uri&&!c.player.context_uri.is_empty()){return None;}
        let current=cache.get(&self.uri).filter(|t|t.playable)?.clone();
        let queue=self.queue.iter().map(|uri|cache.get(uri).filter(|t|t.playable).cloned()).collect::<Option<Vec<_>>>()?;
        let position=self.position.min(current.duration_ms.saturating_sub(1));
        Some((PlayerCommand::Transfer{label:current.title.clone(),uri:self.uri.clone(),tracks:vec![current],index:0,position_ms:position,paused:self.paused},queue))
    }

    fn select(&self, page: &Page) -> Option<PlayerCommand> {
        let ep;
        let (label, context, tracks) = if let Page::Episode(e) = page {
            ep = e.as_track();
            (
                ep.title.as_str(),
                ep.uri.as_str(),
                std::slice::from_ref(&ep),
            )
        } else {
            page.playback()?
        };
        let asked = !self.uri.is_empty() || !self.uid.is_empty() || self.index.is_some();
        let uid_index=match page {
            Page::List(p) if !self.uid.is_empty()&&!p.uids.is_empty()=>p.uids.iter().position(|u|u==&self.uid),
            _=>None,
        };
        // An explicit selector must identify the same occurrence, not merely
        // the first copy of its URI in a duplicate-containing context.
        if let (Some(uid),Some(index))=(uid_index,self.index){if uid!=index{return None;}}
        let index=if !asked {
            tracks.iter().position(|t|item(&t.uri)&&t.playable)?
        } else if let Some(i)=uid_index.or(self.index){
            let selected=tracks.get(i)?;
            if !self.uri.is_empty()&&selected.uri!=self.uri{return None;} i
        } else if !self.uri.is_empty(){
            let mut matches=tracks.iter().enumerate().filter(|(_,t)|t.uri==self.uri);
            let (i,_)=matches.next()?;
            if matches.next().is_some(){return None;} i
        }else{return None;};
        let track = tracks.get(index)?;
        if !item(&track.uri) || !track.playable {
            return None;
        }
        Some(PlayerCommand::Transfer {
            label: label.into(),
            uri: context.into(),
            tracks: tracks.to_vec(),
            index,
            position_ms: self.position.min(track.duration_ms.saturating_sub(1)),
            paused: self.paused,
        })
    }

    async fn resolve(&self, jobs: &Jobs) -> Option<PlayerCommand> {
        if let Some(r) = route(&self.context) {
            if let Ok(page) = jobs.fetch(&r).await {
                if let Some(cmd) = self.select(&page) {
                    return Some(cmd);
                }
            }
        }
        // A known context that couldn't be resolved or whose selector
        // contradicted it is not equivalent to playing its first URI alone.
        if route(&self.context).is_some()||!item(&self.uri)||self.index.is_some(){return None;}
        let mut standalone=Self{context:self.uri.clone(),uri:self.uri.clone(),position:self.position,paused:self.paused,..Default::default()};
        standalone.options=self.options.clone();
        standalone.select(&jobs.fetch(&Route::item(&self.uri)).await.ok()?)
    }
}

/// What a command asks for, without telling what is played: for the log.
pub(super) fn shape(c: &Value) -> String {
    let word = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(24).collect::<String>();
    let keys = |v: &Value| v.as_object().map_or(String::new(), |o| o.keys().map(|k| word(k)).collect::<Vec<_>>().join("+"));
    let kind = |v: &Value| word(text(v).split(':').nth(1).unwrap_or("none"));
    let context = &c["context"];
    format!(
        "{} context={} pages={} tracks={} skip={} track={} options={}",
        word(text(&c["endpoint"])),
        kind(&context["uri"]),
        context["pages"].as_array().map_or(0, Vec::len),
        context["pages"][0]["tracks"].as_array().map_or(0, Vec::len),
        keys(&c["options"]["skip_to"]),
        kind(&c["options"]["skip_to"]["track_uri"]),
        keys(&c["options"]),
    )
}

fn options(c: &Value, player: &Player) -> bool {
    let shuffle = c["shuffling_context"].as_bool();
    let context = c["repeating_context"].as_bool();
    let track = c["repeating_track"].as_bool();
    if let Some(on) = shuffle {
        player.set_shuffle(on);
    }
    if track.is_some() || context.is_some() {
        player.set_repeat(if track == Some(true) {
            RepeatMode::Track
        } else if context == Some(true) {
            RepeatMode::Context
        } else {
            RepeatMode::Off
        });
    }
    shuffle.is_some() || context.is_some() || track.is_some()
}

async fn wait_state(player:&Player, ready:impl Fn(&PlayerState)->bool)->bool{
    let started=Instant::now();
    while started.elapsed()<Duration::from_millis(1_500){
        if ready(&player.snapshot()){return true;}
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    ready(&player.snapshot())
}

pub(super) async fn apply(
    c: &Value,
    jobs: &Jobs,
    player: &Player,
    cluster: Option<&ClusterView>,
) -> Option<()> {
    let s = player.snapshot();
    let endpoint = text(&c["endpoint"]);
    if !matches!(endpoint, "play" | "transfer") && !state::controllable(&s) {
        return None;
    }
    match endpoint {
        "transfer" | "play" => {
            let sel = if endpoint == "transfer" {
                Selection::transfer(c, timestamp())?
            } else {
                Selection::play(c)
            };
            let cached=if endpoint=="transfer"{sel.cached_transfer(jobs,cluster)}else{None};
            let (cmd,queued)=if let Some(pair)=cached {pair}else {
                let cmd=sel.resolve(jobs).await?;
                // Resolve gaps in queue metadata before accepting the transfer,
                // then restore every explicit occurrence in its original order.
                let mut records=jobs.tracks.lock().ok()?.clone();
                let missing:Vec<_>=sel.queue.iter().filter(|uri|!records.contains_key(*uri)).cloned().collect::<std::collections::HashSet<_>>().into_iter().collect();
                // The cache avoids redundant reads. Resolve each genuinely
                // missing URI once; stop on the first denial or transport
                // error rather than fan out requests under a rate limit.
                for uri in missing{
                    let track=match jobs.fetch(&Route::item(&uri)).await.ok()?{
                        Page::Track(t)=>t,Page::Episode(e)=>e.as_track(),_=>return None,
                    };
                    if !track.playable{return None;}
                    records.insert(track.uri.clone(),track);
                }
                let queued=sel.queue.iter().map(|uri|records.get(uri).filter(|t|t.playable).cloned()).collect::<Option<Vec<_>>>()?;
                (cmd,queued)
            };
            let (target_uri,target_context,target_index,target_position,paused)=match &cmd{
                PlayerCommand::Transfer{uri,tracks,index,position_ms,paused,..} =>
                    (tracks.get(*index)?.uri.clone(),uri.clone(),*index,*position_ms,*paused),
                _=>return None,
            };
            let planned_queue=queued.iter().map(|t|t.uri.clone()).collect::<Vec<_>>();
            let generation=s.playback_generation;
            options(&sel.options, player);
            player.send(cmd);
            for track in queued.into_iter().filter(Track::is_playable) {player.add_to_queue(track);}
            // Confirm the local command was actually accepted by the player.
            // Loading is acceptance, not a claim that audio already started.
            if !wait_state(player,|p|p.playback_generation!=generation&&p.context_uri==target_context
                &&p.context_index==target_index&&p.now_playing.as_ref().is_some_and(|t|t.uri==target_uri)
                &&p.position_ms.abs_diff(target_position)<=2500&&p.error.is_none()
                &&if paused{p.paused}else{p.audio_loading||p.is_playing()}
                &&p.upcoming.iter().filter(|i|matches!(i.source,rustify_player::UpcomingSource::UserQueue(_)))
                    .map(|i|i.track.uri.as_str()).eq(planned_queue.iter().map(String::as_str))).await{return None;}
        }
        "pause" | "resume" => {
            let paused=endpoint=="pause";
            player.send(PlayerCommand::SetPaused(paused));
            if !wait_state(player,|p|if paused{p.paused}else{p.is_playing()||p.audio_loading}).await{return None;}
        }
        "seek_to" => {
            let ms=c["value"].as_u64().or_else(||c["position"].as_u64())?.min(s.duration_ms);
            player.seek_ms(ms);
            if !wait_state(player,|p|p.playback_generation==s.playback_generation&&p.position_ms.abs_diff(ms)<1600).await{return None;}
        }
        "skip_next" | "skip_to_next_track" => {
            let target = text(&c["track"]["uri"]);
            if target.is_empty()
                && s.now_playing
                    .as_ref()
                    .is_some_and(|t| t.narration.is_some())
            {
                player.play_upcoming(
                    s.upcoming
                        .iter()
                        .position(|u| u.track.narration.is_none())?,
                );
            } else if target.is_empty() {
                player.next();
            } else {
                let i = s.upcoming.iter().position(|n| n.track.uri == target)?;
                player.play_upcoming(i);
            }
        }
        "skip_prev" | "skip_to_prev_track" => player.previous(),
        "set_shuffling_context" => player.set_shuffle(c["value"].as_bool()?),
        "set_repeating_track" | "set_repeating_context" => {
            let mode = if endpoint == "set_repeating_track" {
                RepeatMode::Track
            } else {
                RepeatMode::Context
            };
            if c["value"].as_bool()? {
                player.set_repeat(mode);
            } else if s.repeat == mode {
                player.set_repeat(RepeatMode::Off);
            }
        }
        "set_options" => {
            options(c, player).then_some(())?;
        }
        "add_to_queue" | "play_as_next_in_queue" => {
            let uri = text(&c["track"]["uri"]);
            if !item(uri) {
                return None;
            }
            let t = match jobs.fetch(&Route::item(uri)).await.ok()? {
                Page::Track(t) => t,
                Page::Episode(e) => e.as_track(),
                _ => return None,
            };
            if endpoint == "play_as_next_in_queue" {
                player.play_next(t);
            } else {
                player.add_to_queue(t);
            }
        }
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const URI: &str = "spotify:track:3zOYmiNOuyDL0ClxJcEJ0T";

    #[test]
    fn select_duplicate_by_uid() {
        let track = Track {
            uri: URI.into(),
            playable: true,
            duration_ms: 90000,
            ..Default::default()
        };
        let page = Page::List(PlaylistPage {
            tracks: vec![track.clone(), track],
            uids: vec!["a".into(), "b".into()],
            ..Default::default()
        });
        let sel = Selection::play(
            &json!({"options":{"skip_to":{"track_uri":URI,"track_uid":"b"},"seek_to":4120}}),
        );
        assert!(matches!(
            sel.select(&page),
            Some(PlayerCommand::Transfer {
                index: 1,
                position_ms: 4120,
                paused: false,
                ..
            })
        ));
    }

    #[test]
    fn a_whole_album_starts_with_a_song_that_plays() {
        let track = |playable| Track { uri: URI.into(), playable, duration_ms: 90000, ..Default::default() };
        let page = Page::List(PlaylistPage { tracks: vec![track(false), track(true)], ..Default::default() });
        let album = "spotify:album:3zOYmiNOuyDL0ClxJcEJ0T";
        let index = |c: Value| match Selection::play(&c).select(&page) {
            Some(PlayerCommand::Transfer { index, .. }) => Some(index),
            _ => None,
        };
        assert_eq!(index(json!({"context":{"uri":album}})), Some(1));
        assert_eq!(index(json!({"context":{"uri":album},"options":{"skip_to":{"track_index":0}}})), None, "this one was asked for");
    }

    #[test]
    fn the_log_does_not_tell_what_is_played() {
        let c = json!({"endpoint":"play","context":{"uri":"spotify:album:secret","pages":[{"tracks":[{"uri":URI}]}]},"options":{"skip_to":{"track_uri":URI}}});
        assert_eq!(shape(&c), "play context=album pages=1 tracks=1 skip=track_uri track=track options=skip_to");
        assert_eq!(shape(&json!({})), " context=none pages=0 tracks=0 skip= track=none options=");
    }

    #[test]
    fn restore_position_and_pause() {
        let mut data = TransferState::new();
        let p = data.playback.mut_or_insert_default();
        p.current_track.mut_or_insert_default().uri = URI.into();
        p.position_as_of_timestamp = 345;
        p.timestamp = 11000;
        let mut c = json!({"data":STANDARD.encode(data.write_to_bytes().unwrap()),"options":{"restore_paused":"pause"}});
        let sel = Selection::transfer(&c, 12000).unwrap();
        assert!(sel.paused);
        assert_eq!(sel.position, 1345);
        c["options"]["restore_position"] = json!("last_known");
        assert_eq!(Selection::transfer(&c, 12000).unwrap().position, 345);
    }


    const FAKE_A: &str = "spotify:track:0000000000000000000001";
    const FAKE_B: &str = "spotify:track:0000000000000000000002";
    const FAKE_EP: &str = "spotify:episode:0000000000000000000003";
    const FAKE_CONTEXT: &str = "spotify:playlist:0000000000000000000004";

    fn trace_track(uri: &str) -> Track {
        Track {
            uri: uri.into(), title: "Synthetic metadata".into(), playable: true,
            duration_ms: 120_000, ..Default::default()
        }
    }

    #[test]
    fn inbound_explicit_duplicate_preserves_occurrence_and_seek() {
        let page = Page::List(PlaylistPage {
            uri: FAKE_CONTEXT.into(), total_tracks: 3,
            tracks: vec![trace_track(FAKE_A), trace_track(FAKE_B), trace_track(FAKE_A)],
            uids: vec!["occurrence-a".into(), "occurrence-b".into(), "occurrence-a-again".into()],
            ..Default::default()
        });
        let pending = Selection::play(&json!({
            "context":{"uri":FAKE_CONTEXT},
            "options":{"skip_to":{"track_uri":FAKE_A,"track_uid":"occurrence-a-again","track_index":2},
                       "seek_to":81_000,"initially_paused":true}
        }));
        let cmd = pending.select(&page).expect("exact synthetic occurrence");
        match cmd {
            PlayerCommand::Transfer { uri, tracks, index, position_ms, paused, .. } => {
                assert_eq!(uri, FAKE_CONTEXT);
                assert_eq!(index, 2);
                assert_eq!(tracks.iter().map(|t|t.uri.as_str()).collect::<Vec<_>>(), vec![FAKE_A, FAKE_B, FAKE_A]);
                assert_eq!(position_ms, 81_000);
                assert!(paused);
            }
            _ => panic!("expected transfer"),
        }
    }

    #[test]
    fn inbound_explicit_duplicate_requires_matching_occurrence_not_first_uri() {
        let page = Page::List(PlaylistPage {
            uri: FAKE_CONTEXT.into(), total_tracks: 3,
            tracks: vec![trace_track(FAKE_A), trace_track(FAKE_B), trace_track(FAKE_A)],
            uids: vec!["occurrence-a".into(), "occurrence-b".into(), "occurrence-a-again".into()],
            ..Default::default()
        });
        let sel = Selection::play(&json!({"context":{"uri":FAKE_CONTEXT},
            "options":{"skip_to":{"track_uri":FAKE_A,"track_uid":"unknown","track_index":1}}}));
        assert!(sel.select(&page).is_none(), "a mismatched explicit index and unknown UID cannot select either duplicate by guess");
        let known = Selection::play(&json!({"context":{"uri":FAKE_CONTEXT},
            "options":{"skip_to":{"track_uri":FAKE_A,"track_uid":"occurrence-b"}}}));
        assert!(known.select(&page).is_none(), "a known but mismatched UID must not silently pick the wrong item");
    }

    #[test]
    fn inbound_transfer_preserves_repeated_queue_occurrences_episodes_and_paused_position() {
        let mut data = TransferState::new();
        let p = data.playback.mut_or_insert_default();
        p.current_track.mut_or_insert_default().uri = FAKE_A.into();
        p.current_track.mut_or_insert_default().uid = "occurrence-a".into();
        p.timestamp = 1_000;
        p.position_as_of_timestamp = 34_567;
        p.is_paused = true;
        data.current_session.mut_or_insert_default().context.mut_or_insert_default().uri = FAKE_CONTEXT.into();
        let queue = data.queue.mut_or_insert_default();
        // The queue has three legitimate items; the first and last are intentionally
        // repeated occurrences. A non-shareable local path is deliberately rejected.
        queue.tracks = [FAKE_B, FAKE_EP, FAKE_B, "spotify:local:fixture:file"].iter()
            .map(|u| ContextTrack { uri: (*u).into(), ..Default::default() }).collect();
        let input = json!({"data": STANDARD.encode(data.write_to_bytes().unwrap()),
            "options":{"restore_paused":"resume"}});
        let transfer = Selection::transfer(&input, 10_000).expect("synthetic transfer descriptor");
        assert_eq!(transfer.context, FAKE_CONTEXT);
        assert_eq!(transfer.uid, "occurrence-a");
        assert_eq!(transfer.position, 34_567, "paused source clock must not drift before resuming");
        assert!(!transfer.paused);
        assert_eq!(transfer.queue, vec![FAKE_B, FAKE_EP, FAKE_B]);
    }

    #[test]
    fn cached_receiver_only_acknowledges_complete_standalone_with_exact_duplicate_queue() {
        let mut cache: HashMap<String,Track> = [FAKE_A, FAKE_B, FAKE_EP]
            .into_iter().map(|u|(u.to_owned(),trace_track(u))).collect();
        let sel=Selection {
            context:FAKE_A.into(),uri:FAKE_A.into(),position:99_000,paused:true,
            queue:vec![FAKE_B.into(),FAKE_EP.into(),FAKE_B.into()],..Default::default()
        };
        let (command,queue)=sel.cached_transfer_from(&cache,None).expect("entire standalone synthetic queue is cached");
        match command {
            PlayerCommand::Transfer{tracks,index,position_ms,paused,..}=>{
                assert_eq!(tracks.len(),1,"user queue must not also appear inside the context");
                assert_eq!(tracks[0].uri,FAKE_A);
                assert_eq!(index,0);
                assert_eq!(position_ms,99_000);
                assert!(paused);
            }
            _=>panic!("expected transfer"),
        }
        assert_eq!(queue.iter().map(|t|t.uri.as_str()).collect::<Vec<_>>(),vec![FAKE_B,FAKE_EP,FAKE_B],
                   "cached repeated entries and episodes must remain separate, in order");
        cache.remove(FAKE_EP);
        assert!(sel.cached_transfer_from(&cache,None).is_none(),"partial cached queue is not a complete successful transfer");

        let playlist=Selection {context:FAKE_CONTEXT.into(),uri:FAKE_A.into(),..Default::default()};
        assert!(playlist.cached_transfer_from(&cache,None).is_none(),"cached current item isn't proof of a complete context");
        let stale_cluster=ClusterView {player:RemotePlayerView{context_uri:FAKE_CONTEXT.into(),..Default::default()},..Default::default()};
        assert!(sel.cached_transfer_from(&cache,Some(&stale_cluster)).is_none());
    }

    #[test]
    fn reject_local_and_malformed_targets() {
        for uri in [
            "spotify:local:Artist:Album:title",
            "https://example.com",
            "spotify:playlist:../../secret",
        ] {
            assert!(route(uri).is_none());
            assert!(!item(uri));
        }
        assert!(Selection::transfer(&json!({"data":"bad!"}), 1).is_none());
        assert_eq!(
            from_gid(&1u128.to_be_bytes()).unwrap(),
            "spotify:track:0000000000000000000001"
        );
    }
}
