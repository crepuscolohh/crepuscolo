//! In-memory client state: guilds, channels, bounded message caches,
//! permissions and typing indicators.

use discord::model::{
    channel_kind, message_flags, permissions, Activity, Channel, DisplayNameStyle, Guild, Id, Message, Presence, Reaction, ReactionEmoji,
    Relationship, Role, User,
};
use discord::settings_proto::{CustomStatus, Folder};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub const MAX_MESSAGES_PER_CHANNEL: usize = 300;

/// The first possible message id of today (local midnight): messages from
/// today are never trimmed from memory, and opening a channel loads back
/// at least to here.
pub fn today_start_id() -> Id {
    use chrono::TimeZone;
    let today = chrono::Local::now().date_naive();
    let midnight = today.and_hms_opt(0, 0, 0).and_then(|t| chrono::Local.from_local_datetime(&t).earliest());
    Id::from_timestamp_ms(midnight.map_or(0, |m| m.timestamp_millis().max(0) as u64))
}
/// Channels whose messages stay in memory at once (least recently viewed
/// go first; their newest page is still on disk, see `cache`).
pub const MAX_LOADED_CHANNELS: usize = 40;
const TYPING_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct ChannelMessages {
    /// Sorted oldest → newest.
    pub list: Vec<Message>,
    pub loaded: bool,
    pub loading: bool,
    pub has_more: bool,
    /// Loaded before a reconnect; refetch the latest page when viewed.
    pub stale: bool,
    /// Showing the page cached on disk until the fresh one arrives.
    pub from_cache: bool,
    /// What came in while the page was on its way (it may not have them yet).
    arrived: Vec<Id>,
    pub error: Option<String>,
    /// Last time the channel was opened (or prefetched).
    pub viewed: Option<Instant>,
}

pub struct GuildState {
    pub guild: Guild,
    pub channels: Vec<Id>,
}

pub enum ChannelRow {
    Category { id: Id, name: String },
    Channel { id: Id, name: String, kind: u8, parent: Option<Id> },
    /// A thread you've joined, under its channel. `category`: the channel's
    /// category (rows fold away with it); `last`: the channel's last thread.
    Thread { id: Id, name: String, category: Option<Id>, last: bool },
}

/// What the card of a thread shows.
pub struct ThreadCard<'a> {
    pub id: Id,
    pub name: String,
    pub messages: Option<u32>,
    /// Its latest message, when that's here, and when it was sent (ms).
    pub last: Option<&'a Message>,
    pub active: u64,
}

pub struct Typist {
    pub user: Id,
    pub name: String,
    pub since: Instant,
}

/// One row of a server's member list (Discord's lazy member list).
#[derive(Clone, Debug)]
pub enum ListItem {
    /// A role group ("online"/"offline" or a role id) and how many are in it.
    Group { id: String, count: u32 },
    Member {
        user: User,
        nick: Option<String>,
        roles: Vec<Id>,
        styles: Option<DisplayNameStyle>,
        presence: Presence,
        /// When they started boosting the server (ISO 8601), if they do.
        boosting_since: Option<String>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct MemberList {
    pub items: Vec<Option<ListItem>>,
    pub member_count: u32,
    pub online_count: u32,
    /// Group sizes ("online", "offline", role ids). Discord sends these in
    /// the update's `groups`; the group rows themselves don't carry them.
    pub group_counts: HashMap<String, u32>,
}

/// What RustCord knows of someone's membership in a server (for name colours,
/// nicknames and role icons in chat).
#[derive(Clone, Debug, Default)]
pub struct MemberInfo {
    pub nick: Option<String>,
    pub roles: Vec<Id>,
    /// The display name style they set for this server.
    pub styles: Option<DisplayNameStyle>,
    /// They haven't agreed to the server's rules yet: they can only read.
    pub pending: bool,
    /// Discord's member flags (its questions answered…).
    pub flags: u64,
}

/// A member object's own display name style (`display_name_styles`).
fn member_styles(member: &Value) -> Option<DisplayNameStyle> {
    DisplayNameStyle::deserialize(&member["display_name_styles"]).ok()
}

fn parse_list_item(v: &Value) -> Option<ListItem> {
    if let Some(g) = v.get("group") {
        return Some(ListItem::Group {
            id: g["id"].as_str().map(String::from).or_else(|| Id::from_value(&g["id"]).map(|i| i.to_string()))?,
            count: g["count"].as_u64().unwrap_or(0) as u32,
        });
    }
    let m = v.get("member")?;
    let user = User::deserialize(&m["user"]).ok()?;
    let presence = m.get("presence").and_then(parse_presence).map(|(_, p)| p).unwrap_or_default();
    Some(ListItem::Member {
        user,
        nick: m["nick"].as_str().map(String::from),
        roles: ids(&m["roles"]),
        styles: member_styles(m),
        presence,
        boosting_since: m["premium_since"].as_str().map(String::from),
    })
}

/// Discord's member list id for a channel: "everyone" when @everyone can see
/// it, else a murmur3 hash of the view-channel overwrites. Ported from Serein
/// (crates/model/src/permissions.rs, MIT OR Apache-2.0), which follows
/// discord.py-self.
pub fn member_list_id(everyone: u64, overwrites: &[discord::model::PermissionOverwrite]) -> String {
    let view = permissions::VIEW_CHANNEL;
    if everyone & view != 0 && !overwrites.iter().any(|o| o.deny_bits() & view != 0) {
        return "everyone".into();
    }
    let mut entries: Vec<String> = overwrites
        .iter()
        .filter_map(|o| {
            if o.allow_bits() & view != 0 {
                Some(format!("allow:{}", o.id))
            } else if o.deny_bits() & view != 0 {
                Some(format!("deny:{}", o.id))
            } else {
                None
            }
        })
        .collect();
    entries.sort();
    murmur3(entries.join(",").as_bytes()).to_string()
}

fn murmur3(bytes: &[u8]) -> u32 {
    let mix = |n: u32| n.wrapping_mul(0xcc9e2d51).rotate_left(15).wrapping_mul(0x1b873593);
    let mut hash = 0u32;
    let chunks = bytes.chunks_exact(4);
    let remainder = chunks.remainder();
    for part in chunks {
        hash ^= mix(u32::from_le_bytes([part[0], part[1], part[2], part[3]]));
        hash = hash.rotate_left(13).wrapping_mul(5).wrapping_add(0xe6546b64);
    }
    let tail = remainder.iter().enumerate().fold(0u32, |n, (i, b)| n | (u32::from(*b) << (i * 8)));
    if !remainder.is_empty() {
        hash ^= mix(tail);
    }
    hash ^= bytes.len() as u32;
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x85ebca6b);
    hash ^= hash >> 13;
    hash = hash.wrapping_mul(0xc2b2ae35);
    hash ^ (hash >> 16)
}

/// Where you've read up to in a channel, and unread mentions.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReadState {
    pub last_read: Option<Id>,
    pub mentions: u32,
}

/// A server's notification settings beyond the level and mute.
#[derive(Clone, Debug)]
pub struct GuildNotify {
    pub suppress_everyone: bool,
    pub suppress_roles: bool,
    /// Highlights: 0 Discord's default, 1 off, 2 on.
    pub highlights: u8,
    /// "Mute New Events".
    pub mute_events: bool,
    pub mobile_push: bool,
    pub flags: u64,
    /// When a timed server mute ends (ISO 8601).
    pub mute_until: Option<String>,
}

impl Default for GuildNotify {
    /// Discord's defaults for a server you never changed anything in.
    fn default() -> Self {
        Self { suppress_everyone: false, suppress_roles: false, highlights: 0, mute_events: false, mobile_push: true, flags: 0, mute_until: None }
    }
}

impl GuildNotify {
    /// Server flag: only opted-in channels show ("Show All Channels" off).
    pub const OPT_IN_CHANNELS_ON: u64 = 1 << 14;
    /// Channel override flag: this channel (or category) is opted in.
    pub const CHANNEL_OPT_IN: u64 = 1 << 12;
}

#[derive(Default)]
pub struct Store {
    pub me: Option<User>,
    /// Gateway session (button / select interactions need it).
    pub session_id: Option<String>,
    pub guild_order: Vec<Id>,
    pub guilds: HashMap<Id, GuildState>,
    pub channels: HashMap<Id, Channel>,
    pub messages: HashMap<Id, ChannelMessages>,
    /// Your own role ids per guild, for permission checks.
    pub my_roles: HashMap<Id, Vec<Id>>,
    pub users: HashMap<Id, User>,
    pub typing: HashMap<Id, Vec<Typist>>,
    pub read_states: HashMap<Id, ReadState>,
    pub muted_guilds: HashSet<Id>,
    pub muted_channels: HashSet<Id>,
    /// When a timed channel mute ends (RFC 3339), for "Muted until …".
    pub channel_mute_until: HashMap<Id, String>,
    /// Threads you are a member of (Discord lists these under their channel).
    pub joined_threads: HashSet<Id>,
    /// Scheduled events and open stages.
    pub on: crate::whats_on::WhatsOn,
    /// DMs pinned to the top of the list. Discord keeps this as the FAVORITED flag
    /// (2048) of the DM's channel override in the private ("@me") notification settings.
    pub pinned_dms: HashSet<Id>,
    /// Those overrides' flags, so pinning changes one bit and keeps the rest.
    pub dm_flags: HashMap<Id, u64>,
    /// Servers where muted channels are hidden from the list.
    pub hide_muted: HashSet<Id>,
    /// Notification level per server: 0 all, 1 @mentions, 2 nothing.
    pub notify_level: HashMap<Id, u8>,
    /// Per-channel notification overrides (0 all, 1 @mentions, 2 nothing; absent = category / server default).
    pub channel_notify: HashMap<Id, u8>,
    /// The rest of each server's notification settings (the server menus' toggles).
    pub guild_notify: HashMap<Id, GuildNotify>,
    /// Flags of each server channel's notification override (opted in, favourited…).
    pub channel_flags: HashMap<Id, u64>,
    pub presences: HashMap<Id, Presence>,
    pub relationships: HashMap<Id, Relationship>,
    pub folders: Vec<Folder>,
    /// Pinned DMs and the Favourites server (account settings).
    pub favorites: discord::settings_proto::Favorites,
    /// Your own status and custom status.
    pub my_status: String,
    pub my_custom: Option<CustomStatus>,
    /// Lazy member lists by (guild, list id).
    pub member_lists: HashMap<(Id, String), MemberList>,
    /// Known server members by (guild, user).
    pub members: HashMap<(Id, Id), MemberInfo>,
    /// Members already asked for (op 8), so RustCord doesn't ask twice.
    pub members_requested: HashSet<(Id, Id)>,
    /// Who's in which voice channel: channel → users.
    /// Voice channel status strings (`VOICE_CHANNEL_STATUS_UPDATE`, keyed by channel ID).
    pub voice_channel_status: HashMap<Id, String>,
    pub voice: HashMap<Id, Vec<Id>>,
    /// When the shown presence was processed (`processed_at_timestamp`).
    presence_ts: HashMap<Id, u64>,
    /// Mute / deafen / stream flags of everyone in voice, by user.
    pub voice_flags: HashMap<Id, VoiceFlags>,
}

/// See [`Store::guild_voice_users`].
#[derive(Default)]
pub struct GuildVoiceUsers {
    pub stage: Vec<Id>,
    pub voice: Vec<Id>,
    pub streaming: Vec<Id>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct VoiceFlags {
    pub muted: bool,
    pub deafened: bool,
    /// Muted / deafened by a moderator (Discord draws those red).
    pub server_muted: bool,
    /// The moderator flags on their own (the context menu's Server Mute / Server Deafen).
    pub server_mute: bool,
    pub server_deaf: bool,
    pub streaming: bool,
    pub video: bool,
    /// In a stage: listening (not a speaker), and asking to speak.
    pub audience: bool,
    pub hand: bool,
}

fn parse_presence(v: &Value) -> Option<(Id, Presence)> {
    let id = Id::from_value(&v["user"]["id"]).or_else(|| Id::from_value(&v["user_id"]))?;
    let status = v["status"].as_str().unwrap_or("offline").to_string();
    // Dev aid: RUSTCORD_TRACE_USER=<id> logs every presence seen for that user.
    static TRACE: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    if *TRACE.get_or_init(|| crate::diagnostics::dev_var("RUSTCORD_TRACE_USER").ok().and_then(|s| s.parse().ok())) == Some(id.0) {
        log::info!("presence for {id}: {v}");
    }
    // One odd activity mustn't drop the rest.
    let activities = v["activities"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| match Activity::deserialize(x) {
                    Ok(a) => Some(a),
                    Err(e) => {
                        log::debug!("skipped activity ({e}): {x}");
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let client_status = discord::model::ClientStatus::deserialize(&v["client_status"]).unwrap_or_default();
    Some((id, Presence { status, activities, client_status }))
}

/// Accepts `{entries: [...]}` or a bare array.
fn entries(v: &Value) -> Vec<Value> {
    v.get("entries")
        .and_then(Value::as_array)
        .or_else(|| v.as_array())
        .cloned()
        .unwrap_or_default()
}

fn ids(v: &Value) -> Vec<Id> {
    v.as_array()
        .map(|a| a.iter().filter_map(Id::from_value).collect())
        .unwrap_or_default()
}

/// Discord's channel-override flag FAVORITED: on a DM, "pinned".
pub const DM_PINNED: u64 = 2048;

/// The thread settings' flags for all messages, only @mentions and nothing: a
/// channel's notification levels 0, 1 and 2.
pub const THREAD_LEVELS: [u64; 3] = [1 << 1, 1 << 2, 1 << 3];

impl Store {
    pub fn me_id(&self) -> Option<Id> {
        self.me.as_ref().map(|u| u.id)
    }

    // ---- READY / guilds / channels -------------------------------------

    pub fn load_ready(&mut self, d: &Value) {
        let reconnect = self.me.is_some();
        self.me = User::deserialize(&d["user"]).ok();
        if let Some(locale) = d["user"]["locale"].as_str() {
            discord::http::set_account_locale(locale);
        }
        self.session_id = d["session_id"].as_str().map(str::to_string);
        let me = self.me_id();

        // The compact READY lists everyone once; DMs, friends and members
        // then name them by ID.
        for u in d["users"].as_array().into_iter().flatten() {
            if let Ok(u) = User::deserialize(u) {
                self.users.insert(u.id, u);
            }
        }

        self.guild_order.clear();
        self.guilds.clear();
        self.channels.clear();
        self.my_roles.clear();

        let merged = d["merged_members"].as_array();
        if let Some(guilds) = d["guilds"].as_array() {
            for (i, g) in guilds.iter().enumerate() {
                let Some(gid) = self.upsert_guild(g) else { continue };
                let members = merged.and_then(|m| m.get(i)).and_then(Value::as_array);
                if let (Some(members), Some(me)) = (members, me) {
                    for m in members {
                        let uid = Id::from_value(&m["user_id"]).or_else(|| Id::from_value(&m["user"]["id"]));
                        if uid == Some(me) {
                            self.my_roles.insert(gid, ids(&m["roles"]));
                        }
                    }
                }
            }
        }

        for c in d["private_channels"].as_array().into_iter().flatten() {
            self.add_private_channel(c);
        }

        // Servers in Discord's order: the ones in no folder yet (new ones) on
        // top, then the order of your folders. That comes from the classic
        // READY's settings, or from the account settings (all that READY has
        // with capabilities, and already taken from it: see `folders`).
        let in_folders: Vec<Id> = match d["user_settings"]["guild_folders"].as_array() {
            Some(folders) => folders.iter().flat_map(|f| ids(&f["guild_ids"])).collect(),
            None => self.folders.iter().flat_map(|f| f.guild_ids.iter().copied()).collect(),
        };
        let mut order: Vec<Id> = self.guild_order.iter().copied().filter(|g| !in_folders.contains(g)).collect();
        for id in in_folders {
            if self.guilds.contains_key(&id) && !order.contains(&id) {
                order.push(id);
            }
        }
        self.guild_order = order;

        // Read states: unread markers and mention counts. Only channels'
        // (type 0); the others are for events, the inbox, onboarding…
        self.read_states.clear();
        for e in entries(&d["read_state"]) {
            if e["read_state_type"].as_u64().or_else(|| e["type"].as_u64()).unwrap_or(0) != 0 {
                continue;
            }
            let Some(ch) = Id::from_value(&e["id"]) else { continue };
            let last_read = Id::from_value(&e["last_message_id"]).filter(|id| id.0 != 0);
            let mentions = e["mention_count"].as_u64().or_else(|| e["badge_count"].as_u64()).unwrap_or(0) as u32;
            self.read_states.insert(ch, ReadState { last_read, mentions });
        }

        // Muted servers / channels.
        self.muted_guilds.clear();
        self.muted_channels.clear();
        self.channel_mute_until.clear();
        self.joined_threads.clear();
        self.pinned_dms.clear();
        self.dm_flags.clear();
        for s in entries(&d["user_guild_settings"]) {
            self.apply_guild_settings(&s);
        }

        // Server presences, then friends' (see `put_presence` for why).
        self.presences.clear();
        self.presence_ts.clear();
        self.voice.clear();
        self.voice_flags.clear();
        if let Some(guilds) = d["guilds"].as_array() {
            for g in guilds {
                for vs in g["voice_states"].as_array().into_iter().flatten() {
                    self.voice_state_update(vs);
                }
                for p in g["presences"].as_array().into_iter().flatten() {
                    self.put_presence(p);
                }
            }
        }
        let friends = d["merged_presences"]["friends"].as_array().or_else(|| d["presences"].as_array());
        for p in friends.into_iter().flatten() {
            self.put_presence(p);
        }

        self.relationships.clear();
        for r in d["relationships"].as_array().into_iter().flatten() {
            if let Ok(mut rel) = Relationship::deserialize(r) {
                if rel.user.is_none() {
                    rel.user = self.users.get(&rel.id).cloned();
                }
                if let Some(u) = &rel.user {
                    self.users.insert(u.id, u.clone());
                }
                self.relationships.insert(rel.id, rel);
            }
        }

        // Your own status from the sessions list (what other clients show you as).
        if let Some(s) = d["sessions"].as_array().and_then(|a| a.first()) {
            if let Some(st) = s["status"].as_str() {
                self.my_status = st.to_string();
            }
        }
        if self.my_status.is_empty() {
            self.my_status = "online".into();
        }

        if reconnect {
            for cm in self.messages.values_mut() {
                cm.stale = true;
            }
        }
    }

    /// A DM or group DM as READY lists it: with its people, or (the compact
    /// READY) their IDs, the people themselves being in READY's `users`.
    pub fn add_private_channel(&mut self, c: &Value) {
        let Ok(mut ch) = Channel::deserialize(c) else { return };
        if ch.recipients.is_empty() {
            ch.recipients = ids(&c["recipient_ids"]).into_iter().filter_map(|id| self.users.get(&id).cloned()).collect();
        }
        self.channels.insert(ch.id, ch);
    }

    /// Insert or replace a guild from a READY / GUILD_CREATE payload.
    /// GUILD_UPDATE: name / icon / owner changed (channels and roles come
    /// in their own events, so only these are taken).
    pub fn guild_update(&mut self, d: &Value) {
        let Some(gs) = Id::from_value(&d["id"]).and_then(|id| self.guilds.get_mut(&id)) else { return };
        if let Some(n) = d["name"].as_str() {
            gs.guild.name = n.to_string();
        }
        if d.get("icon").is_some() {
            gs.guild.icon = d["icon"].as_str().map(String::from);
        }
        if let Some(o) = Id::from_value(&d["owner_id"]) {
            gs.guild.owner_id = Some(o);
        }
        gs.guild.apply_extras(d);
    }

    /// GUILD_EMOJIS_UPDATE: the server's full emoji list.
    pub fn guild_emojis_update(&mut self, d: &Value) {
        let Some(gs) = Id::from_value(&d["guild_id"]).and_then(|id| self.guilds.get_mut(&id)) else { return };
        if let Ok(list) = Vec::<discord::model::GuildEmoji>::deserialize(&d["emojis"]) {
            gs.guild.emojis = list;
        }
    }

    /// GUILD_STICKERS_UPDATE: the server's full sticker list.
    pub fn guild_stickers_update(&mut self, d: &Value) {
        let Some(gs) = Id::from_value(&d["guild_id"]).and_then(|id| self.guilds.get_mut(&id)) else { return };
        if let Ok(list) = Vec::<discord::model::Sticker>::deserialize(&d["stickers"]) {
            gs.guild.stickers = list;
        }
    }

    /// MESSAGE_REACTION_ADD_MANY / MESSAGE_POLL_VOTE_ADD_MANY: a burst of
    /// reactions (or votes) on one message that Discord sends as one event,
    /// each `{users: [ids], emoji | answer_id}`. Taken one by one.
    pub fn add_many(&mut self, event: &str, v: &Value) {
        let (list, what) = if event == "MESSAGE_POLL_VOTE_ADD_MANY" { (&v["votes"], "answer_id") } else { (&v["reactions"], "emoji") };
        for entry in list.as_array().into_iter().flatten() {
            for user in entry["users"].as_array().into_iter().flatten() {
                let one = serde_json::json!({ "channel_id": v["channel_id"], "message_id": v["message_id"], "user_id": user, what: entry[what] });
                match what {
                    "answer_id" => self.poll_vote_event(true, &one),
                    _ => self.reaction_event("MESSAGE_REACTION_ADD", &one),
                }
            }
        }
    }

    /// PASSIVE_UPDATE_V2: what changed in a server that isn't open, gathered
    /// into one event: channels' newest messages (what makes them unread),
    /// who is in voice now and who left, and the members involved.
    pub fn passive_update(&mut self, d: &Value) {
        let Some(guild) = Id::from_value(&d["guild_id"]) else { return };
        for c in d["updated_channels"].as_array().into_iter().flatten() {
            let (Some(id), Some(last)) = (Id::from_value(&c["id"]), Id::from_value(&c["last_message_id"])) else { continue };
            if let Some(ch) = self.channels.get_mut(&id) {
                ch.last_message_id = Some(last);
            }
        }
        for m in d["updated_members"].as_array().into_iter().flatten() {
            self.remember_member(guild, m);
            if let Ok(u) = User::deserialize(&m["user"]) {
                self.users.entry(u.id).or_insert(u);
            }
        }
        for vs in d["updated_voice_states"].as_array().into_iter().flatten() {
            self.voice_state_update(vs);
        }
        // Left voice in this server (they may still be in a call elsewhere).
        let left = ids(&d["removed_voice_states"]);
        if !left.is_empty() {
            let channels = &self.channels;
            self.voice.retain(|ch, list| {
                if channels.get(ch).is_some_and(|c| c.guild_id == Some(guild)) {
                    list.retain(|u| !left.contains(u));
                }
                !list.is_empty()
            });
            for user in left {
                if self.voice_channel_of(user).is_none() {
                    self.voice_flags.remove(&user);
                }
            }
        }
    }

    pub fn poll_vote_event(&mut self, add: bool, v: &Value) {
        let (Some(ch), Some(mid)) = (Id::from_value(&v["channel_id"]), Id::from_value(&v["message_id"])) else { return };
        let Some(answer) = v["answer_id"].as_u64() else { return };
        let mine = self.me_id().is_some() && Id::from_value(&v["user_id"]) == self.me_id();
        if let Some(poll) = self.message_mut(ch, mid).and_then(|m| m.poll.as_mut()) {
            poll.apply_vote(answer as u32, add, mine);
        }
    }

    pub fn upsert_guild(&mut self, g: &Value) -> Option<Id> {
        let id = Id::from_value(&g["id"])?;
        let mut guild = Guild::deserialize(g).unwrap_or_default();
        // Boost count etc. sit next to `properties` on user READY guilds.
        guild.apply_extras(g);
        if let Some(p) = g.get("properties") {
            if let Some(n) = p["name"].as_str() {
                guild.name = n.to_string();
            }
            guild.icon = p["icon"].as_str().map(String::from);
            guild.owner_id = Id::from_value(&p["owner_id"]);
            guild.apply_extras(p);
        }
        if guild.unavailable && guild.name.is_empty() {
            return None;
        }
        guild.id = id;

        let mut channel_ids = Vec::new();
        for mut c in std::mem::take(&mut guild.channels) {
            c.guild_id = Some(id);
            channel_ids.push(c.id);
            self.channels.insert(c.id, c);
        }
        // Active threads you're in come with the server.
        for t in g["threads"].as_array().into_iter().flatten() {
            if let Ok(mut c) = Channel::deserialize(t) {
                c.guild_id = Some(id);
                if t["member"].is_object() {
                    self.joined_threads.insert(c.id);
                }
                channel_ids.push(c.id);
                self.channels.insert(c.id, c);
            }
        }
        // Your roles here (classic READY / GUILD_CREATE list your own member),
        // needed to hide channels you can't see.
        if let Some(me) = self.me_id() {
            for m in g["members"].as_array().into_iter().flatten() {
                let uid = Id::from_value(&m["user"]["id"]).or_else(|| Id::from_value(&m["user_id"]));
                if uid == Some(me) {
                    self.my_roles.insert(id, ids(&m["roles"]));
                }
            }
        }
        self.guilds.insert(id, GuildState { guild, channels: channel_ids });
        self.on.guild(id, g);
        // A server not seen before goes in front of the others, as in
        // Discord's client (so of those in no folder, the last listed is first).
        if !self.guild_order.contains(&id) {
            self.guild_order.insert(0, id);
        }
        Some(id)
    }

    pub fn remove_guild(&mut self, id: Id) {
        self.on.guild_gone(id);
        if let Some(g) = self.guilds.remove(&id) {
            for c in g.channels {
                self.channels.remove(&c);
            }
        }
        self.guild_order.retain(|g| *g != id);
        self.my_roles.remove(&id);
    }

    pub fn upsert_channel(&mut self, v: &Value) {
        let Ok(ch) = Channel::deserialize(v) else { return };
        // A thread sent with your membership of it: you're in it.
        if v["member"].is_object() && channel_kind::is_thread(ch.kind) {
            let mut member = v["member"].clone();
            member["id"] = v["id"].clone();
            self.thread_member(&member);
        }
        if let Some(gid) = ch.guild_id {
            if let Some(g) = self.guilds.get_mut(&gid) {
                if !g.channels.contains(&ch.id) {
                    g.channels.push(ch.id);
                }
            }
        }
        self.channels.insert(ch.id, ch);
    }

    /// CHANNEL_RECIPIENT_ADD / CHANNEL_RECIPIENT_REMOVE: someone joined or
    /// left a group DM (`{channel_id, user}`).
    pub fn group_recipient(&mut self, v: &Value, added: bool) {
        let (Some(channel), Ok(user)) = (Id::from_value(&v["channel_id"]), User::deserialize(&v["user"])) else { return };
        let Some(ch) = self.channels.get_mut(&channel) else { return };
        ch.recipients.retain(|u| u.id != user.id);
        if added && Some(user.id) != self.me.as_ref().map(|m| m.id) {
            ch.recipients.push(user);
        }
    }

    /// Drop a channel and its cached per-channel state (messages, read state,
    /// DM pin, typing, voice roster) from the local store.
    pub fn remove_channel_by_id(&mut self, id: Id) {
        if let Some(ch) = self.channels.remove(&id) {
            if let Some(g) = ch.guild_id.and_then(|g| self.guilds.get_mut(&g)) {
                g.channels.retain(|c| *c != id);
            }
        }
        self.messages.remove(&id);
        self.joined_threads.remove(&id);
        self.pinned_dms.remove(&id);
        self.dm_flags.remove(&id);
        self.read_states.remove(&id);
        self.typing.remove(&id);
        self.voice.remove(&id);
    }

    /// THREAD_LIST_SYNC: the active threads of a server (or of the channels
    /// named), and which of them you're in.
    pub fn thread_list_sync(&mut self, v: &Value) {
        let gid = Id::from_value(&v["guild_id"]);
        for t in v["threads"].as_array().into_iter().flatten() {
            let mut t = t.clone();
            if let (Some(g), Some(o)) = (gid, t.as_object_mut()) {
                o.entry("guild_id").or_insert_with(|| Value::String(g.to_string()));
            }
            self.upsert_channel(&t);
        }
        for m in v["members"].as_array().into_iter().flatten() {
            self.thread_member(m);
        }
    }

    /// Your membership of a thread: you're in it, with these notifications.
    pub fn thread_member(&mut self, v: &Value) {
        let Some(id) = Id::from_value(&v["id"]) else { return };
        self.joined_threads.insert(id);
        if v["muted"].as_bool() == Some(true) {
            self.muted_channels.insert(id);
        } else {
            self.muted_channels.remove(&id);
        }
        match v["mute_config"]["end_time"].as_str() {
            Some(end) => self.channel_mute_until.insert(id, end.to_string()),
            None => self.channel_mute_until.remove(&id),
        };
        // (Bit 0 says you've opened it; none of the others: as its channel.)
        let flags = v["flags"].as_u64().unwrap_or(0);
        match THREAD_LEVELS.iter().position(|bit| flags & bit != 0) {
            Some(level) => self.channel_notify.insert(id, level as u8),
            None => self.channel_notify.remove(&id),
        };
    }

    /// THREAD_MEMBERS_UPDATE: people joined or left a thread; RustCord only
    /// tracks your own.
    pub fn thread_members_update(&mut self, v: &Value) {
        let (Some(id), Some(me)) = (Id::from_value(&v["id"]), self.me_id()) else { return };
        if v["added_members"].as_array().into_iter().flatten().any(|m| Id::from_value(&m["user_id"]) == Some(me)) {
            self.joined_threads.insert(id);
        }
        if v["removed_member_ids"].as_array().into_iter().flatten().any(|u| Id::from_value(u) == Some(me)) {
            self.joined_threads.remove(&id);
        }
    }

    /// A channel RustCord can open: one it knows, of a kind Discord's channel
    /// list shows (so not the server hub), or a thread.
    pub fn can_open(&self, id: Id) -> bool {
        self.channels.get(&id).is_some_and(|c| {
            c.guild_id.is_none() || ((channel_kind::is_listed(c.kind) || channel_kind::is_thread(c.kind)) && c.flags & Channel::FLAG_OBFUSCATED == 0)
        })
    }


    /// A channel RustCord may open by itself (a server's last or first
    /// channel): one you can see. While your roles there aren't known, locked
    /// channels (hidden from @everyone, like moderator rooms) don't count.
    pub fn can_open_unasked(&self, id: Id) -> bool {
        self.can_open(id)
            && self.channels.get(&id).is_some_and(|c| match c.guild_id {
                None => true,
                Some(g) => match self.base_perms(g) {
                    Some(base) => self.channel_perms_from(c, base).is_some_and(|p| p & permissions::VIEW_CHANNEL != 0),
                    None => !self.is_private(c),
                },
            })
    }

    pub fn upsert_role(&mut self, v: &Value) {
        let (Some(gid), Ok(role)) = (Id::from_value(&v["guild_id"]), Role::deserialize(&v["role"])) else { return };
        if let Some(g) = self.guilds.get_mut(&gid) {
            g.guild.roles.retain(|r| r.id != role.id);
            g.guild.roles.push(role);
        }
    }

    pub fn remove_role(&mut self, v: &Value) {
        let (Some(gid), Some(rid)) = (Id::from_value(&v["guild_id"]), Id::from_value(&v["role_id"])) else { return };
        if let Some(g) = self.guilds.get_mut(&gid) {
            g.guild.roles.retain(|r| r.id != rid);
        }
    }

    pub fn member_update(&mut self, v: &Value) {
        let me = self.me_id();
        if Id::from_value(&v["user"]["id"]) == me && me.is_some() {
            if let Some(gid) = Id::from_value(&v["guild_id"]) {
                self.my_roles.insert(gid, ids(&v["roles"]));
            }
        }
    }

    // ---- permissions ----------------------------------------------------

    /// Your server-wide permissions (all of them for the owner / admins).
    pub fn guild_perms(&self, gid: Id) -> u64 {
        let (Some(g), Some(me)) = (self.guilds.get(&gid), self.me_id()) else { return 0 };
        if g.guild.owner_id == Some(me) {
            return u64::MAX;
        }
        let mine = self.my_roles.get(&gid);
        let perms = g
            .guild
            .roles
            .iter()
            .filter(|r| r.id == gid || mine.is_some_and(|m| m.contains(&r.id)))
            .fold(0, |p, r| p | r.permission_bits());
        if perms & permissions::ADMINISTRATOR != 0 {
            u64::MAX
        } else {
            perms
        }
    }

    pub fn has_perm(&self, gid: Id, perm: u64) -> bool {
        self.guild_perms(gid) & perm != 0
    }

    /// Who gets the crown in the server's member list: the owner, unless a
    /// role with Administrator is shown separately (hoisted), whether or not
    /// anyone has it. That is Discord's rule.
    pub fn crowned_owner(&self, gid: Id) -> Option<Id> {
        let g = self.guilds.get(&gid)?;
        let hoisted_admin = g.guild.roles.iter().any(|r| r.hoist && r.permission_bits() & permissions::ADMINISTRATOR != 0);
        g.guild.owner_id.filter(|_| !hoisted_admin)
    }

    /// Position of your highest role (roles below it are ones you can manage).
    pub fn my_top_role(&self, gid: Id) -> i64 {
        let Some(g) = self.guilds.get(&gid) else { return 0 };
        if g.guild.owner_id.is_some() && g.guild.owner_id == self.me_id() {
            return i64::MAX;
        }
        let mine = self.my_roles.get(&gid);
        g.guild.roles.iter().filter(|r| mine.is_some_and(|m| m.contains(&r.id))).map(|r| r.position as i64).max().unwrap_or(0)
    }

    /// Hidden from @everyone (Discord draws a lock on its #).
    pub fn is_private(&self, ch: &Channel) -> bool {
        let Some(g) = ch.guild_id else { return false };
        ch.permission_overwrites.iter().any(|o| o.id == g && !o.is_member() && o.deny_bits() & permissions::VIEW_CHANNEL != 0)
    }

    /// Whether you can see a channel. Unknown data errs on showing it.
    pub fn can_view(&self, ch: &Channel) -> bool {
        self.channel_perms(ch).map_or(true, |p| p & permissions::VIEW_CHANNEL != 0)
    }

    /// Whether you may post in a channel (DMs: yes). Unknown data errs on yes.
    /// You can read a server but not talk: its rules are waiting for you.
    pub fn rules_waiting(&self, guild: Id) -> bool {
        self.me_id().and_then(|me| self.members.get(&(guild, me))).is_some_and(|m| m.pending)
    }

    /// What changes when you follow a channel or category (or stop): each
    /// one's new override flags. A channel shows if it or its category is
    /// followed, so leaving one out of a followed category follows the rest.
    pub fn follow_changes(&self, guild: Id, target: Id, on: bool) -> Vec<(Id, u64)> {
        let category = self.channels.get(&target).and_then(|c| c.parent_id).filter(|p| self.followed_itself(*p));
        let children = |of: Id| self.guild_channel_ids(guild).filter(move |c| self.channels.get(c).is_some_and(|c| c.parent_id == Some(of)));
        let mut set = vec![(target, on)];
        if !on {
            set.extend(children(target).map(|c| (c, false)));
            if let Some(category) = category {
                set.push((category, false));
                set.extend(children(category).filter(|c| *c != target).map(|c| (c, true)));
            }
        }
        set.retain(|(c, on)| self.followed_itself(*c) != *on);
        set.into_iter().map(|(c, _)| (c, self.channel_flags.get(&c).copied().unwrap_or(0) ^ GuildNotify::CHANNEL_OPT_IN)).collect()
    }

    fn followed_itself(&self, ch: Id) -> bool {
        self.channel_flags.get(&ch).is_some_and(|f| f & GuildNotify::CHANNEL_OPT_IN != 0)
    }

    /// A channel you follow, by itself or with its category.
    pub fn follows(&self, ch: Id) -> bool {
        self.followed_itself(ch) || self.channels.get(&ch).and_then(|c| c.parent_id).is_some_and(|p| self.followed_itself(p))
    }

    pub fn can_send(&self, ch: &Channel) -> bool {
        const SEND_IN_THREADS: u64 = 1 << 38;
        let thread = channel_kind::is_thread(ch.kind);
        let need = if thread { SEND_IN_THREADS } else { permissions::SEND_MESSAGES };
        // (A locked thread is its moderators' only.)
        self.channel_perms(ch).map_or(true, |p| p & need != 0 && (!ch.locked() || p & permissions::MANAGE_THREADS != 0))
    }

    /// Whether you may add new reactions in a channel (Discord's
    /// `disableReactionCreates`, web module 707985): in DMs and group DMs
    /// (not Discord's own system DM) and where you have Add Reactions; never
    /// on media posts, nor in an archived thread you couldn't reopen (locked,
    /// or no Send Messages in Threads). Reacting with a reaction already on a
    /// message needs no permission. Unknown permissions err on yes.
    pub fn can_add_reactions(&self, ch: &Channel) -> bool {
        const ADD_REACTIONS: u64 = 1 << 6;
        const SEND_IN_THREADS: u64 = 1 << 38;
        if ch.kind == channel_kind::MEDIA_THREAD {
            return false;
        }
        if ch.guild_id.is_none() {
            return !(ch.kind == channel_kind::DM && ch.recipients.first().is_some_and(|u| u.system));
        }
        let perms = self.channel_perms(ch);
        let has = |bit: u64| perms.is_none_or(|p| p & bit != 0);
        if channel_kind::is_thread(ch.kind) && ch.archived() && (ch.locked() || !has(SEND_IN_THREADS)) {
            return false;
        }
        has(ADD_REACTIONS)
    }

    /// Your permissions in a server channel, overwrites applied (Discord's
    /// algorithm: @everyone, roles, member). None for DMs or when RustCord doesn't
    /// know enough yet.
    pub fn channel_perms(&self, ch: &Channel) -> Option<u64> {
        let base = self.base_perms(ch.guild_id?)?;
        self.channel_perms_from(ch, base)
    }

    /// Your server-wide permissions before any channel overwrite (@everyone
    /// plus your roles), `u64::MAX` for the owner and administrators. None
    /// when RustCord doesn't know enough yet. The same for every channel of a
    /// server, so callers scanning many channels compute it once.
    pub fn base_perms(&self, gid: Id) -> Option<u64> {
        let (g, me) = (self.guilds.get(&gid)?, self.me_id()?);
        if g.guild.owner_id == Some(me) {
            return Some(u64::MAX);
        }
        let my_roles = self.my_roles.get(&gid)?;
        let mut perms = 0;
        for r in &g.guild.roles {
            if r.id == gid || my_roles.contains(&r.id) {
                perms |= r.permission_bits();
            }
        }
        if perms & permissions::ADMINISTRATOR != 0 {
            return Some(u64::MAX);
        }
        Some(perms)
    }

    /// [`channel_perms`] with the server-wide part ([`base_perms`]) given.
    pub fn channel_perms_from(&self, ch: &Channel, base: u64) -> Option<u64> {
        if base == u64::MAX {
            return Some(u64::MAX);
        }
        let gid = ch.guild_id?;
        let me = self.me_id()?;
        let my_roles = self.my_roles.get(&gid)?;
        // Threads follow their parent channel's overwrites.
        let ch = match ch.parent_id.filter(|_| channel_kind::is_thread(ch.kind)).and_then(|p| self.channels.get(&p)) {
            Some(parent) => parent,
            None => ch,
        };
        let mut perms = base;

        let ows = &ch.permission_overwrites;
        if ows.is_empty() {
            return Some(perms);
        }
        if let Some(o) = ows.iter().find(|o| o.id == gid && !o.is_member()) {
            perms &= !o.deny_bits();
            perms |= o.allow_bits();
        }
        let (mut allow, mut deny) = (0u64, 0u64);
        for o in ows.iter().filter(|o| !o.is_member() && o.id != gid && my_roles.contains(&o.id)) {
            allow |= o.allow_bits();
            deny |= o.deny_bits();
        }
        perms &= !deny;
        perms |= allow;
        if let Some(o) = ows.iter().find(|o| o.is_member() && o.id == me) {
            perms &= !o.deny_bits();
            perms |= o.allow_bits();
        }
        Some(perms)
    }

    // ---- lookups ----------------------------------------------------------

    pub fn channel_name(&self, id: Id) -> String {
        self.channels.get(&id).map(|c| self.label(c)).unwrap_or_else(|| "unknown".into())
    }

    pub fn channel_label(c: &Channel) -> String {
        Self::label_with(c, |u| u.display_name())
    }

    /// A channel's name as you see it: [`Self::channel_label`], with your
    /// friend nicknames in place of the names of the people in a DM or an
    /// unnamed group (Discord's channel name: the DM list, the chat header,
    /// "Message @…").
    pub fn label<'a>(&'a self, c: &'a Channel) -> String {
        Self::label_with(c, |u| self.friend_nickname(u.id).unwrap_or_else(|| u.display_name()))
    }

    fn label_with<'a>(c: &'a Channel, name: impl Fn(&'a User) -> &'a str) -> String {
        if let Some(n) = c.name.as_deref().filter(|n| !n.is_empty()) {
            return n.to_string();
        }
        let names: Vec<&str> = c.recipients.iter().map(name).collect();
        if names.is_empty() {
            "Unnamed".into()
        } else {
            names.join(", ")
        }
    }

    /// Your private name for someone (Discord's "Friend Nickname"), shown
    /// instead of theirs in DMs, group DMs and the Friends list.
    pub fn friend_nickname(&self, user: Id) -> Option<&str> {
        self.relationships.get(&user)?.nickname.as_deref().filter(|n| !n.is_empty())
    }

    /// A DM or group DM: where friend nicknames are used.
    pub fn is_dm_channel(&self, channel: Id) -> bool {
        self.channels.get(&channel).is_some_and(|c| matches!(c.kind, channel_kind::DM | channel_kind::GROUP_DM))
    }

    /// Someone's nickname where they're seen (Discord's
    /// NicknameUtils.getNickname): their server nickname in `guild`, else,
    /// in a DM or group DM, your friend nickname for them.
    pub fn nick_in(&self, guild: Option<Id>, channel: Option<Id>, user: Id) -> Option<String> {
        if let Some(g) = guild {
            return self.members.get(&(g, user)).and_then(|m| m.nick.clone()).filter(|n| !n.is_empty());
        }
        channel.filter(|c| self.is_dm_channel(*c)).and_then(|_| self.friend_nickname(user)).map(String::from)
    }

    /// [`Self::nick_in`], else their display name (NicknameUtils.getName).
    pub fn name_in(&self, guild: Option<Id>, channel: Option<Id>, user: &User) -> String {
        self.nick_in(guild, channel, user.id).unwrap_or_else(|| user.display_name().to_string())
    }

    pub fn role_name(&self, guild: Option<Id>, role: Id) -> Option<String> {
        let g = self.guilds.get(&guild?)?;
        g.guild.roles.iter().find(|r| r.id == role).map(|r| r.name.clone())
    }

    /// Visible channel rows for a guild's sidebar, in Discord's order.
    pub fn channel_rows(&self, gid: Id) -> Vec<ChannelRow> {
        let Some(g) = self.guilds.get(&gid) else { return Vec::new() };
        let chans: Vec<&Channel> = g
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            // (Discord's list: no server hub, nothing it sent RustCord blanked.)
            .filter(|c| channel_kind::is_listed(c.kind) && c.flags & Channel::FLAG_OBFUSCATED == 0)
            .collect();
        // A channel's row, then the threads of it you're in.
        // (Grouped once: this runs every frame, for every channel.)
        let mut threads: HashMap<Id, Vec<&Channel>> = HashMap::new();
        for t in self.joined_threads.iter().filter_map(|id| self.channels.get(id)).filter(|t| t.guild_id == Some(gid) && !t.archived()) {
            if let Some(p) = t.parent_id {
                threads.entry(p).or_default().push(t);
            }
        }
        for list in threads.values_mut() {
            list.sort_by_key(|c| std::cmp::Reverse(c.last_message_id.unwrap_or(c.id)));
        }
        let row = |c: &Channel| {
            let mut out = vec![ChannelRow::Channel { id: c.id, name: Self::channel_label(c), kind: c.kind, parent: c.parent_id }];
            if let Some(list) = threads.get(&c.id) {
                out.extend(list.iter().enumerate().map(|(i, t)| ChannelRow::Thread {
                    id: t.id,
                    name: Self::channel_label(t),
                    category: c.parent_id,
                    last: i + 1 == list.len(),
                }));
            }
            out
        };
        // "Hide Muted Channels" (server menu).
        let hide_muted = self.hide_muted.contains(&gid);
        let chans: Vec<&Channel> = chans.into_iter().filter(|c| !(hide_muted && self.muted_channels.contains(&c.id))).collect();
        // "Show All Channels" off (Community servers): only the channels you
        // picked, or whose category you picked.
        let opt_in = self.guild_notify.get(&gid).is_some_and(|n| n.flags & GuildNotify::OPT_IN_CHANNELS_ON != 0);
        let chans: Vec<&Channel> = if opt_in {
            chans.into_iter().filter(|c| c.kind == channel_kind::GUILD_CATEGORY || self.follows(c.id)).collect()
        } else {
            chans
        };
        let order = |c: &&Channel| (channel_kind::is_voice(c.kind) as u8, c.position, c.id);
        // (`can_view`, with the server-wide part worked out once for all of them.)
        let base = self.base_perms(gid);
        let can_view = |c: &Channel| base.and_then(|b| self.channel_perms_from(c, b)).is_none_or(|p| p & permissions::VIEW_CHANNEL != 0);

        let mut rows = Vec::new();
        let mut top: Vec<&Channel> = chans
            .iter()
            .copied()
            .filter(|c| c.kind != channel_kind::GUILD_CATEGORY && c.parent_id.is_none() && can_view(c))
            .collect();
        top.sort_by_key(order);
        rows.extend(top.into_iter().flat_map(&row));

        let mut cats: Vec<&Channel> = chans.iter().copied().filter(|c| c.kind == channel_kind::GUILD_CATEGORY).collect();
        cats.sort_by_key(|c| (c.position, c.id));
        for cat in cats {
            let mut children: Vec<&Channel> = chans
                .iter()
                .copied()
                .filter(|c| c.parent_id == Some(cat.id) && can_view(c))
                .collect();
            if children.is_empty() {
                continue;
            }
            children.sort_by_key(order);
            rows.push(ChannelRow::Category { id: cat.id, name: Self::channel_label(cat) });
            rows.extend(children.into_iter().flat_map(&row));
        }
        rows
    }

    /// Hidden channels in `gid` that the user lacks VIEW_CHANNEL for (used by
    /// the ShowHiddenChannels plugin).
    pub fn hidden_channels(&self, gid: Id, include_voice: bool) -> Vec<(Id, String, u8)> {
        let Some(g) = self.guilds.get(&gid) else { return Vec::new() };
        let base = self.base_perms(gid);
        let can_view = |c: &Channel| base.and_then(|b| self.channel_perms_from(c, b)).is_none_or(|p| p & permissions::VIEW_CHANNEL != 0);
        let mut out: Vec<&Channel> = g
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|c| {
                channel_kind::is_listed(c.kind)
                    && c.kind != channel_kind::GUILD_CATEGORY
                    && !can_view(c)
                    && (include_voice || !channel_kind::is_voice(c.kind))
            })
            .collect();
        out.sort_by_key(|c| (c.position, c.id));
        out.into_iter().map(|c| (c.id, Self::channel_label(c), c.kind)).collect()
    }

    /// DMs and group DMs, most recently active first.
    pub fn dm_list(&self) -> Vec<Id> {
        let mut dms: Vec<&Channel> = self
            .channels
            .values()
            .filter(|c| c.guild_id.is_none() && !c.is_message_request && matches!(c.kind, channel_kind::DM | channel_kind::GROUP_DM))
            .collect();
        dms.sort_by_key(|c| std::cmp::Reverse(c.last_message_id.unwrap_or(c.id)));
        dms.into_iter().map(|c| c.id).collect()
    }

    /// Favourited server channels you can still see (the Favourites server).
    pub fn favorite_channels(&self) -> Vec<&discord::settings_proto::Favorite> {
        self.favorites
            .channels
            .iter()
            .filter(|f| f.category || self.channels.get(&f.id).is_some_and(|c| c.guild_id.is_some() && self.can_view(c)))
            .collect()
    }

    pub fn has_favorites_server(&self) -> bool {
        self.favorites.guild_visible != Some(false) && self.favorite_channels().iter().any(|f| !f.category)
    }

    pub fn first_text_channel(&self, guild: Option<Id>) -> Option<Id> {
        if guild == Some(crate::app::FAVORITES) {
            return self
                .favorite_channels()
                .into_iter()
                .find(|f| !f.category && self.channels.get(&f.id).is_some_and(|c| channel_kind::is_text(c.kind)))
                .map(|f| f.id);
        }
        match guild {
            None => self.dm_list().first().copied(),
            Some(g) => self.channel_rows(g).into_iter().find_map(|r| match r {
                ChannelRow::Channel { id, kind, .. } if channel_kind::is_text(kind) && self.can_open_unasked(id) => Some(id),
                _ => None,
            }),
        }
    }

    // ---- read states ------------------------------------------------------

    /// New messages since you last read the channel?
    pub fn is_unread(&self, ch: Id) -> bool {
        let Some(c) = self.channels.get(&ch) else { return false };
        // (Permissions only matter for a channel without a read state.)
        let base = if self.read_states.contains_key(&ch) { None } else { c.guild_id.and_then(|g| self.base_perms(g)) };
        self.is_unread_with(c, base)
    }

    /// [`is_unread`] with the server's [`base_perms`] already known.
    fn is_unread_with(&self, c: &Channel, base: Option<u64>) -> bool {
        if !channel_kind::is_text(c.kind) || self.is_muted(c.id) {
            return false;
        }
        let Some(last) = c.last_message_id else { return false };
        match self.read_states.get(&c.id) {
            Some(rs) => rs.last_read.is_none_or(|r| last > r),
            // No read state at all: Discord treats DMs as read, guild channels
            // as unread (when you can see them; unknown data errs on showing).
            None => {
                c.guild_id.is_some()
                    && match base {
                        Some(b) => self.channel_perms_from(c, b).map_or(true, |p| p & permissions::VIEW_CHANNEL != 0),
                        None => true,
                    }
            }
        }
    }

    pub fn mentions(&self, ch: Id) -> u32 {
        self.read_states.get(&ch).map_or(0, |r| r.mentions)
    }

    fn guild_channel_ids(&self, gid: Id) -> impl Iterator<Item = Id> + '_ {
        self.guilds.get(&gid).into_iter().flat_map(|g| g.channels.iter().copied())
    }

    /// Drawn for every server every frame: the role scan happens once per
    /// server here, not once per channel.
    pub fn guild_unread(&self, gid: Id) -> bool {
        if self.muted_guilds.contains(&gid) {
            return false;
        }
        let base = self.base_perms(gid);
        self.guild_channel_ids(gid).any(|c| self.channels.get(&c).is_some_and(|c| self.is_unread_with(c, base)))
    }

    /// Every channel with something new (the inbox's Unreads): those that
    /// mention you first, then by their newest message.
    pub fn unread_channels(&self) -> Vec<Id> {
        let mut list: Vec<&Channel> = Vec::new();
        for g in self.guilds.values() {
            let quiet = self.muted_guilds.contains(&g.guild.id);
            let base = self.base_perms(g.guild.id);
            list.extend(g.channels.iter().filter_map(|c| self.channels.get(c)).filter(|c| self.mentions(c.id) > 0 || (!quiet && self.is_unread_with(c, base))));
        }
        list.extend(self.channels.values().filter(|c| c.guild_id.is_none() && !c.is_message_request && (self.mentions(c.id) > 0 || self.is_unread_with(c, None))));
        list.sort_by_key(|c| std::cmp::Reverse((self.mentions(c.id) > 0, c.last_message_id)));
        list.into_iter().map(|c| c.id).collect()
    }

    pub fn guild_mentions(&self, gid: Id) -> u32 {
        self.guild_channel_ids(gid).map(|c| self.mentions(c)).sum()
    }

    /// Mark a channel read locally. Returns the message to ack, if it changed.
    pub fn mark_read(&mut self, ch: Id) -> Option<Id> {
        let last = self.channels.get(&ch)?.last_message_id?;
        let rs = self.read_states.entry(ch).or_default();
        if rs.last_read.is_some_and(|r| r >= last) && rs.mentions == 0 {
            return None;
        }
        rs.last_read = Some(last);
        rs.mentions = 0;
        Some(last)
    }

    /// Mark unread from `msg` (inclusive).
    pub fn mark_unread_from(&mut self, ch: Id, msg: Id) {
        let rs = self.read_states.entry(ch).or_default();
        rs.last_read = Some(Id(msg.0.saturating_sub(1)));
    }

    /// Does this message ping you (direct, @everyone/@here, or one of your roles)?
    pub fn mentions_me(&self, m: &Message) -> bool {
        let Some(me) = self.me_id() else { return false };
        if m.author.id == me || self.is_shunned(m.author.id) {
            return false;
        }
        let Some(gid) = m.guild_id else {
            return true; // every DM message counts, like Discord's badge
        };
        // (Server menu → Suppress @everyone and @here / All Role @mentions.)
        let settings = self.guild_notify.get(&gid);
        m.mentions.iter().any(|u| u.id == me)
            || (m.mention_everyone && !settings.is_some_and(|s| s.suppress_everyone))
            || (!settings.is_some_and(|s| s.suppress_roles) && self.my_roles.get(&gid).is_some_and(|r| m.mention_roles.iter().any(|id| r.contains(id))))
    }

    /// Did you block this person, or choose to ignore them?
    pub fn is_shunned(&self, user: Id) -> bool {
        self.relationships.get(&user).is_some_and(|r| r.kind == 2 || r.user_ignored)
    }

    /// Your notification level for a server (0 all, 1 @mentions, 2 nothing):
    /// the one you chose, else the server's own.
    pub fn guild_level(&self, gid: Id) -> u8 {
        self.notify_level.get(&gid).copied().or_else(|| self.guilds.get(&gid).and_then(|g| g.guild.default_message_notifications)).unwrap_or(0)
    }

    /// A channel and what it inherits from: itself, the channel a thread is
    /// in, the category.
    fn lineage(&self, ch: Id) -> impl Iterator<Item = Id> + '_ {
        std::iter::successors(Some(ch), |id| self.channels.get(id).and_then(|c| c.parent_id)).take(3)
    }

    /// The notification level that counts in a channel: its own, the
    /// category's, or the server's.
    pub fn effective_notify(&self, ch: Id) -> u8 {
        let own = self.lineage(ch).find_map(|id| self.channel_notify.get(&id).copied());
        own.or_else(|| self.channels.get(&ch).and_then(|c| c.guild_id).map(|g| self.guild_level(g))).unwrap_or(0)
    }

    /// Muted: the channel, the one a thread is in, or their category (not the server).
    pub fn is_muted(&self, ch: Id) -> bool {
        self.lineage(ch).any(|id| self.muted_channels.contains(&id))
    }

    /// Timed mutes that are over end here: Discord doesn't say so when it happens.
    pub fn expire_mutes(&mut self, now: chrono::DateTime<chrono::Utc>) {
        let over = |end: &str| chrono::DateTime::parse_from_rfc3339(end).is_ok_and(|e| e <= now);
        let channels: Vec<Id> = self.channel_mute_until.iter().filter(|(_, e)| over(e)).map(|(c, _)| *c).collect();
        for ch in channels {
            self.channel_mute_until.remove(&ch);
            self.muted_channels.remove(&ch);
        }
        for (gid, n) in self.guild_notify.iter_mut().filter(|(_, n)| n.mute_until.as_deref().is_some_and(over)) {
            n.mute_until = None;
            self.muted_guilds.remove(gid);
        }
    }

    /// Does this new message notify you (sound, desktop notification)?
    /// Discord's rules: never what you wrote, what was sent with @silent or
    /// only you can see; the level and mutes decide about the rest.
    pub fn should_alert(&self, m: &Message) -> bool {
        const SILENT: u64 = 1 << 12;
        const EPHEMERAL: u64 = 1 << 6;
        if Some(m.author.id) == self.me_id() || m.flags & (SILENT | EPHEMERAL) != 0 || self.is_shunned(m.author.id) {
            return false;
        }
        if self.is_muted(m.channel_id) || m.guild_id.is_some_and(|g| self.muted_guilds.contains(&g)) {
            return false;
        }
        if m.guild_id.is_none() {
            return true;
        }
        match self.effective_notify(m.channel_id) {
            // (A thread you aren't in doesn't tell you about every message.)
            0 => {
                let elsewhere = self.channels.get(&m.channel_id).is_some_and(|c| channel_kind::is_thread(c.kind) && !self.joined_threads.contains(&c.id));
                !elsewhere || self.mentions_me(m)
            }
            1 => self.mentions_me(m),
            _ => false,
        }
    }

    /// A message was deleted: if it was a mention you hadn't read, it no
    /// longer counts.
    pub fn ping_deleted(&mut self, m: &Message) {
        if !self.mentions_me(m) {
            return;
        }
        if let Some(rs) = self.read_states.get_mut(&m.channel_id).filter(|rs| rs.last_read.is_none_or(|r| m.id > r)) {
            rs.mentions = rs.mentions.saturating_sub(1);
        }
    }

    /// USER_UPDATE: your account changed (name, avatar…), here or elsewhere.
    pub fn user_update(&mut self, v: &Value) {
        let Ok(user) = User::deserialize(v) else { return };
        if self.me_id() == Some(user.id) {
            self.users.insert(user.id, user.clone());
            self.me = Some(user);
        }
    }

    /// GUILD_MEMBER_REMOVE: they left (or were removed).
    pub fn member_remove(&mut self, v: &Value) {
        if let (Some(gid), Some(user)) = (Id::from_value(&v["guild_id"]), Id::from_value(&v["user"]["id"])) {
            self.members.remove(&(gid, user));
            self.members_requested.remove(&(gid, user));
        }
    }

    pub fn message_ack(&mut self, v: &Value) {
        let Some(ch) = Id::from_value(&v["channel_id"]) else { return };
        let rs = self.read_states.entry(ch).or_default();
        let id = Id::from_value(&v["message_id"]);
        // Like Discord's ReadStateStore: only a manual ack ("Mark Unread",
        // here or on another device) moves the marker back. Otherwise an
        // ack's echo arriving after a newer one (RustCord's: acks go out while
        // messages keep coming) made a channel you were reading unread again.
        let manual = v["manual"].as_bool().unwrap_or(false);
        if !manual && id.is_some_and(|id| rs.last_read.is_some_and(|r| id < r)) {
            return;
        }
        rs.last_read = id.or(rs.last_read);
        rs.mentions = v["mention_count"].as_u64().unwrap_or(0) as u32;
    }

    pub fn apply_guild_settings(&mut self, s: &Value) {
        let Some(gid) = Id::from_value(&s["guild_id"]) else {
            // The private settings (no server): which DMs are pinned.
            for o in s["channel_overrides"].as_array().into_iter().flatten() {
                if let Some(ch) = Id::from_value(&o["channel_id"]) {
                    let flags = o["flags"].as_u64().unwrap_or(0);
                    self.dm_flags.insert(ch, flags);
                    if flags & DM_PINNED != 0 {
                        self.pinned_dms.insert(ch);
                    } else {
                        self.pinned_dms.remove(&ch);
                    }
                }
            }
            return;
        };
        if s["muted"].as_bool() == Some(true) {
            self.muted_guilds.insert(gid);
        } else {
            self.muted_guilds.remove(&gid);
        }
        if s["hide_muted_channels"].as_bool() == Some(true) {
            self.hide_muted.insert(gid);
        } else {
            self.hide_muted.remove(&gid);
        }
        match s["message_notifications"].as_u64() {
            Some(n @ 0..=2) => {
                self.notify_level.insert(gid, n as u8);
            }
            // 3: the server's default.
            Some(_) => {
                self.notify_level.remove(&gid);
            }
            None => {}
        }
        self.guild_notify.insert(
            gid,
            GuildNotify {
                suppress_everyone: s["suppress_everyone"].as_bool().unwrap_or(false),
                suppress_roles: s["suppress_roles"].as_bool().unwrap_or(false),
                highlights: s["notify_highlights"].as_u64().unwrap_or(0) as u8,
                mute_events: s["mute_scheduled_events"].as_bool().unwrap_or(false),
                mobile_push: s["mobile_push"].as_bool().unwrap_or(true),
                flags: s["flags"].as_u64().unwrap_or(0),
                mute_until: s["mute_config"]["end_time"].as_str().map(String::from),
            },
        );
        for o in s["channel_overrides"].as_array().into_iter().flatten() {
            if let Some(ch) = Id::from_value(&o["channel_id"]) {
                self.channel_flags.insert(ch, o["flags"].as_u64().unwrap_or(0));
                if o["muted"].as_bool() == Some(true) {
                    self.muted_channels.insert(ch);
                } else {
                    self.muted_channels.remove(&ch);
                }
                match o["mute_config"]["end_time"].as_str() {
                    Some(end) => self.channel_mute_until.insert(ch, end.to_string()),
                    None => self.channel_mute_until.remove(&ch),
                };
                match o["message_notifications"].as_u64() {
                    Some(n @ 0..=2) => {
                        self.channel_notify.insert(ch, n as u8);
                    }
                    _ => {
                        self.channel_notify.remove(&ch);
                    }
                }
            }
        }
    }

    // ---- member list & voice ----------------------------------------------

    /// The member list id for a guild channel.
    pub fn list_id_for(&self, channel: Id) -> Option<(Id, String)> {
        let c = self.channels.get(&channel)?;
        let gid = c.guild_id?;
        let everyone = self.guilds.get(&gid)?.guild.roles.iter().find(|r| r.id == gid).map(Role::permission_bits).unwrap_or(0);
        Some((gid, member_list_id(everyone, &c.permission_overwrites)))
    }

    /// GUILD_MEMBER_LIST_UPDATE: SYNC / INSERT / UPDATE / DELETE / INVALIDATE.
    pub fn member_list_update(&mut self, v: &Value) {
        let Some(gid) = Id::from_value(&v["guild_id"]) else { return };
        let Some(list_id) = v["id"].as_str() else { return };
        let mut fresh_presences = Vec::new();
        let list = self.member_lists.entry((gid, list_id.to_string())).or_default();
        if let Some(n) = v["member_count"].as_u64() {
            list.member_count = n as u32;
        }
        if let Some(n) = v["online_count"].as_u64() {
            list.online_count = n as u32;
        }
        if let Some(groups) = v["groups"].as_array() {
            list.group_counts = groups
                .iter()
                .filter_map(|g| {
                    let id = g["id"].as_str().map(String::from).or_else(|| Id::from_value(&g["id"]).map(|i| i.to_string()))?;
                    Some((id, g["count"].as_u64().unwrap_or(0) as u32))
                })
                .collect();
        }
        // A list has a row per member and per group heading; an index past
        // that (plus slack for counts that lag behind) is not one to grow to.
        let max_len = list.member_count as usize + list.group_counts.len() + 1024;
        let index = |v: &Value| v.as_u64().map_or(0, |n| n.min(max_len as u64) as usize);
        for op in v["ops"].as_array().into_iter().flatten() {
            match op["op"].as_str().unwrap_or("") {
                "SYNC" => {
                    let start = index(&op["range"][0]);
                    for (i, item) in op["items"].as_array().into_iter().flatten().enumerate() {
                        let idx = start + i;
                        if idx >= max_len {
                            break;
                        }
                        if list.items.len() <= idx {
                            list.items.resize(idx + 1, None);
                        }
                        list.items[idx] = parse_list_item(item);
                    }
                }
                "INSERT" => {
                    let idx = index(&op["index"]).min(list.items.len());
                    list.items.insert(idx, parse_list_item(&op["item"]));
                }
                "UPDATE" => {
                    let idx = index(&op["index"]);
                    if idx >= max_len {
                        continue;
                    }
                    if list.items.len() <= idx {
                        list.items.resize(idx + 1, None);
                    }
                    list.items[idx] = parse_list_item(&op["item"]);
                }
                "DELETE" => {
                    let idx = index(&op["index"]);
                    if idx < list.items.len() {
                        list.items.remove(idx);
                    }
                }
                "INVALIDATE" => {
                    let (a, b) = (index(&op["range"][0]), index(&op["range"][1]));
                    for slot in list.items.iter_mut().take(b.saturating_add(1)).skip(a) {
                        *slot = None;
                    }
                }
                _ => {}
            }
        }
        // Keep the shared presence/user/member caches warm from the list.
        let mut fresh_members = Vec::new();
        for item in list.items.iter().flatten() {
            if let ListItem::Member { user, presence, nick, roles, styles, .. } = item {
                fresh_presences.push((user.clone(), presence.clone()));
                fresh_members.push((user.id, nick.clone(), roles.clone(), styles.clone()));
            }
        }
        for (u, p) in fresh_presences {
            // People RustCord already tracks get live PRESENCE_UPDATEs; the list's
            // copy is this server's view and mustn't replace theirs.
            if !self.presence_ts.contains_key(&u.id) && (p.status != "offline" || self.presences.contains_key(&u.id)) {
                self.presences.insert(u.id, p);
            }
            self.users.entry(u.id).or_insert(u);
        }
        for (uid, nick, roles, styles) in fresh_members {
            let info = self.members.entry((gid, uid)).or_default();
            (info.nick, info.roles, info.styles) = (nick, roles, styles);
        }
    }

    /// Remember a member object (`{user, nick, roles}`) from any event.
    pub fn remember_member(&mut self, guild: Id, m: &Value) {
        let Some(uid) = Id::from_value(&m["user"]["id"]).or_else(|| Id::from_value(&m["user_id"])) else { return };
        let info = self.members.entry((guild, uid)).or_default();
        info.nick = m["nick"].as_str().map(String::from);
        info.roles = ids(&m["roles"]);
        info.styles = member_styles(m);
        // (Left out of most events.)
        info.pending = m["pending"].as_bool().unwrap_or(info.pending);
        info.flags = m["flags"].as_u64().unwrap_or(info.flags);
    }

    /// The display name style `user` set for `guild`, when they set one.
    pub fn member_style(&self, guild: Option<Id>, user: Id) -> Option<&DisplayNameStyle> {
        self.members.get(&(guild?, user))?.styles.as_ref()
    }

    /// Authors in a server's messages RustCord has no member info for yet.
    pub fn unknown_members(&self, guild: Id, msgs: &[Message]) -> Vec<Id> {
        let mut out: Vec<Id> = msgs
            .iter()
            .filter(|m| m.member.is_none() && !m.author.bot && !self.members.contains_key(&(guild, m.author.id)))
            .map(|m| m.author.id)
            .collect();
        out.sort();
        out.dedup();
        out.retain(|u| !self.members_requested.contains(&(guild, *u)));
        out
    }

    /// The voice channel `user` is in (in servers you share), if any.
    pub fn voice_channel_of(&self, user: Id) -> Option<Id> {
        self.voice.iter().find(|(_, users)| users.contains(&user)).map(|(c, _)| *c)
    }

    /// A voice state (READY, READY_SUPPLEMENTAL or VOICE_STATE_UPDATE):
    /// where someone is, and their mute / deafen / stream / camera flags.
    pub fn voice_state_update(&mut self, v: &Value) {
        let Some(user) = Id::from_value(&v["user_id"]) else { return };
        let channel = Id::from_value(&v["channel_id"]);
        let already_there = channel.is_some_and(|c| self.voice.get(&c).is_some_and(|l| l.contains(&user)));
        if !already_there {
            for list in self.voice.values_mut() {
                list.retain(|u| *u != user);
            }
            self.voice.retain(|_, l| !l.is_empty());
            if let Some(ch) = channel {
                self.voice.entry(ch).or_default().push(user);
            }
        }
        match channel {
            Some(_) => {
                let flag = |k: &str| v[k].as_bool().unwrap_or(false);
                self.voice_flags.insert(
                    user,
                    VoiceFlags {
                        muted: flag("self_mute") || flag("mute"),
                        deafened: flag("self_deaf") || flag("deaf"),
                        server_muted: flag("mute") || flag("deaf"),
                        server_mute: flag("mute"),
                        server_deaf: flag("deaf"),
                        streaming: flag("self_stream"),
                        video: flag("self_video"),
                        audience: flag("suppress"),
                        hand: v["request_to_speak_timestamp"].is_string(),
                    },
                );
            }
            None => {
                self.voice_flags.remove(&user);
            }
        }
        let member = &v["member"];
        if let Ok(m) = User::deserialize(&member["user"]) {
            if !m.username.is_empty() {
                if let Some(g) = Id::from_value(&v["guild_id"]) {
                    self.remember_member(g, member);
                }
                self.users.insert(m.id, m);
            }
        }
    }

    /// People in voice channels of `guild` RustCord has no user / member info for.
    pub fn unknown_voice_members(&self, guild: Id) -> Vec<Id> {
        let gs = match self.guilds.get(&guild) {
            Some(gs) => gs,
            None => return Vec::new(),
        };
        let mut out: Vec<Id> = gs
            .channels
            .iter()
            .filter_map(|c| self.voice.get(c))
            .flatten()
            .copied()
            .filter(|u| (!self.users.contains_key(u) || !self.members.contains_key(&(guild, *u))) && !self.members_requested.contains(&(guild, *u)))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    // ---- presence & friends -----------------------------------------------

    /// A PRESENCE_UPDATE, or one entry of READY_SUPPLEMENTAL's presences.
    pub fn presence_update(&mut self, v: &Value) {
        if let Ok(u) = User::deserialize(&v["user"]) {
            if !u.username.is_empty() && Some(u.id) != self.me_id() {
                self.users.insert(u.id, u);
            }
        }
        self.put_presence(v);
    }

    /// Someone has a presence per shared server plus one as a friend, and
    /// they can differ (a server can hide activities). Discord shows the most
    /// recently processed copy and, on a tie, the first one it got — servers
    /// come before friends. (Checked against the web client.)
    fn put_presence(&mut self, v: &Value) {
        let Some((id, p)) = parse_presence(v) else { return };
        if Some(id) == self.me_id() {
            return;
        }
        let old = self.presence_ts.get(&id).copied();
        let ts = match v["processed_at_timestamp"].as_u64() {
            Some(ts) if old.is_some_and(|old| ts <= old) => return,
            Some(ts) => ts,
            // Unstamped: it's live, so it applies (keeping the last stamp).
            None => old.unwrap_or(0),
        };
        self.presence_ts.insert(id, ts);
        self.presences.insert(id, p);
    }

    /// Authoritatively update your own local presence in the store from the
    /// op 3 payload we just sent to Discord (since Discord does not always echo
    /// your own PRESENCE_UPDATE back to the same gateway session).
    pub fn set_own_presence(&mut self, payload: &Value) {
        let Some(me) = self.me_id() else { return };
        let status = payload["status"].as_str().unwrap_or(&self.my_status).to_string();
        let activities: Vec<discord::model::Activity> = payload["activities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| discord::model::Activity::deserialize(a).ok())
            .collect();
        self.presences.insert(
            me,
            discord::model::Presence {
                status,
                activities,
                client_status: Default::default(),
            },
        );
    }

    /// `status_of`, but "mobile" when they're online only on their phone
    /// (what the status dot draws).
    pub fn dot_status(&self, user: Id) -> &str {
        match self.presences.get(&user) {
            Some(p) if Some(user) != self.me_id() && p.on_mobile() => "mobile",
            _ => self.status_of(user),
        }
    }

    pub fn status_of(&self, user: Id) -> &str {
        if Some(user) == self.me_id() {
            return if self.my_status == "invisible" { "offline" } else { &self.my_status };
        }
        self.presences.get(&user).map_or("offline", |p| p.status.as_str())
    }

    /// RELATIONSHIP_ADD / RELATIONSHIP_UPDATE. An update replaces the
    /// nickname (one it lacks is gone, as in Discord's store); the user,
    /// `since` and `user_ignored` it leaves out stay as they were.
    pub fn relationship_add(&mut self, v: &Value) {
        if let Ok(mut rel) = Relationship::deserialize(v) {
            if let Some(u) = &rel.user {
                self.users.insert(u.id, u.clone());
            }
            if let Some(old) = self.relationships.get(&rel.id) {
                if rel.user.is_none() {
                    rel.user = old.user.clone();
                }
                if v.get("since").is_none() {
                    rel.since = old.since.clone();
                }
                if v.get("user_ignored").is_none() {
                    rel.user_ignored = old.user_ignored;
                }
            }
            self.relationships.insert(rel.id, rel);
        }
    }

    pub fn relationship_remove(&mut self, v: &Value) {
        if let Some(id) = Id::from_value(&v["id"]) {
            self.relationships.remove(&id);
        }
    }

    /// The servers with someone in one of their voice channels (for the
    /// rail, which asks once a frame rather than once per server).
    pub fn guilds_in_voice(&self) -> std::collections::HashSet<Id> {
        self.voice.iter().filter(|(_, users)| !users.is_empty()).filter_map(|(c, _)| self.channels.get(c)?.guild_id).collect()
    }

    /// Who is in a server's voice and stage channels, for its rail tooltip:
    /// (on stage, in voice, streaming), channels in list order. Like
    /// Discord's tooltip, someone streaming is counted only as streaming.
    pub fn voice_channel_status_update(&mut self, d: &Value) {
        let Some(cid) = Id::from_value(&d["id"]) else { return };
        let status = d["status"].as_str().map(str::trim).unwrap_or("");
        if status.is_empty() {
            self.voice_channel_status.remove(&cid);
            if let Some(ch) = self.channels.get_mut(&cid) {
                ch.status = None;
            }
        } else {
            self.voice_channel_status.insert(cid, status.to_string());
            if let Some(ch) = self.channels.get_mut(&cid) {
                ch.status = Some(status.to_string());
            }
        }
    }

    pub fn channel_status(&self, cid: Id) -> Option<&str> {
        self.voice_channel_status
            .get(&cid)
            .map(String::as_str)
            .or_else(|| self.channels.get(&cid).and_then(|c| c.status.as_deref()))
            .filter(|s| !s.trim().is_empty())
    }

    pub fn guild_voice_users(&self, guild: Id) -> GuildVoiceUsers {
        let mut channels: Vec<&Channel> = self
            .voice
            .iter()
            .filter(|(_, users)| !users.is_empty())
            .filter_map(|(c, _)| self.channels.get(c))
            .filter(|c| c.guild_id == Some(guild))
            .collect();
        channels.sort_by_key(|c| (c.position, c.id));
        let mut out = GuildVoiceUsers::default();
        for c in channels {
            for &u in self.voice.get(&c.id).into_iter().flatten() {
                if self.voice_flags.get(&u).is_some_and(|f| f.streaming) {
                    out.streaming.push(u);
                } else if c.kind == channel_kind::GUILD_STAGE_VOICE {
                    out.stage.push(u);
                } else {
                    out.voice.push(u);
                }
            }
        }
        out
    }

    pub fn incoming_requests(&self) -> usize {
        self.relationships.values().filter(|r| r.kind == 3).count()
    }

    pub fn sessions_replace(&mut self, v: &Value) {
        let list = v.as_array();
        let all = list.and_then(|a| a.iter().find(|s| s["session_id"] == "all")).or_else(|| list.and_then(|a| a.first()));
        if let Some(st) = all.and_then(|s| s["status"].as_str()) {
            self.my_status = st.to_string();
        }
    }

    // ---- messages ---------------------------------------------------------

    /// Note that `channel` is being viewed, and keep the number of channels
    /// held in memory bounded by dropping the least recently viewed ones
    /// (their newest page stays on disk). Channels with unsent messages or
    /// with MessageLogger history are kept.
    pub fn touch_messages(&mut self, channel: Id) {
        let now = Instant::now();
        self.messages.entry(channel).or_default().viewed = Some(now);
        if self.messages.len() <= MAX_LOADED_CHANNELS {
            return;
        }
        let keep = |m: &Message| m.meta.pending || m.meta.failed || m.meta.deleted || !m.meta.edit_history.is_empty();
        let mut victims: Vec<(Instant, Id)> = self
            .messages
            .iter()
            .filter(|(id, cm)| **id != channel && !cm.loading && !cm.list.iter().any(keep))
            .map(|(id, cm)| (cm.viewed.unwrap_or(now), *id))
            .collect();
        victims.sort();
        for (_, id) in victims.into_iter().take(self.messages.len() - MAX_LOADED_CHANNELS) {
            self.messages.remove(&id);
        }
    }

    pub fn message(&self, channel: Id, id: Id) -> Option<&Message> {
        let list = &self.messages.get(&channel)?.list;
        list.binary_search_by_key(&id, |m| m.id).ok().map(|i| &list[i])
    }

    pub fn message_mut(&mut self, channel: Id, id: Id) -> Option<&mut Message> {
        let list = &mut self.messages.get_mut(&channel)?.list;
        let i = list.binary_search_by_key(&id, |m| m.id).ok()?;
        Some(&mut list[i])
    }

    pub fn remove_message(&mut self, channel: Id, id: Id) {
        if let Some(cm) = self.messages.get_mut(&channel) {
            cm.list.retain(|m| m.id != id);
        }
    }

    /// Insert a live message. Ignored (returns false) if the channel's history
    /// hasn't been loaded yet, so RustCord never shows a channel with a gap.
    pub fn insert_message(&mut self, m: Message) -> bool {
        // Messages from channels that aren't open are dropped (and their
        // authors not remembered): on a big account that's most traffic.
        let Some(cm) = self.messages.get_mut(&m.channel_id).filter(|cm| cm.loaded || cm.loading) else { return false };
        if cm.loading {
            cm.arrived.push(m.id);
        }
        self.users.insert(m.author.id, m.author.clone());
        // Replace RustCord's optimistic copy when the gateway echoes it back.
        if let Some(nonce) = m.nonce_string() {
            cm.list.retain(|x| !(x.meta.pending && x.nonce_string().as_deref() == Some(nonce.as_str())));
        }
        match cm.list.binary_search_by_key(&m.id, |x| x.id) {
            Ok(i) => cm.list[i] = m,
            Err(i) => cm.list.insert(i, m),
        }
        // Bounded, but today's messages always stay.
        if cm.list.len() > MAX_MESSAGES_PER_CHANNEL {
            let today = today_start_id();
            let older = cm.list.iter().take_while(|m| m.id < today).count();
            let extra = (cm.list.len() - MAX_MESSAGES_PER_CHANNEL).min(older);
            if extra > 0 {
                cm.list.drain(..extra);
                cm.has_more = true;
            }
        }
        true
    }

    /// The thread started from a message: what's known of it now, else what
    /// the message came with (a closed thread isn't in the channel list).
    pub fn thread_of(&self, m: &Message) -> Option<ThreadCard<'_>> {
        // (A thread has the id of the message it was started from.)
        (m.flags & message_flags::HAS_THREAD != 0).then(|| self.thread_card(m.id, m.thread.as_deref()))
    }

    pub fn thread_card(&self, id: Id, sent_with: Option<&Channel>) -> ThreadCard<'_> {
        let known = self.channels.get(&id).or(sent_with);
        let last = self.messages.get(&id).and_then(|cm| cm.list.last());
        ThreadCard {
            id,
            name: known.map(Self::channel_label).unwrap_or_else(|| "a thread".into()),
            messages: known.and_then(|c| c.message_count),
            last,
            active: last.map(|m| m.id).max(known.and_then(|c| c.last_message_id)).unwrap_or(id).timestamp_ms(),
        }
    }

    /// A message came in: the channel's newest, and one more in a thread.
    pub fn message_arrived(&mut self, channel: Id, msg: Id) {
        let Some(c) = self.channels.get_mut(&channel) else { return };
        c.last_message_id = Some(msg);
        if channel_kind::is_thread(c.kind) {
            c.message_count = Some(c.message_count.unwrap_or(0) + 1);
        }
    }

    /// Merge a REST page (newest-first) into the cache.
    pub fn add_history(&mut self, channel: Id, before: Option<Id>, msgs: Vec<Message>) {
        for m in &msgs {
            self.users.insert(m.author.id, m.author.clone());
        }
        let cm = self.messages.entry(channel).or_default();
        // The disk-cached page is replaced by the real one (it may have
        // messages deleted since).
        if before.is_none() && cm.from_cache {
            let arrived = std::mem::take(&mut cm.arrived);
            cm.list.retain(|m| m.meta.pending || arrived.contains(&m.id));
            cm.from_cache = false;
            cm.loaded = false;
        }
        if before.is_some() || !cm.loaded {
            cm.has_more = msgs.len() >= 50;
        }
        cm.loaded = true;
        cm.loading = false;
        cm.stale = false;
        cm.error = None;
        cm.arrived.clear();
        for m in msgs {
            match cm.list.binary_search_by_key(&m.id, |x| x.id) {
                // Keep local plugin state (MessageLogger history) on refetch.
                Ok(i) => {
                    let meta = std::mem::take(&mut cm.list[i].meta);
                    cm.list[i] = m;
                    cm.list[i].meta = meta;
                }
                Err(i) => cm.list.insert(i, m),
            }
        }
    }

    /// Name colour from the highest coloured role, like Discord.
    pub fn role_color(&self, guild: Option<Id>, roles: &[Id]) -> Option<u32> {
        let g = self.guilds.get(&guild?)?;
        g.guild
            .roles
            .iter()
            .filter(|r| r.color != 0 && roles.contains(&r.id))
            .max_by_key(|r| r.position)
            .map(|r| crate::ui::custom_color(r.color))
    }

    /// Role icon (image or Unicode emoji) of the highest role that has one.
    pub fn role_icon(&self, guild: Option<Id>, roles: &[Id]) -> Option<String> {
        let g = self.guilds.get(&guild?)?;
        let role = g
            .guild
            .roles
            .iter()
            .filter(|r| roles.contains(&r.id) && (r.icon.is_some() || r.unicode_emoji.is_some()))
            .max_by_key(|r| r.position)?;
        role.icon_url()
            .or_else(|| role.unicode_emoji.as_deref().map(crate::emoji::twemoji_url))
    }

    // ---- reactions --------------------------------------------------------

    pub fn reaction_event(&mut self, event: &str, v: &Value) {
        let (Some(ch), Some(mid)) = (Id::from_value(&v["channel_id"]), Id::from_value(&v["message_id"])) else { return };
        let mine = self.me_id().is_some() && Id::from_value(&v["user_id"]) == self.me_id();
        let emoji = ReactionEmoji::deserialize(&v["emoji"]).unwrap_or_default();
        // A super reaction (it glows, and is yours apart from a normal one).
        let burst = v["type"].as_u64() == Some(1) || v["burst"].as_bool() == Some(true);
        let colors = || Vec::<String>::deserialize(&v["burst_colors"]).unwrap_or_default();
        let Some(m) = self.message_mut(ch, mid) else { return };
        let pos = m.reactions.iter().position(|r| r.emoji.same(&emoji));
        match (event, pos) {
            ("MESSAGE_REACTION_ADD", Some(i)) => {
                let r = &mut m.reactions[i];
                let own = if burst { &mut r.me_burst } else { &mut r.me };
                if mine && std::mem::replace(own, true) {
                    return;
                }
                r.count += 1;
                if burst {
                    r.count_details.burst += 1;
                    r.burst_colors = colors();
                }
            }
            ("MESSAGE_REACTION_ADD", None) => m.reactions.push(Reaction {
                count: 1,
                me: mine && !burst,
                me_burst: mine && burst,
                count_details: discord::model::ReactionCounts { burst: burst.into() },
                burst_colors: if burst { colors() } else { Vec::new() },
                emoji,
            }),
            ("MESSAGE_REACTION_REMOVE", Some(i)) => {
                let r = &mut m.reactions[i];
                let own = if burst { &mut r.me_burst } else { &mut r.me };
                if mine && !std::mem::replace(own, false) {
                    return;
                }
                r.count = r.count.saturating_sub(1);
                if burst {
                    r.count_details.burst = r.count_details.burst.saturating_sub(1);
                }
                if r.count == 0 {
                    m.reactions.remove(i);
                }
            }
            ("MESSAGE_REACTION_REMOVE_ALL", _) => m.reactions.clear(),
            ("MESSAGE_REACTION_REMOVE_EMOJI", Some(i)) => {
                m.reactions.remove(i);
            }
            _ => {}
        }
    }

    // ---- typing -----------------------------------------------------------

    pub fn typing_start(&mut self, v: &Value) {
        let (Some(ch), Some(user)) = (Id::from_value(&v["channel_id"]), Id::from_value(&v["user_id"])) else { return };
        if Some(user) == self.me_id() {
            return;
        }
        let friend_nick = self.is_dm_channel(ch).then(|| self.friend_nickname(user)).flatten();
        let name = v["member"]["nick"]
            .as_str()
            .or(friend_nick)
            .or_else(|| v["member"]["user"]["global_name"].as_str())
            .or_else(|| v["member"]["user"]["username"].as_str())
            .map(String::from)
            .or_else(|| self.users.get(&user).map(|u| u.display_name().to_string()))
            .unwrap_or_else(|| "Someone".into());
        let list = self.typing.entry(ch).or_default();
        list.retain(|t| t.user != user);
        list.push(Typist { user, name, since: Instant::now() });
    }

    pub fn typing_stop(&mut self, channel: Id, user: Id) {
        if let Some(list) = self.typing.get_mut(&channel) {
            list.retain(|t| t.user != user);
        }
    }

    pub fn typing_names(&self, channel: Id) -> Vec<String> {
        self.typing
            .get(&channel)
            .map(|l| {
                l.iter()
                    .filter(|t| t.since.elapsed() < TYPING_TIMEOUT)
                    .map(|t| t.name.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rows(store: &Store, gid: Id) -> Vec<String> {
        store
            .channel_rows(gid)
            .into_iter()
            .map(|r| match r {
                ChannelRow::Category { name, .. } => format!("[{name}]"),
                ChannelRow::Channel { name, .. } => name,
                ChannelRow::Thread { name, last, .. } => format!("  {name}{}", if last { " (last)" } else { "" }),
            })
            .collect()
    }

    #[test]
    fn super_reactions_are_counted_apart() {
        let mut store = Store::default();
        store.me = Some(User { id: Id(1), ..Default::default() });
        store.messages.entry(Id(9)).or_default().list.push(Message { id: Id(5), channel_id: Id(9), ..Default::default() });
        let event = |user: &str, kind: u8| json!({ "channel_id": "9", "message_id": "5", "user_id": user, "emoji": { "name": "🔥" }, "type": kind, "burst_colors": if kind == 1 { json!(["#ff0000"]) } else { json!([]) } });
        store.reaction_event("MESSAGE_REACTION_ADD", &event("2", 0));
        store.reaction_event("MESSAGE_REACTION_ADD", &event("1", 1));
        let r = store.message(Id(9), Id(5)).unwrap().reactions[0].clone();
        assert_eq!((r.count, r.count_details.burst, r.me, r.me_burst), (2, 1, false, true));
        assert_eq!(r.burst_colors, ["#ff0000"]);
        // The same emoji again, as a normal one, is another reaction of yours.
        store.reaction_event("MESSAGE_REACTION_ADD", &event("1", 0));
        store.reaction_event("MESSAGE_REACTION_ADD", &event("1", 0)); // (the echo)
        store.reaction_event("MESSAGE_REACTION_REMOVE", &event("1", 1));
        let r = store.message(Id(9), Id(5)).unwrap().reactions[0].clone();
        assert_eq!((r.count, r.count_details.burst, r.me, r.me_burst), (2, 0, true, false));
    }

    #[test]
    fn messages_that_come_while_the_page_loads_are_kept() {
        let said = |id: u64| Message { id: Id(id), channel_id: Id(9), ..Default::default() };
        let ids = |s: &Store| s.messages[&Id(9)].list.iter().map(|m| m.id.0).collect::<Vec<_>>();
        // The first page was asked for, and somebody writes before it's here.
        let mut store = Store::default();
        store.messages.entry(Id(9)).or_default().loading = true;
        store.insert_message(said(12));
        store.add_history(Id(9), None, vec![said(11), said(10)]);
        assert_eq!(ids(&store), [10, 11, 12]);
        // The same above the page saved on disk, which the fresh one replaces
        // (11 was deleted since).
        let mut store = Store::default();
        *store.messages.entry(Id(9)).or_default() = ChannelMessages { list: vec![said(10), said(11)], loaded: true, from_cache: true, loading: true, ..Default::default() };
        store.insert_message(said(12));
        store.add_history(Id(9), None, vec![said(10)]);
        assert_eq!(ids(&store), [10, 12]);
        // A channel that was never opened keeps nothing.
        assert!(!store.insert_message(Message { channel_id: Id(8), ..said(13) }));
    }

    #[test]
    fn a_message_leads_to_the_thread_started_from_it() {
        let mut store = Store::default();
        let started = |flags: u64| Message { id: Id(5), channel_id: Id(9), flags, ..Default::default() };
        assert!(store.thread_of(&started(0)).is_none());
        // Closed long ago: the message says what it's called.
        let mut m = started(message_flags::HAS_THREAD);
        assert_eq!(store.thread_of(&m).map(|t| (t.id, t.name, t.messages)), Some((Id(5), "a thread".into(), None)));
        m.apply_partial(&json!({ "thread": { "id": "5", "type": 11, "name": "Meetup", "message_count": 3 } }));
        assert_eq!(store.thread_of(&m).map(|t| (t.id, t.name, t.messages)), Some((Id(5), "Meetup".into(), Some(3))));
        // One that's going on changes under it.
        store.upsert_channel(&json!({ "id": "5", "type": 11, "guild_id": "1", "parent_id": "9", "name": "Meetup, moved", "message_count": 4 }));
        store.messages.entry(Id(5)).or_default().loaded = true;
        store.insert_message(Message { id: Id(7), channel_id: Id(5), content: "hi".into(), ..Default::default() });
        let t = store.thread_of(&m).unwrap();
        assert_eq!((t.name.as_str(), t.messages, t.last.map(|m| m.id)), ("Meetup, moved", Some(4), Some(Id(7))));
        store.message_arrived(Id(5), Id(8));
        assert_eq!(store.thread_of(&m).unwrap().messages, Some(5));
        assert_eq!(store.channels[&Id(5)].last_message_id, Some(Id(8)));
    }

    #[test]
    fn rules_wait_until_you_agree() {
        let mut store = Store::default();
        store.me = Some(User { id: Id(1), ..Default::default() });
        store.upsert_guild(&json!({ "id": "500", "name": "S", "channels": [] }));
        assert!(!store.rules_waiting(Id(500)), "nothing known: no");
        store.remember_member(Id(500), &json!({ "user": { "id": "1" }, "roles": [], "pending": true, "flags": 8 }));
        assert!(store.rules_waiting(Id(500)));
        store.remember_member(Id(500), &json!({ "user": { "id": "1" }, "roles": [], "pending": false, "flags": 10 }));
        assert!(!store.rules_waiting(Id(500)));
        assert_eq!(store.members[&(Id(500), Id(1))].flags, 10);
        // An event that says nothing about it changes nothing.
        store.remember_member(Id(500), &json!({ "user": { "id": "1" }, "roles": [], "pending": true }));
        store.remember_member(Id(500), &json!({ "user": { "id": "1" }, "roles": ["9"] }));
        assert!(store.rules_waiting(Id(500)));
        assert_eq!(store.members[&(Id(500), Id(1))].flags, 10);
    }

    #[test]
    fn following_channels_and_categories() {
        let mut store = Store::default();
        store.upsert_guild(&json!({ "id": "500", "name": "S", "channels": [
            { "id": "20", "type": 4, "name": "cat" },
            { "id": "21", "type": 0, "name": "a", "parent_id": "20" },
            { "id": "22", "type": 0, "name": "b", "parent_id": "20" },
            { "id": "23", "type": 0, "name": "c" },
        ] }));
        const ON: u64 = GuildNotify::CHANNEL_OPT_IN;
        let set = |store: &mut Store, target: u64, on: bool| {
            let mut changes = store.follow_changes(Id(500), Id(target), on);
            changes.sort();
            store.channel_flags.extend(changes.iter().copied());
            changes
        };
        // (Other flags stay as they are.)
        store.channel_flags.insert(Id(23), 1);
        assert_eq!(set(&mut store, 23, true), [(Id(23), ON | 1)]);
        assert_eq!(set(&mut store, 20, true), [(Id(20), ON)]);
        assert!(store.follows(Id(21)) && store.follows(Id(22)) && store.follows(Id(23)));
        // One left out of a followed category: the category goes, the rest stay.
        assert_eq!(set(&mut store, 21, false), [(Id(20), 0), (Id(22), ON)]);
        assert!(!store.follows(Id(21)) && store.follows(Id(22)));
        // The category off: its channels too.
        assert_eq!(set(&mut store, 20, false), [(Id(22), 0)]);
        assert!(!store.follows(Id(22)));
        // Nothing to do.
        assert_eq!(set(&mut store, 23, true), []);
    }

    #[test]
    fn unread_channels_come_mentions_first_then_newest() {
        let mut store = Store::default();
        store.me = Some(User { id: Id(1), ..Default::default() });
        store.upsert_guild(&json!({ "id": "500", "name": "S", "owner_id": "1", "channels": [
            { "id": "10", "type": 0, "name": "old", "last_message_id": "100" },
            { "id": "11", "type": 0, "name": "new", "last_message_id": "300" },
            { "id": "12", "type": 0, "name": "read", "last_message_id": "400" },
            { "id": "13", "type": 0, "name": "muted", "last_message_id": "500" },
            { "id": "14", "type": 0, "name": "mentioned", "last_message_id": "50" },
        ] }));
        store.read_states.insert(Id(12), ReadState { last_read: Some(Id(400)), ..Default::default() });
        store.read_states.insert(Id(14), ReadState { last_read: Some(Id(40)), mentions: 2, ..Default::default() });
        store.muted_channels.insert(Id(13));
        assert_eq!(store.unread_channels(), [Id(14), Id(11), Id(10)]);
        // A muted server says nothing, but for mentions.
        store.muted_guilds.insert(Id(500));
        assert_eq!(store.unread_channels(), [Id(14)]);
    }

    #[test]
    fn a_locked_thread_is_for_moderators() {
        let mut store = Store::default();
        store.me = Some(User { id: Id(1), ..Default::default() });
        let guild = |perms: u64| json!({ "id": "3", "name": "S", "owner_id": "2", "roles": [{ "id": "3", "name": "@everyone", "permissions": perms.to_string() }], "members": [{ "user": { "id": "1" }, "roles": [] }] });
        let locked = json!({ "id": "20", "type": 11, "guild_id": "3", "thread_metadata": { "locked": true } });
        for (perms, may) in [(1 << 38, false), (1 << 38 | permissions::MANAGE_THREADS, true)] {
            store.guilds.insert(Id(3), GuildState { guild: Guild::deserialize(guild(perms)).unwrap(), channels: Vec::new() });
            store.my_roles.insert(Id(3), Default::default());
            store.upsert_channel(&locked);
            assert_eq!(store.can_send(&store.channels[&Id(20)]), may);
        }
    }

    #[test]
    fn a_threads_own_notification_settings_count() {
        let mut store = Store::default();
        store.upsert_channel(&json!({ "id": "20", "type": 11, "guild_id": "3", "parent_id": "2" }));
        store.thread_member(&json!({ "id": "20", "flags": 1 | 2, "muted": false }));
        assert!(store.joined_threads.contains(&Id(20)));
        assert_eq!(store.effective_notify(Id(20)), 0);
        store.thread_member(&json!({ "id": "20", "flags": 8, "muted": true, "mute_config": { "end_time": "2030-01-01T00:00:00Z" } }));
        assert_eq!(store.effective_notify(Id(20)), 2);
        assert!(store.is_muted(Id(20)));
        assert!(store.channel_mute_until.contains_key(&Id(20)));
        // Back to the channel's.
        store.thread_member(&json!({ "id": "20", "flags": 1, "muted": false, "mute_config": null }));
        assert!(!store.is_muted(Id(20)) && !store.channel_notify.contains_key(&Id(20)));
    }

    /// Opening a server by itself never lands in a channel you can't see:
    /// with your roles unknown, locked channels are skipped; once known, a
    /// locked channel your role is let into counts again.
    #[test]
    fn a_server_opens_in_a_channel_you_can_see() {
        let mut store = Store::default();
        store.me = Some(discord::model::User { id: Id(1), ..Default::default() });
        let view = permissions::VIEW_CHANNEL.to_string();
        let gid = store
            .upsert_guild(&json!({
                "id": "500", "name": "Server",
                "roles": [
                    { "id": "500", "name": "@everyone", "permissions": view, "position": 0 },
                    { "id": "600", "name": "Mods", "permissions": "0", "position": 1 },
                ],
                "channels": [
                    { "id": "10", "type": 0, "name": "mod-chat", "position": 0,
                      "permission_overwrites": [
                          { "id": "500", "type": 0, "allow": "0", "deny": view },
                          { "id": "600", "type": 0, "allow": view, "deny": "0" },
                      ] },
                    { "id": "11", "type": 0, "name": "general", "position": 1 },
                ],
            }))
            .unwrap();
        assert_eq!(store.first_text_channel(Some(gid)), Some(Id(11)), "roles unknown: the locked room is skipped");
        store.my_roles.insert(gid, vec![]);
        assert_eq!(store.first_text_channel(Some(gid)), Some(Id(11)));
        assert!(!store.can_open_unasked(Id(10)));
        store.my_roles.insert(gid, vec![Id(600)]);
        assert!(store.can_open_unasked(Id(10)), "a moderator may be put back in it");
    }

    /// A friend nickname names them in DMs and group DMs (channel names,
    /// authors, typing) and never in a server, where the server nickname rules.
    #[test]
    fn friend_nicknames_show_only_in_dms() {
        let mut store = Store::default();
        store.me = Some(discord::model::User { id: Id(1), ..Default::default() });
        store.relationship_add(&json!({ "id": "2", "type": 1, "nickname": "Bestie", "user": { "id": "2", "username": "pat", "global_name": "Pat" } }));
        store.relationship_add(&json!({ "id": "3", "type": 1, "nickname": null, "user": { "id": "3", "username": "sam" } }));
        store.add_private_channel(&json!({ "id": "100", "type": 1, "recipient_ids": ["2"] }));
        store.add_private_channel(&json!({ "id": "101", "type": 3, "recipient_ids": ["2", "3"] }));
        let gid = store
            .upsert_guild(&json!({ "id": "500", "name": "Server", "channels": [{ "id": "10", "type": 0, "name": "general", "position": 0 }] }))
            .unwrap();
        let pat = store.users[&Id(2)].clone();

        assert_eq!(store.channel_name(Id(100)), "Bestie");
        assert_eq!(store.channel_name(Id(101)), "Bestie, sam");
        assert_eq!(Store::channel_label(&store.channels[&Id(100)]), "Pat", "the plain label ignores nicknames");
        assert_eq!(store.name_in(None, Some(Id(100)), &pat), "Bestie");
        assert_eq!(store.name_in(Some(gid), Some(Id(10)), &pat), "Pat", "not in a server");
        store.typing_start(&json!({ "channel_id": "100", "user_id": "2" }));
        store.typing_start(&json!({ "channel_id": "10", "user_id": "2", "member": { "user": { "id": "2", "username": "pat", "global_name": "Pat" } } }));
        assert_eq!(store.typing_names(Id(100)), ["Bestie"]);
        assert_eq!(store.typing_names(Id(10)), ["Pat"]);

        // RELATIONSHIP_UPDATE carries no user: the nickname goes, the user stays.
        store.relationship_add(&json!({ "id": "2", "type": 1, "nickname": null }));
        assert_eq!(store.channel_name(Id(100)), "Pat");
        assert!(store.relationships[&Id(2)].user.is_some());
    }

    /// "Add Reaction" follows Discord's rule: DMs yes (not Discord's system
    /// DM), server channels with Add Reactions, archived threads only when
    /// they could be unarchived, media posts never.
    #[test]
    fn reactions_follow_the_permission() {
        let mut store = Store::default();
        store.me = Some(discord::model::User { id: Id(1), ..Default::default() });
        let everyone = (permissions::VIEW_CHANNEL | permissions::SEND_MESSAGES | (1 << 6) | (1 << 38)).to_string();
        let gid = store
            .upsert_guild(&json!({
                "id": "500", "name": "Server",
                "roles": [{ "id": "500", "name": "@everyone", "permissions": everyone, "position": 0 }],
                "channels": [
                    { "id": "10", "type": 0, "name": "general", "position": 0 },
                    { "id": "11", "type": 0, "name": "no-reactions", "position": 1,
                      "permission_overwrites": [{ "id": "500", "type": 0, "allow": "0", "deny": "64" }] },
                ],
            }))
            .unwrap();
        store.my_roles.insert(gid, vec![]);
        for (id, kind, archived, locked) in [(20, 11, false, false), (21, 11, true, false), (22, 11, true, true), (23, 19, false, false)] {
            store.upsert_channel(&json!({ "id": id.to_string(), "type": kind, "guild_id": "500", "parent_id": "10", "name": "thread",
                                          "thread_metadata": { "archived": archived, "locked": locked } }));
        }
        store.add_private_channel(&json!({ "id": "100", "type": 1, "recipients": [{ "id": "2", "username": "pat" }] }));
        store.add_private_channel(&json!({ "id": "101", "type": 1, "recipients": [{ "id": "3", "username": "Discord", "system": true }] }));
        let can = |id: u64| store.can_add_reactions(&store.channels[&Id(id)]);
        assert!(can(10));
        assert!(!can(11), "Add Reactions denied");
        assert!(can(20) && can(21), "open, or archived but could be reopened");
        assert!(!can(22), "archived and locked");
        assert!(!can(23), "media post");
        assert!(can(100));
        assert!(!can(101), "Discord's system DM");
    }

    /// A server's tag comes in its READY `properties.profile` and goes away
    /// on a GUILD_UPDATE with `profile: null`; it needs the GUILD_TAGS feature.
    #[test]
    fn server_tag_follows_the_guild_object() {
        let mut store = Store::default();
        let gid = store
            .upsert_guild(&json!({
                "id": "500",
                "properties": { "name": "Server", "features": ["GUILD_TAGS"], "profile": { "tag": "SOL", "badge": "abc" } },
            }))
            .unwrap();
        let tag = store.guilds[&gid].guild.tag().map(|(t, b)| (t.to_string(), b));
        assert_eq!(tag, Some(("SOL".into(), Some("https://cdn.discordapp.com/guild-tag-badges/500/abc.png?size=32".into()))));
        store.guild_update(&json!({ "id": "500", "features": [] }));
        assert!(store.guilds[&gid].guild.tag().is_none());
        store.guild_update(&json!({ "id": "500", "features": ["GUILD_TAGS"], "profile": null }));
        assert!(store.guilds[&gid].guild.tag().is_none());
    }

    /// Discord's channel list leaves out the server hub (type 20), channels
    /// sent blanked, and kinds it doesn't know; joined threads sit under
    /// their channel, archived ones don't.
    #[test]
    fn channel_list_matches_discord() {
        let mut store = Store::default();
        let gid = store
            .upsert_guild(&json!({
                "id": "500", "name": "Server",
                "channels": [
                    { "id": "10", "type": 20, "name": "server-hub", "position": 0, "flags": 0 },
                    { "id": "11", "type": 0, "name": "general", "position": 1 },
                    { "id": "12", "type": 15, "name": "help", "position": 2, "available_tags": null, "flags": null },
                    { "id": "13", "type": 0, "name": "___hidden___", "position": 3, "flags": 131072 },
                    { "id": "14", "type": 99, "name": "from-the-future", "position": 4 },
                ],
                "threads": [
                    { "id": "20", "type": 11, "name": "older", "parent_id": "11", "last_message_id": "30", "member": {} },
                    { "id": "21", "type": 11, "name": "newer", "parent_id": "11", "last_message_id": "40", "member": {} },
                    { "id": "22", "type": 11, "name": "archived", "parent_id": "11", "member": {}, "thread_metadata": { "archived": true } },
                    { "id": "23", "type": 11, "name": "a post", "parent_id": "12", "member": {} },
                ],
            }))
            .unwrap();
        assert_eq!(rows(&store, gid), ["general", "  newer", "  older (last)", "help", "  a post (last)"]);
        assert_eq!(store.first_text_channel(Some(gid)), Some(Id(11)));
        assert!(!store.can_open(Id(10)), "the server hub can't be opened");
        assert!(store.can_open(Id(12)) && store.can_open(Id(20)));

        // Leaving a thread, or its deletion, takes it off the list.
        store.me = Some(User { id: Id(7), ..Default::default() });
        store.thread_members_update(&json!({ "id": "21", "guild_id": "500", "removed_member_ids": ["7"] }));
        store.remove_channel_by_id(Id(23));
        assert_eq!(rows(&store, gid), ["general", "  older (last)", "help"]);
        store.thread_list_sync(&json!({ "guild_id": "500", "threads": [{ "id": "24", "type": 11, "name": "synced", "parent_id": "12" }], "members": [{ "id": "24", "user_id": "7" }] }));
        assert_eq!(rows(&store, gid), ["general", "  older (last)", "help", "  synced (last)"]);
    }

    /// Discord's crown rule: the owner has it unless a role with
    /// Administrator is displayed separately, even one nobody has.
    #[test]
    fn the_owner_loses_the_crown_to_a_hoisted_admin_role() {
        let crowned = |roles: serde_json::Value| {
            let mut store = Store::default();
            store.load_ready(&json!({
                "user": { "id": "1", "username": "me" },
                "guilds": [{ "id": "500", "properties": { "name": "S", "owner_id": "2" }, "roles": roles, "channels": [] }],
            }));
            store.crowned_owner(Id(500))
        };
        let admin = (1u64 << 3).to_string();
        assert_eq!(crowned(json!([])), Some(Id(2)));
        assert_eq!(crowned(json!([{ "id": "7", "name": "Mods", "hoist": true, "permissions": "8192" }])), Some(Id(2)), "hoisted, not admin");
        assert_eq!(crowned(json!([{ "id": "7", "name": "Admin", "hoist": false, "permissions": admin }])), Some(Id(2)), "admin, not hoisted");
        assert_eq!(crowned(json!([{ "id": "7", "name": "Admin", "hoist": true, "permissions": admin }])), None);
    }

    /// The compact READY (IDENTIFY with capabilities): everyone once in
    /// `users` and named by ID elsewhere, your own members in `merged_members`,
    /// a server's details under `properties`, read states that aren't
    /// channels, and no settings but the account's own (already in `folders`).
    #[test]
    fn the_compact_ready_loads_like_the_classic_one() {
        let mut store = Store::default();
        store.folders = vec![discord::settings_proto::Folder { guild_ids: vec![Id(600)], ..Default::default() }];
        let third = json!({ "id": "700", "properties": { "name": "Third" }, "roles": [], "channels": [] });
        store.load_ready(&json!({
            "user": { "id": "1", "username": "me" },
            "users": [{ "id": "2", "username": "friend" }, { "id": "3", "username": "stranger" }],
            "guilds": [
                { "id": "500", "properties": { "name": "First", "owner_id": "2" }, "roles": [], "channels": [{ "id": "10", "type": 0, "name": "general" }] },
                { "id": "600", "properties": { "name": "Second" }, "roles": [], "channels": [] },
                third,
            ],
            "merged_members": [[{ "user_id": "1", "roles": ["700"] }], [{ "user_id": "1", "roles": [] }], []],
            "private_channels": [{ "id": "20", "type": 1, "recipient_ids": ["2"] }],
            "relationships": [{ "id": "2", "type": 1, "user_id": "2" }],
            "read_state": { "version": 3, "partial": false, "entries": [
                { "id": "10", "read_state_type": 0, "last_message_id": "99", "mention_count": 2 },
                // A server's events: not a channel.
                { "id": "500", "read_state_type": 1, "last_acked_id": 0, "badge_count": 4 },
            ] },
            "user_guild_settings": { "version": 1, "partial": false, "entries": [{ "guild_id": "600", "muted": true }] },
        }));
        assert_eq!(store.guild_order, [Id(700), Id(500), Id(600)], "servers in no folder on top (the last listed first), then the folders'");
        assert_eq!(store.guilds[&Id(500)].guild.name, "First");
        assert_eq!(store.guilds[&Id(500)].guild.owner_id, Some(Id(2)));
        assert_eq!(store.my_roles[&Id(500)], [Id(700)]);
        assert_eq!(store.channels[&Id(20)].recipients[0].username, "friend");
        assert_eq!(store.relationships[&Id(2)].user.as_ref().map(|u| u.username.as_str()), Some("friend"));
        assert_eq!(store.read_states[&Id(10)].mentions, 2);
        assert!(!store.read_states.contains_key(&Id(500)));
        assert!(store.muted_guilds.contains(&Id(600)));
    }

    /// PASSIVE_UPDATE_V2 carries a closed server's news in one event.
    #[test]
    fn a_passive_update_moves_unread_marks_and_voice() {
        let mut store = Store::default();
        store.upsert_guild(&json!({ "id": "500", "name": "S", "channels": [
            { "id": "10", "type": 0, "name": "general", "last_message_id": "5" },
            { "id": "11", "type": 2, "name": "Voice" },
        ] }));
        store.upsert_guild(&json!({ "id": "600", "name": "T", "channels": [{ "id": "12", "type": 2, "name": "Voice" }] }));
        store.voice_state_update(&json!({ "user_id": "2", "channel_id": "11" }));
        store.voice_state_update(&json!({ "user_id": "3", "channel_id": "12" }));
        store.passive_update(&json!({
            "guild_id": "500",
            "updated_channels": [{ "id": "10", "last_message_id": "9" }],
            "updated_voice_states": [{ "user_id": "4", "channel_id": "11", "self_mute": true }],
            // 3 is in the other server's call, which this event isn't about.
            "removed_voice_states": ["2", "3"],
            "updated_members": [{ "user": { "id": "4", "username": "four" }, "nick": "Four", "roles": [] }],
        }));
        assert_eq!(store.channels[&Id(10)].last_message_id, Some(Id(9)));
        assert_eq!(store.voice[&Id(11)], [Id(4)]);
        assert_eq!(store.voice[&Id(12)], [Id(3)]);
        assert!(store.voice_flags[&Id(4)].muted);
        assert!(!store.voice_flags.contains_key(&Id(2)) && store.voice_flags.contains_key(&Id(3)));
        assert_eq!(store.members[&(Id(500), Id(4))].nick.as_deref(), Some("Four"));
        assert_eq!(store.users[&Id(4)].username, "four");
    }

    /// A burst of reactions sent as one event counts each person once.
    #[test]
    fn reactions_sent_together_are_each_counted() {
        let mut store = Store::default();
        store.me = Some(User { id: Id(1), ..Default::default() });
        let message = json!({ "id": "30", "channel_id": "10", "author": { "id": "2", "username": "a" }, "content": "hi", "timestamp": "2026-01-01T00:00:00+00:00" });
        store.messages.entry(Id(10)).or_default().loaded = true;
        store.insert_message(Message::deserialize(&message).unwrap());
        store.add_many("MESSAGE_REACTION_ADD_MANY", &json!({
            "channel_id": "10", "message_id": "30",
            "reactions": [{ "users": ["1", "2", "3"], "emoji": { "id": null, "name": "+1" } }, { "users": ["2"], "emoji": { "id": "77", "name": "wave" } }],
        }));
        let reactions = &store.message(Id(10), Id(30)).unwrap().reactions;
        assert_eq!(reactions.iter().map(|r| (r.count, r.me)).collect::<Vec<_>>(), [(3, true), (1, false)]);
    }

    /// An ack's late echo doesn't make a channel you've read unread again;
    /// a manual one ("Mark Unread") still moves the marker back.
    #[test]
    fn late_ack_echo_keeps_channel_read() {
        let mut store = Store::default();
        let ch = Id(11);
        store.message_ack(&json!({ "channel_id": "11", "message_id": "50", "mention_count": 0 }));
        store.message_ack(&json!({ "channel_id": "11", "message_id": "40", "mention_count": 2 }));
        assert_eq!(store.read_states[&ch].last_read, Some(Id(50)));
        assert_eq!(store.read_states[&ch].mentions, 0);
        store.message_ack(&json!({ "channel_id": "11", "message_id": "60", "mention_count": 0 }));
        assert_eq!(store.read_states[&ch].last_read, Some(Id(60)));
        store.message_ack(&json!({ "channel_id": "11", "message_id": "30", "mention_count": 1, "manual": true }));
        assert_eq!(store.read_states[&ch].last_read, Some(Id(30)));
        assert_eq!(store.read_states[&ch].mentions, 1);
    }

    #[test]
    fn leaving_group_dm_removes_channel_and_state() {
        let mut store = Store::default();
        store.me = Some(User { id: Id(1), ..Default::default() });
        store.add_private_channel(&json!({
            "id": "30", "type": 1, "last_message_id": "100",
            "recipients": [{ "id": "2", "username": "ferris" }]
        }));
        store.add_private_channel(&json!({
            "id": "31", "type": 3, "name": "crab rave", "last_message_id": "200",
            "recipients": [{ "id": "2", "username": "ferris" }, { "id": "3", "username": "corro" }]
        }));
        let group = Id(31);
        store.pinned_dms.insert(group);
        store.dm_flags.insert(group, DM_PINNED);
        store.messages.entry(group).or_default().loaded = true;
        store.message_ack(&json!({ "channel_id": "31", "message_id": "150", "mention_count": 2, "manual": true }));
        store.typing_start(&json!({ "channel_id": "31", "user_id": "2" }));
        store.voice_state_update(&json!({ "user_id": "2", "channel_id": "31" }));

        assert_eq!(store.dm_list(), [Id(31), Id(30)]);
        store.remove_channel_by_id(group);
        assert!(!store.channels.contains_key(&group));
        assert_eq!(store.dm_list(), [Id(30)]);
        assert!(!store.pinned_dms.contains(&group));
        assert!(!store.dm_flags.contains_key(&group));
        assert!(!store.messages.contains_key(&group));
        assert!(!store.read_states.contains_key(&group));
        assert!(!store.typing.contains_key(&group));
        assert!(!store.voice.contains_key(&group));

        // Idempotent if CHANNEL_DELETE arrives after local removal.
        store.remove_channel_by_id(Id(31));
        assert_eq!(store.dm_list(), [Id(30)]);
    }

    // ---- notifications ------------------------------------------------------------------

    /// Server 500 with a category (20), a channel in it (10), one outside (11)
    /// and a thread (12, in 10); you are 1.
    fn noisy() -> Store {
        let mut store = Store::default();
        store.me = Some(discord::model::User { id: Id(1), ..Default::default() });
        store.upsert_guild(&json!({
            "id": "500", "properties": { "name": "Server", "default_message_notifications": 1 },
            "channels": [
                { "id": "20", "type": 4, "name": "cat", "position": 0 },
                { "id": "10", "type": 0, "name": "general", "position": 0, "parent_id": "20", "last_message_id": "90" },
                { "id": "11", "type": 0, "name": "other", "position": 1 },
            ],
        }));
        store.upsert_channel(&json!({ "id": "12", "type": 11, "name": "thread", "guild_id": "500", "parent_id": "10" }));
        store
    }

    fn said(v: Value) -> Message {
        let mut m = json!({ "id": "100", "channel_id": "10", "guild_id": "500", "author": { "id": "2", "username": "pat" } });
        m.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        Message::deserialize(&m).unwrap()
    }

    #[test]
    fn suppressed_mentions_dont_ping() {
        let mut store = noisy();
        store.my_roles.insert(Id(500), vec![Id(600)]);
        let everyone = said(json!({ "mention_everyone": true }));
        let role = said(json!({ "mention_roles": ["600"] }));
        let you = said(json!({ "mentions": [{ "id": "1", "username": "me" }] }));
        assert!(store.mentions_me(&everyone) && store.mentions_me(&role) && store.mentions_me(&you));
        store.apply_guild_settings(&json!({ "guild_id": "500", "suppress_everyone": true }));
        assert!(!store.mentions_me(&everyone) && store.mentions_me(&role));
        store.apply_guild_settings(&json!({ "guild_id": "500", "suppress_roles": true }));
        assert!(store.mentions_me(&everyone) && !store.mentions_me(&role) && store.mentions_me(&you));
    }

    #[test]
    fn people_you_blocked_or_ignore_never_ping() {
        let mut store = noisy();
        let you = said(json!({ "mentions": [{ "id": "1", "username": "me" }] }));
        store.relationship_add(&json!({ "id": "2", "type": 2 }));
        assert!(!store.mentions_me(&you));
        store.relationship_remove(&json!({ "id": "2" }));
        assert!(store.mentions_me(&you));
        store.relationship_add(&json!({ "id": "2", "type": 0, "user_ignored": true }));
        assert!(!store.mentions_me(&you));
    }

    #[test]
    fn the_closest_notification_setting_counts() {
        let mut store = noisy();
        let level = |s: &Store| (s.effective_notify(Id(10)), s.effective_notify(Id(11)), s.effective_notify(Id(12)));
        assert_eq!(level(&store), (1, 1, 1), "the server's own default");
        store.apply_guild_settings(&json!({ "guild_id": "500", "message_notifications": 0 }));
        assert_eq!(level(&store), (0, 0, 0), "yours for the server");
        store.apply_guild_settings(&json!({ "guild_id": "500", "message_notifications": 0, "channel_overrides": [{ "channel_id": "20", "message_notifications": 2 }] }));
        assert_eq!(level(&store), (2, 0, 2), "the category's");
        store.apply_guild_settings(&json!({ "guild_id": "500", "message_notifications": 3, "channel_overrides": [{ "channel_id": "10", "message_notifications": 0 }] }));
        assert_eq!(level(&store), (0, 1, 0), "the channel's; 3 is the server's default");
    }

    #[test]
    fn alerts_follow_the_level() {
        let mut store = noisy();
        let plain = said(json!({}));
        let you = said(json!({ "mentions": [{ "id": "1", "username": "me" }] }));
        assert!(!store.should_alert(&plain) && store.should_alert(&you), "only mentions");
        store.apply_guild_settings(&json!({ "guild_id": "500", "message_notifications": 0 }));
        assert!(store.should_alert(&plain), "all messages");
        assert!(!store.should_alert(&said(json!({ "flags": 4096 }))), "sent with @silent");
        assert!(!store.should_alert(&said(json!({ "flags": 64 }))), "only you can see it");
        assert!(!store.should_alert(&said(json!({ "author": { "id": "1", "username": "me" } }))), "your own");
        // A thread you aren't in only reaches you by name.
        assert!(!store.should_alert(&said(json!({ "channel_id": "12" }))));
        store.joined_threads.insert(Id(12));
        assert!(store.should_alert(&said(json!({ "channel_id": "12" }))));
        store.apply_guild_settings(&json!({ "guild_id": "500", "message_notifications": 2 }));
        assert!(!store.should_alert(&you), "nothing");
    }

    #[test]
    fn a_muted_category_mutes_whats_in_it() {
        let mut store = noisy();
        store.apply_guild_settings(&json!({ "guild_id": "500", "message_notifications": 0 }));
        assert!(store.is_unread(Id(10)));
        store.apply_guild_settings(&json!({ "guild_id": "500", "message_notifications": 0, "channel_overrides": [{ "channel_id": "20", "muted": true }] }));
        assert!(store.is_muted(Id(10)) && store.is_muted(Id(12)) && !store.is_muted(Id(11)));
        assert!(!store.is_unread(Id(10)) && !store.should_alert(&said(json!({}))));
        // In a DM: everything, unless it's muted.
        let dm = Message { guild_id: None, channel_id: Id(77), ..said(json!({})) };
        assert!(store.should_alert(&dm));
        store.muted_channels.insert(Id(77));
        assert!(!store.should_alert(&dm));
    }

    #[test]
    fn a_timed_mute_ends_on_time() {
        let mut store = noisy();
        store.apply_guild_settings(&json!({
            "guild_id": "500", "muted": true, "mute_config": { "end_time": "2026-01-01T12:00:00+00:00" },
            "channel_overrides": [
                { "channel_id": "10", "muted": true, "mute_config": { "end_time": "2026-01-01T13:00:00+00:00" } },
                { "channel_id": "11", "muted": true, "mute_config": null },
            ],
        }));
        let at = |h: &str| format!("2026-01-01T{h}:00+00:00").parse().unwrap();
        store.expire_mutes(at("11:59"));
        assert!(store.muted_guilds.contains(&Id(500)) && store.is_muted(Id(10)));
        store.expire_mutes(at("12:01"));
        assert!(!store.muted_guilds.contains(&Id(500)) && store.is_muted(Id(10)));
        store.expire_mutes(at("13:01"));
        assert!(!store.is_muted(Id(10)) && store.is_muted(Id(11)), "the one without an end stays");
    }

    #[test]
    fn a_deleted_ping_leaves_the_badge() {
        let mut store = noisy();
        let you = said(json!({ "mentions": [{ "id": "1", "username": "me" }] }));
        store.read_states.entry(Id(10)).or_default().last_read = Some(Id(90));
        store.read_states.entry(Id(10)).or_default().mentions = 2;
        store.ping_deleted(&you);
        assert_eq!(store.mentions(Id(10)), 1);
        // One you had read, or that didn't ping you: nothing to take back.
        store.ping_deleted(&Message { id: Id(80), ..you.clone() });
        store.ping_deleted(&said(json!({})));
        assert_eq!(store.mentions(Id(10)), 1);
    }

    #[test]
    fn your_own_account_and_members_stay_current() {
        let mut store = noisy();
        store.user_update(&json!({ "id": "1", "username": "me", "global_name": "New Name" }));
        assert_eq!(store.me.as_ref().and_then(|m| m.global_name.as_deref()), Some("New Name"));
        assert_eq!(store.users[&Id(1)].global_name.as_deref(), Some("New Name"));
        store.remember_member(Id(500), &json!({ "user": { "id": "2" }, "roles": [] }));
        store.member_remove(&json!({ "guild_id": "500", "user": { "id": "2" } }));
        assert!(!store.members.contains_key(&(Id(500), Id(2))));
    }
}
