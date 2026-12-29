//! The demo's pretend Discord API: the requests the newer screens make
//! (message changes, polls, threads…), answered from memory, with the events
//! the gateway would send. What it doesn't know needs a real account.

use discord::model::Id;
use reqwest::Method;
use serde_json::{json, Value};
use std::collections::HashMap;

/// What Discord answers, and what its gateway then says.
pub struct Reply {
    pub result: Result<Value, String>,
    pub events: Vec<(&'static str, Value)>,
}

/// The demo's soundboard: id, name, emoji, and the tone it plays (Hz).
const SOUNDS: [(u64, &str, &str, f32); 3] = [(1, "quack", "\u{1F986}", 330.0), (2, "airhorn", "\u{1F4E3}", 440.0), (3, "ba dum tss", "\u{1F941}", 180.0)];

/// The file of one of the demo's sounds: 400 ms of its tone, as WAV.
pub fn sound_file(url: &str) -> Option<Vec<u8>> {
    let id = url.strip_prefix("https://cdn.discordapp.com/soundboard-sounds/")?;
    let hz = SOUNDS.iter().find(|s| s.0.to_string() == id)?.3;
    let data: Vec<u8> = (0..9_600).flat_map(|n| (((n as f32 / 24_000.0 * hz * std::f32::consts::TAU).sin() * 8_000.0) as i16).to_le_bytes()).collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(24_000u32.to_le_bytes());
    wav.extend(48_000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    Some(wav)
}

fn ok(result: Value, events: Vec<(&'static str, Value)>) -> Option<Reply> {
    Some(Reply { result: Ok(result), events })
}

/// Everything the pretend server keeps, by what it is and its id.
#[derive(Default)]
pub struct World {
    threads: HashMap<String, Value>,
    /// Votes for each poll's answers: message → answer → who.
    votes: HashMap<String, HashMap<u64, Vec<u64>>>,
    /// Scheduled events, and who's interested in each.
    events: Vec<Value>,
    interested: HashMap<String, Vec<u64>>,
    /// Open stages, by channel; and everyone's voice state in them.
    stages: HashMap<String, Value>,
    seats: HashMap<String, Value>,
    /// You in the server joined from Discovery, and your answers there.
    member: Value,
    answers: Value,
}

/// The server Discovery can join you to (the others only fill the page).
const CLUB: u64 = 60;
/// Everyone there can read, write, react and talk.
const EVERYONE: u64 = 1 << 6 | 1 << 10 | 1 << 11 | 1 << 14 | 1 << 15 | 1 << 16 | 1 << 20 | 1 << 21;

/// Discoverable servers: (id, name, about, category, members, online, features).
const LISTED: [(u64, &str, &str, u64, u64, u64, &[&str]); 7] = [
    (CLUB, "Crab Fan Club", "Everything about crabs, and a language named after rust. Beginners welcome.", 3, 48_213, 9_120, &["VERIFIED"]),
    (10, "Rust Lounge", "The one you're in already.", 3, 1_204, 310, &["PARTNERED"]),
    (70, "Night Owls", "Quiet voice rooms for people who study late.", 5, 88_002, 21_377, &[]),
    (71, "Pixel Forge", "Draw small. Critique kindly.", 4, 12_940, 2_004, &["PARTNERED"]),
    (72, "Sunset Radio", "Lo-fi, city pop and requests every evening.", 2, 230_551, 40_118, &["VERIFIED"]),
    (73, "Tabletop Tavern", "", 1, 9_410, 871, &[]),
    (74, "Speedrun Central", "Faster than yesterday. Leaderboards, tech talk and marathons on weekends, with commentary.", 1, 61_377, 12_550, &[]),
];

/// A request's surroundings: a message it names, someone's account, new ids.
pub struct Around<'a> {
    pub me: u64,
    /// Who voted for each answer of a poll nobody has touched yet.
    pub votes: &'a [&'a [u64]],
    pub message: &'a dyn Fn(&str) -> Option<Value>,
    /// A channel's newest messages.
    pub history: &'a dyn Fn(u64) -> Vec<Value>,
    pub user: &'a dyn Fn(u64) -> Value,
    pub guild_of: &'a dyn Fn(u64) -> Option<u64>,
    pub new_id: &'a dyn Fn() -> u64,
}

impl World {
    /// The world as a server's READY describes it.
    pub fn new(guild: &Value, interested: &[(&str, &[u64])]) -> Self {
        let list = |key: &str| guild[key].as_array().cloned().unwrap_or_default();
        let by = |key: &str, id: &str| list(key).into_iter().filter_map(|v| Some((v[id].as_str()?.to_string(), v))).collect();
        World {
            events: list("guild_scheduled_events"),
            interested: interested.iter().map(|(e, who)| (e.to_string(), who.to_vec())).collect(),
            stages: by("stage_instances", "channel_id"),
            seats: by("voice_states", "user_id"),
            ..Default::default()
        }
    }

    pub fn answer(&mut self, method: &Method, path: &str, body: &Value, at: &Around) -> Option<Reply> {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        let verb = method.as_str();
        match (verb, parts.as_slice()) {
            ("GET", ["channels", c, "messages"]) => ok(json!((at.history)(c.parse().unwrap_or(0))), vec![]),
            ("POST", ["read-states", "ack-bulk"]) => ok(Value::Null, vec![]),
            ("GET", ["soundboard-default-sounds"]) => {
                let sound = |(id, name, emoji, _): &(u64, &str, &str, f32)| json!({ "sound_id": id.to_string(), "name": name, "emoji_name": emoji, "volume": 1.0, "available": true });
                ok(SOUNDS.iter().map(sound).collect(), vec![])
            }
            ("POST", ["channels", _, "send-soundboard-sound"]) => ok(Value::Null, vec![]),
            ("POST", ["channels", c, "messages", m, "crosspost"]) => self.flag(c, m, 1, at),
            ("PATCH", ["channels", c, "messages", m]) if body["flags"].is_u64() => {
                let update = json!({ "id": m, "channel_id": c, "flags": body["flags"], "embeds": [] });
                ok(update.clone(), vec![("MESSAGE_UPDATE", update)])
            }
            ("DELETE", ["channels", c, "messages", m, "reactions"]) => ok(Value::Null, vec![("MESSAGE_REACTION_REMOVE_ALL", json!({ "channel_id": c, "message_id": m }))]),
            ("PUT", ["channels", c, "polls", m, "answers", "@me"]) => {
                let chosen: Vec<u64> = body["answer_ids"].as_array().into_iter().flatten().filter_map(|a| a.as_u64().or_else(|| a.as_str()?.parse().ok())).collect();
                let mut events = Vec::new();
                let event = |answer: u64| json!({ "channel_id": c, "message_id": m, "user_id": at.me.to_string(), "answer_id": answer });
                let votes = self.votes(m, at);
                for (answer, who) in votes.iter_mut().filter(|(_, who)| who.contains(&at.me)) {
                    who.retain(|u| *u != at.me);
                    events.push(("MESSAGE_POLL_VOTE_REMOVE", event(*answer)));
                }
                for answer in chosen {
                    votes.entry(answer).or_default().push(at.me);
                    events.push(("MESSAGE_POLL_VOTE_ADD", event(answer)));
                }
                ok(Value::Null, events)
            }
            ("GET", ["channels", _, "polls", m, "answers", a]) => {
                let who = self.votes(m, at).get(&a.parse().ok()?).cloned().unwrap_or_default();
                ok(json!({ "users": who.into_iter().map(at.user).collect::<Vec<_>>() }), vec![])
            }
            ("POST", ["channels", c, "polls", m, "expire"]) => {
                let mut poll = (at.message)(m)?["poll"].clone();
                let votes = self.votes(m, at).clone();
                poll["results"] = json!({ "is_finalized": true, "answer_counts": votes.iter().map(|(a, who)| json!({ "id": a, "count": who.len(), "me_voted": who.contains(&at.me) })).collect::<Vec<_>>() });
                let update = json!({ "id": m, "channel_id": c, "poll": poll });
                ok(update.clone(), vec![("MESSAGE_UPDATE", update)])
            }
            ("POST", ["channels", c, "messages", m, "threads"]) => {
                let (reply, flagged) = (self.start_thread(m.parse().ok()?, c, body, at), self.flag(c, m, 1 << 5, at));
                let mut events = reply.1;
                events.extend(flagged.map(|f| f.events).unwrap_or_default());
                ok(reply.0, events)
            }
            ("POST", ["channels", c, "threads"]) if body["message"].is_null() => {
                let (thread, events) = self.start_thread((at.new_id)(), c, body, at);
                ok(thread, events)
            }
            ("GET", ["channels", c, "threads", "search"]) => {
                let closed: Vec<&Value> = self.threads.values().filter(|t| t["parent_id"] == *c && t["thread_metadata"]["archived"] == true).collect();
                ok(json!({ "threads": closed, "has_more": false }), vec![])
            }
            ("PATCH", ["channels", t]) if self.threads.contains_key(*t) => {
                let thread = self.threads.get_mut(*t)?;
                for (key, value) in body.as_object()? {
                    match key.as_str() {
                        "archived" | "locked" | "auto_archive_duration" => thread["thread_metadata"][key] = value.clone(),
                        _ => thread[key] = value.clone(),
                    }
                }
                ok(thread.clone(), vec![("THREAD_UPDATE", thread.clone())])
            }
            ("PUT" | "DELETE", ["channels", t, "thread-members", "@me"]) => {
                let joined = verb == "PUT";
                let me = at.me.to_string();
                let event = json!({ "id": t, "added_members": if joined { json!([{ "user_id": me }]) } else { json!([]) }, "removed_member_ids": if joined { json!([]) } else { json!([me]) } });
                ok(Value::Null, vec![("THREAD_MEMBERS_UPDATE", event)])
            }
            ("PATCH", ["channels", t, "thread-members", "@me", "settings"]) => {
                let member = self.threads.get_mut(*t).map(|thread| &mut thread["member"])?;
                for (key, value) in body.as_object()? {
                    member[key] = value.clone();
                }
                let mut event = member.clone();
                event["id"] = json!(t);
                ok(event.clone(), vec![("THREAD_MEMBER_UPDATE", event)])
            }
            ("POST", ["channels", c, "followers"]) => ok(json!({ "channel_id": c, "webhook_id": (at.new_id)().to_string() }), vec![]),
            ("GET", ["guilds", g, "scheduled-events"]) => {
                let list: Vec<Value> = self.events.iter().filter(|e| e["guild_id"] == *g).map(|e| self.with_count(e)).collect();
                ok(json!(list), vec![])
            }
            ("GET", ["users", "@me", "scheduled-events"]) => {
                let mine = self.interested.iter().filter(|(_, who)| who.contains(&at.me));
                ok(mine.map(|(e, _)| json!({ "guild_scheduled_event_id": e, "user_id": at.me.to_string(), "response": 1 })).collect(), vec![])
            }
            ("GET", ["guilds", _, "scheduled-events", e, "users"]) => {
                let who = self.interested.get(*e).cloned().unwrap_or_default();
                ok(who.into_iter().map(|u| json!({ "guild_scheduled_event_id": e, "user": (at.user)(u) })).collect(), vec![])
            }
            ("PUT" | "DELETE", ["guilds", g, "scheduled-events", e, "users", "@me"]) => {
                let who = self.interested.entry(e.to_string()).or_default();
                who.retain(|u| *u != at.me);
                let mut name = "GUILD_SCHEDULED_EVENT_USER_REMOVE";
                if verb == "PUT" {
                    who.push(at.me);
                    name = "GUILD_SCHEDULED_EVENT_USER_ADD";
                }
                ok(Value::Null, vec![(name, json!({ "guild_id": g, "guild_scheduled_event_id": e, "user_id": at.me.to_string() }))])
            }
            ("POST", ["guilds", g, "scheduled-events"]) => {
                let id = (at.new_id)().to_string();
                let mut event = body.clone();
                (event["id"], event["guild_id"], event["status"]) = (json!(id), json!(g), json!(1));
                (event["creator_id"], event["creator"]) = (json!(at.me.to_string()), (at.user)(at.me));
                self.interested.insert(id, vec![at.me]);
                self.events.push(event.clone());
                ok(self.with_count(&event), vec![("GUILD_SCHEDULED_EVENT_CREATE", event)])
            }
            ("PATCH", ["guilds", _, "scheduled-events", e]) => {
                let event = self.events.iter_mut().find(|x| x["id"] == *e)?;
                for (key, value) in body.as_object()? {
                    event[key] = value.clone();
                }
                let event = event.clone();
                self.events.retain(|x| matches!(x["status"].as_u64(), Some(1 | 2)));
                ok(self.with_count(&event), vec![("GUILD_SCHEDULED_EVENT_UPDATE", event)])
            }
            ("POST", ["stage-instances"]) => {
                let channel = body["channel_id"].as_str()?;
                let mut stage = json!({ "id": (at.new_id)().to_string(), "channel_id": channel, "topic": body["topic"], "privacy_level": 2 });
                stage["guild_id"] = json!((at.guild_of)(channel.parse().ok()?)?.to_string());
                self.stages.insert(channel.to_string(), stage.clone());
                ok(stage.clone(), vec![("STAGE_INSTANCE_CREATE", stage)])
            }
            ("PATCH", ["stage-instances", c]) => {
                let stage = self.stages.get_mut(*c)?;
                stage["topic"] = body["topic"].clone();
                ok(stage.clone(), vec![("STAGE_INSTANCE_UPDATE", stage.clone())])
            }
            ("DELETE", ["stage-instances", c]) => {
                let stage = self.stages.remove(*c)?;
                ok(Value::Null, vec![("STAGE_INSTANCE_DELETE", stage)])
            }
            ("PATCH", ["guilds", g, "voice-states", who]) => {
                let user = if *who == "@me" { at.me.to_string() } else { who.to_string() };
                let seat = self.seats.entry(user.clone()).or_insert_with(|| json!({ "user_id": user, "guild_id": g }));
                for (key, value) in body.as_object()? {
                    seat[key] = value.clone();
                }
                // On stage, there's no hand to raise any more.
                if body["suppress"] == false {
                    seat["request_to_speak_timestamp"] = Value::Null;
                }
                ok(Value::Null, vec![("VOICE_STATE_UPDATE", seat.clone())])
            }
            _ => self.community(verb, path, parts.as_slice(), query, body, at),
        }
    }

    /// Server Discovery, and what a server asks of its new members.
    fn community(&mut self, verb: &str, path: &str, parts: &[&str], query: &str, body: &Value, at: &Around) -> Option<Reply> {
        let club = CLUB.to_string();
        let club = club.as_str();
        match (verb, parts) {
            ("GET", ["discovery", "categories"]) => {
                let names = [(1, "Gaming"), (2, "Music"), (3, "Science & Tech"), (4, "Entertainment"), (5, "Education")];
                ok(names.iter().map(|(id, name)| json!({ "id": id, "name": name, "is_primary": true })).collect(), vec![])
            }
            ("GET", ["discoverable-guilds"] | ["discoverable-guilds", "search"]) => {
                let query: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
                let words = query.get("query").map(|q| q.to_lowercase()).unwrap_or_default();
                let category = query.get("categories").or_else(|| query.get("category_id")).and_then(|c| c.parse().ok());
                let found = LISTED.iter().filter(|(_, name, about, cat, ..)| category.is_none_or(|c: u64| c == *cat) && format!("{name} {about}").to_lowercase().contains(&words));
                let guilds: Vec<Value> = found
                    .map(|(id, name, about, _, members, online, features)| json!({ "id": id.to_string(), "name": name, "description": about, "approximate_member_count": members, "approximate_presence_count": online, "features": features }))
                    .collect();
                ok(json!({ "total": guilds.len(), "guilds": guilds }), vec![])
            }
            ("PUT", ["guilds", g, "members", "@me"]) if *g == club => {
                self.member = json!({ "guild_id": club, "user": (at.user)(at.me), "roles": [], "pending": true, "flags": 0 });
                let channel = |id: u64, kind: u8, name: &str, parent: Option<u64>, place: u32| json!({ "id": id.to_string(), "type": kind, "name": name, "position": place, "parent_id": parent.map(|p| p.to_string()) });
                let guild = json!({
                    "id": club, "name": "Crab Fan Club", "owner_id": "1001", "joined_at": chrono::Utc::now().to_rfc3339(), "members": [self.member],
                    "features": ["COMMUNITY", "GUILD_ONBOARDING", "GUILD_SERVER_GUIDE", "DISCOVERABLE"],
                    "roles": [{ "id": club, "name": "@everyone", "permissions": EVERYONE.to_string() }, { "id": "69", "name": "Rustacean", "color": 0xe86a17, "position": 1, "permissions": "0" }],
                    "channels": [
                        channel(65, 4, "Start here", None, 0), channel(61, 0, "welcome", Some(65), 0),
                        channel(66, 4, "Talk", None, 1), channel(62, 0, "general", Some(66), 0), channel(63, 0, "rust-help", Some(66), 1),
                        channel(64, 0, "crab-pictures", Some(66), 2), channel(67, 2, "Tide pool", Some(66), 3),
                    ],
                });
                ok(guild.clone(), vec![("GUILD_CREATE", guild)])
            }
            ("PUT", ["guilds", _, "members", "@me"]) => Some(Reply { result: Err("The demo can only join Crab Fan Club.".into()), events: vec![] }),
            ("GET", ["guilds", g, "onboarding"]) if *g == club => {
                let option = |id: u64, title: &str, about: &str, emoji: &str| json!({ "id": id.to_string(), "title": title, "description": about, "emoji": { "id": null, "name": emoji, "animated": false } });
                let prompt = |id: u64, title: &str, single: bool, joining: bool, options: Value| json!({ "id": id.to_string(), "title": title, "single_select": single, "required": joining, "in_onboarding": joining, "options": options });
                let prompts = [
                    prompt(601, "What brings you here?", false, true, json!([option(611, "The language", "Help, projects, news", "🦀"), option(612, "The animals", "Pictures and facts", "🏖️"), option(613, "Just looking", "", "👀")])),
                    prompt(602, "How long have you been writing Rust?", true, false, json!([option(621, "Never", "", "🌱"), option(622, "A while", "", "🌳")])),
                ];
                ok(json!({ "guild_id": club, "enabled": true, "prompts": prompts, "default_channel_ids": ["62"], "responses": self.answers }), vec![])
            }
            ("POST" | "PUT", ["guilds", g, "onboarding-responses"]) if *g == club => {
                self.answers = body["onboarding_responses"].clone();
                self.member["flags"] = json!(1 << 1);
                self.member["roles"] = if self.answers.as_array().is_some_and(|a| a.iter().any(|o| o == "611")) { json!(["69"]) } else { json!([]) };
                ok(json!({ "guild_id": club }), vec![("GUILD_MEMBER_UPDATE", self.member.clone())])
            }
            ("GET", ["guilds", g, "member-verification"]) if *g == club => {
                let terms = json!({ "field_type": "TERMS", "label": "Read and agree to the server rules", "required": true, "values": ["Be kind.", "Crabs are friends, not food.", "Keep code in code blocks, so that others can read it and copy it."] });
                ok(json!({ "version": "2026-01-01T00:00:00+00:00", "description": "A home for crabs and the people who like them.", "form_fields": [terms] }), vec![])
            }
            ("PUT", ["guilds", g, "requests", "@me"]) if *g == club => {
                if body["form_fields"][0]["response"] != true {
                    return Some(Reply { result: Err(format!("{path}: the rules weren't agreed to")), events: vec![] });
                }
                self.member["pending"] = json!(false);
                ok(json!({ "guild_id": club, "application_status": "APPROVED" }), vec![("GUILD_MEMBER_UPDATE", self.member.clone())])
            }
            ("GET", ["guilds", g, "new-member-welcome"]) if *g == club => ok(
                json!({
                    "guild_id": club, "enabled": true, "welcome_message": { "author_ids": ["1001"], "message": "Hello [@username], mind the claws!" },
                    "new_member_actions": [
                        { "channel_id": "62", "action_type": 1, "title": "Say hello", "description": "Tell us your favourite crab", "emoji": { "id": null, "name": "👋" } },
                        { "channel_id": "64", "action_type": 0, "title": "See the pictures", "description": "", "emoji": { "id": null, "name": "🦀" } },
                    ],
                    "resource_channels": [{ "channel_id": "61", "title": "Rules and links", "description": "Where everything is" }],
                }),
                vec![],
            ),
            ("POST", ["guilds", _, "new-member-action", _]) => ok(Value::Null, vec![]),
            _ => None,
        }
    }

    /// An event with how many are interested, as the API lists it.
    fn with_count(&self, event: &Value) -> Value {
        let mut event = event.clone();
        event["user_count"] = json!(event["id"].as_str().and_then(|id| self.interested.get(id)).map_or(0, Vec::len));
        event
    }

    /// A thread is gone (its channel menu's "Delete Thread").
    pub fn delete_channel(&mut self, id: Id) {
        self.threads.remove(&id.to_string());
    }

    fn votes(&mut self, msg: &str, at: &Around) -> &mut HashMap<u64, Vec<u64>> {
        self.votes.entry(msg.to_string()).or_insert_with(|| (1..).zip(at.votes.iter().map(|who| who.to_vec())).collect())
    }

    /// Set a flag on a message.
    fn flag(&self, channel: &str, msg: &str, flag: u64, at: &Around) -> Option<Reply> {
        let flags = (at.message)(msg).and_then(|m| m["flags"].as_u64()).unwrap_or(0) | flag;
        let update = json!({ "id": msg, "channel_id": channel, "flags": flags });
        ok(update.clone(), vec![("MESSAGE_UPDATE", update)])
    }

    fn start_thread(&mut self, id: u64, channel: &str, body: &Value, at: &Around) -> (Value, Vec<(&'static str, Value)>) {
        let thread = json!({
            "id": id.to_string(), "parent_id": channel, "type": body["type"].as_u64().unwrap_or(11), "name": body["name"],
            "guild_id": channel.parse().ok().and_then(at.guild_of).map(|g| g.to_string()),
            "owner_id": at.me.to_string(), "message_count": 0, "member_count": 1,
            "thread_metadata": { "archived": false, "locked": false, "auto_archive_duration": body["auto_archive_duration"] },
            "member": { "flags": 1, "muted": false },
        });
        self.threads.insert(id.to_string(), thread.clone());
        (thread.clone(), vec![("THREAD_CREATE", thread)])
    }
}
