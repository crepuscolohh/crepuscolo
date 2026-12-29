//! A server channel's right-click menu, and the channel mute and
//! notification actions it shares with the voice call's bell menu. Items,
//! order and strings follow Discord's web app (read 2026-12-03); Discord's
//! Add to Favorites, Pin Channel to Top, Move to…, Duplicate Channel and
//! Hide Names aren't here yet.

use super::guild_menu::{draw_menu, item, level_label, mute_until_label, sub_path_id, Row, MUTE_TIMES};
use crate::app::RustCord;
use crate::style::icon;
use discord::model::{channel_kind, permissions, Id};
use eframe::egui::{self, Key, Pos2, Rect};
use reqwest::Method;
use serde_json::json;

/// Something a channel menu row does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ChannelAct {
    MarkRead,
    Invite,
    CopyLink,
    OpenChat,
    SetVoiceStatus,
    MoveAllHere,
    DisconnectAll,
    /// Mute for this many seconds (-1: until unmuted).
    Mute(i64),
    Unmute,
    /// 0 all, 1 @mentions, 2 nothing, 3 the category's (or server's) setting.
    Notify(u8),
    Edit,
    Duplicate,
    ExportChannel,
    /// Create a channel of this kind beside it (0 text, 2 voice).
    Create(u8),
    Delete,
    JoinThread,
    LeaveThread,
    EditThread,
    /// Close the thread (true) or open it again.
    ArchiveThread(bool),
    LockThread(bool),
    DeleteThread,
    /// Send this announcement channel's messages to a channel of yours.
    Follow,
    CopyId,
}

impl RustCord {
    /// Right-click on a channel in the server's channel list.
    pub fn open_channel_menu(&mut self, channel: Id, at: Pos2) {
        self.server_menu = None;
        self.guild_menu = None;
        self.dm_menu = None;
        self.channel_menu = Some((channel, at, self.ctx.cumulative_pass_nr()));
        self.ctx.data_mut(|d| d.remove::<Vec<usize>>(sub_path_id()));
    }

    /// Discord's channel context menu (called every frame).
    pub fn channel_menu_ui(&mut self, ctx: &egui::Context) {
        let Some((ch, at, opened)) = self.channel_menu else { return };
        let Some(rows) = self.channel_menu_rows(ch) else {
            self.channel_menu = None;
            return;
        };
        let t = self.theme.clone();
        let mut picked = None;
        let mut rects = Vec::new();
        draw_menu(ctx, &t, egui::Id::new("channel_menu"), at, &rows, 0, &mut picked, &mut rects);
        let now = ctx.cumulative_pass_nr();
        let outside = now > opened + 1
            && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rects.iter().any(|r: &Rect| r.contains(p))));
        if picked.is_some() || outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.channel_menu = None;
        }
        if let Some(act) = picked {
            self.channel_act(ch, act);
        }
    }

    /// The menu's rows for `ch`, from your permissions there and your
    /// notification settings. None once the channel is gone.
    fn channel_menu_rows(&self, ch: Id) -> Option<Vec<Row<ChannelAct>>> {
        let c = self.store.channels.get(&ch)?;
        c.guild_id?;
        let thread = channel_kind::is_thread(c.kind);
        let voice = channel_kind::is_voice(c.kind);
        let perms = self.store.channel_perms(c).unwrap_or(0);
        let has = |p: u64| perms & p != 0;
        let unread = self.store.is_unread(ch) || self.store.mentions(ch) > 0;
        let mut rows = Vec::new();

        rows.push(Row::Item { glyph: None, label: "Mark As Read".into(), sub: None, act: ChannelAct::MarkRead, danger: false, enabled: unread });
        rows.push(Row::Sep);
        if thread {
            for act in thread_acts(self.thread_state(c)) {
                rows.push(thread_row(act));
            }
            rows.push(Row::Sep);
        }
        if has(permissions::CREATE_INSTANT_INVITE) && !thread {
            rows.push(item(None, if voice { "Invite to Voice" } else { "Invite to Channel" }, ChannelAct::Invite));
        }
        rows.push(item(None, "Copy Link", ChannelAct::CopyLink));
        if c.kind == channel_kind::GUILD_ANNOUNCEMENT {
            rows.push(item(None, "Follow Channel…", ChannelAct::Follow));
        }
        rows.push(Row::Sep);
        if voice {
            rows.push(item(None, "Open Chat", ChannelAct::OpenChat));
            rows.push(item(None, "Set Voice Channel Status…", ChannelAct::SetVoiceStatus));
            if has(permissions::MOVE_MEMBERS) {
                rows.push(item(None, "Move Everyone Here", ChannelAct::MoveAllHere));
                let has_users = self.store.voice.get(&ch).is_some_and(|v| !v.is_empty());
                rows.push(Row::Item {
                    glyph: None,
                    label: "Disconnect Everyone".into(),
                    sub: None,
                    act: ChannelAct::DisconnectAll,
                    danger: true,
                    enabled: has_users,
                });
            }
            rows.push(Row::Sep);
        }
        if self.store.muted_channels.contains(&ch) {
            let sub = self.store.channel_mute_until.get(&ch).and_then(|end| mute_until_label(end));
            rows.push(Row::Item { glyph: None, label: if thread { "Unmute Thread" } else { "Unmute Channel" }.into(), sub, act: ChannelAct::Unmute, danger: false, enabled: true });
        } else {
            let times = MUTE_TIMES.iter().map(|(s, l)| item(None, l, ChannelAct::Mute(*s))).collect();
            rows.push(Row::Sub { glyph: None, label: if thread { "Mute Thread" } else { "Mute Channel" }.into(), sub: None, rows: times });
        }
        // Voice channels have no Notification Settings in Discord's menu.
        if !voice {
            let own = self.store.channel_notify.get(&ch).copied();
            let inherited = self.inherited_notify(ch);
            let mut levels = vec![Row::Radio {
                label: if thread { "Use Channel Default" } else { "Use Category Default" }.into(),
                sub: Some(level_label(inherited).into()),
                on: own.is_none(),
                act: ChannelAct::Notify(3),
            }];
            for (v, label) in [(0u8, "All Messages"), (1, "Only @mentions"), (2, "Nothing")] {
                levels.push(Row::Radio { label: label.into(), sub: None, on: own == Some(v), act: ChannelAct::Notify(v) });
            }
            let current = level_label(own.unwrap_or(inherited));
            rows.push(Row::Sub { glyph: None, label: "Notification Settings".into(), sub: Some(current.into()), rows: levels });
        }
        if has(permissions::MANAGE_CHANNELS) && !thread {
            rows.push(Row::Sep);
            rows.push(item(None, "Edit Channel", ChannelAct::Edit));
            rows.push(item(None, "Duplicate Channel", ChannelAct::Duplicate));
            let kind = if voice { 2 } else { 0 };
            rows.push(item(None, if voice { "Create Voice Channel" } else { "Create Text Channel" }, ChannelAct::Create(kind)));
            rows.push(Row::Item { glyph: None, label: "Delete Channel".into(), sub: None, act: ChannelAct::Delete, danger: true, enabled: true });
        }
        if self.rencord.enabled("ChatExporter").is_some() {
            rows.push(Row::Sep);
            rows.push(item(None, "Export Messages…", ChannelAct::ExportChannel));
        }
        rows.push(Row::Sep);
        rows.push(item(Some(icon::ID), if thread { "Copy Thread ID" } else { "Copy Channel ID" }, ChannelAct::CopyId));
        Some(rows)
    }

    /// The level a channel without its own setting follows: its category's,
    /// else the server's.
    fn inherited_notify(&self, ch: Id) -> u8 {
        let c = self.store.channels.get(&ch);
        let category = c.and_then(|c| c.parent_id).and_then(|p| self.store.channel_notify.get(&p).copied());
        category.or_else(|| c.and_then(|c| c.guild_id).map(|g| self.store.guild_level(g))).unwrap_or(0)
    }

    /// Do what a channel menu row asked.
    fn channel_act(&mut self, ch: Id, act: ChannelAct) {
        let Some(c) = self.store.channels.get(&ch) else { return };
        let (guild, parent, kind) = (c.guild_id, c.parent_id, c.kind);
        match act {
            ChannelAct::MarkRead => self.mark_channel_read(ch),
            ChannelAct::Invite => self.open_invite(ch),
            ChannelAct::CopyLink => {
                let g = guild.map_or_else(|| "@me".to_string(), |g| g.to_string());
                self.ctx.copy_text(format!("https://discord.com/channels/{g}/{ch}"));
                self.toast("Link copied.", false);
            }
            ChannelAct::OpenChat => {
                self.guild_pages.open = None;
                self.select_channel(Some(ch));
                self.golive_ui.chat_open = true;
            }
            ChannelAct::SetVoiceStatus => {
                let cur = self.store.channel_status(ch).unwrap_or("").to_string();
                self.crepuscolo.voice_status_modal = Some((ch, cur));
            }
            ChannelAct::MoveAllHere => {
                if let Some(gid) = guild {
                    self.move_all_voice_to(gid, ch);
                }
            }
            ChannelAct::DisconnectAll => {
                if let Some(gid) = guild {
                    self.disconnect_all_in_voice(gid, ch);
                }
            }
            ChannelAct::Mute(secs) => self.mute_channel(ch, Some(secs)),
            ChannelAct::Unmute => self.mute_channel(ch, None),
            ChannelAct::Notify(n) => self.set_channel_notify(ch, n),
            ChannelAct::Edit => self.open_channel_settings(ch),
            ChannelAct::Duplicate => {
                if let Some(gid) = guild {
                    self.duplicate_channel(gid, ch);
                }
            }
            ChannelAct::ExportChannel => {
                self.select_channel(Some(ch));
                self.crepuscolo.export_format = self.rencord.setting_text("ChatExporter", "defaultFormat");
                if self.crepuscolo.export_format.is_empty() {
                    self.crepuscolo.export_format = "md".into();
                }
                self.crepuscolo.exporter_open = true;
            }
            ChannelAct::Create(kind) => {
                if let Some(guild) = guild {
                    self.server_dialog = Some(crate::features::ServerDialog::CreateChannel { guild, parent, name: String::new(), kind, private: false, category: false });
                }
            }
            ChannelAct::Delete => self.server_dialog = Some(crate::features::ServerDialog::DeleteChannel { channel: ch, category: kind == channel_kind::GUILD_CATEGORY }),
            ChannelAct::JoinThread => {
                self.store.joined_threads.insert(ch);
                self.api("thread:change", Method::PUT, format!("/channels/{ch}/thread-members/@me"), None);
            }
            ChannelAct::LeaveThread => {
                self.store.joined_threads.remove(&ch);
                self.api("thread:change", Method::DELETE, format!("/channels/{ch}/thread-members/@me"), None);
            }
            ChannelAct::EditThread => {
                self.server_dialog = Some(crate::features::ServerDialog::EditThread {
                    thread: ch,
                    name: c.name.clone().unwrap_or_default(),
                    hide_after: c.thread_metadata.as_ref().map_or(4320, |m| m.auto_archive_duration),
                    slowmode: c.rate_limit_per_user,
                });
            }
            ChannelAct::ArchiveThread(on) => self.api("thread:change", Method::PATCH, format!("/channels/{ch}"), Some(json!({ "archived": on }))),
            // (Locking closes it too, as Discord does; an open one is unlocked.)
            ChannelAct::LockThread(on) => self.api("thread:change", Method::PATCH, format!("/channels/{ch}"), Some(json!({ "locked": on, "archived": on }))),
            ChannelAct::DeleteThread => self.server_dialog = Some(crate::features::ServerDialog::DeleteChannel { channel: ch, category: false }),
            ChannelAct::Follow => self.server_dialog = Some(crate::features::ServerDialog::Follow { channel: ch, search: String::new(), to: None }),
            ChannelAct::CopyId => {
                self.ctx.copy_text(ch.to_string());
                self.toast("ID copied.", false);
            }
        }
    }

    /// Mute a server channel for `secs` seconds (-1: until unmuted), or
    /// unmute it (None), here and on Discord.
    pub fn mute_channel(&mut self, ch: Id, secs: Option<i64>) {
        let Some(g) = self.store.channels.get(&ch).and_then(|c| c.guild_id) else { return };
        let over = match secs {
            None => {
                self.store.muted_channels.remove(&ch);
                self.store.channel_mute_until.remove(&ch);
                json!({ "muted": false })
            }
            Some(secs) => {
                self.store.muted_channels.insert(ch);
                let end = (secs > 0).then(|| (chrono::Utc::now() + chrono::Duration::seconds(secs)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
                match &end {
                    Some(e) => self.store.channel_mute_until.insert(ch, e.clone()),
                    None => self.store.channel_mute_until.remove(&ch),
                };
                json!({ "muted": true, "mute_config": { "selected_time_window": secs, "end_time": end } })
            }
        };
        if self.save_thread_settings(ch, &over) {
            return;
        }
        let patch = json!({ "channel_overrides": { ch.to_string(): over } });
        self.backend.send(crate::backend::Command::GuildSettings { guild: g, patch });
    }

    /// A server channel's notification level (3: back to the category's or
    /// server's), here and on Discord.
    pub fn set_channel_notify(&mut self, ch: Id, n: u8) {
        let Some(g) = self.store.channels.get(&ch).and_then(|c| c.guild_id) else { return };
        if n == 3 {
            self.store.channel_notify.remove(&ch);
        } else {
            self.store.channel_notify.insert(ch, n);
        }
        if self.save_thread_settings(ch, &json!({ "flags": thread_flags(n) })) {
            return;
        }
        let patch = json!({ "channel_overrides": { ch.to_string(): { "message_notifications": n } } });
        self.backend.send(crate::backend::Command::GuildSettings { guild: g, patch });
    }

    /// A thread's mute and notification level are kept with your membership
    /// of it, not with the server's settings. False: `ch` isn't a thread.
    fn save_thread_settings(&mut self, ch: Id, settings: &serde_json::Value) -> bool {
        if !self.store.channels.get(&ch).is_some_and(|c| channel_kind::is_thread(c.kind)) {
            return false;
        }
        self.api("thread:change", Method::PATCH, format!("/channels/{ch}/thread-members/@me/settings"), Some(settings.clone()));
        true
    }

    fn thread_state(&self, c: &discord::model::Channel) -> ThreadState {
        ThreadState {
            joined: self.store.joined_threads.contains(&c.id),
            archived: c.archived(),
            locked: c.locked(),
            mine: c.owner_id.is_some() && c.owner_id == self.store.me_id(),
            moderates: self.store.channel_perms(c).is_some_and(|p| p & permissions::MANAGE_THREADS != 0),
        }
    }

    /// Say so when Discord refused something done to a thread, or a channel
    /// couldn't be followed.
    pub(super) fn thread_tick(&mut self) {
        match self.api_take("thread:change") {
            Some(Err(e)) => self.toast(format!("Couldn't change the thread: {e}"), true),
            Some(Ok(v)) if v["thread_metadata"].is_object() => self.store.upsert_channel(&v),
            _ => {}
        }
        match self.api_take("channel:follow") {
            Some(Err(e)) => self.toast(format!("Couldn't follow the channel: {e}"), true),
            Some(Ok(_)) => self.toast("Followed: its published messages will be sent to your channel too.", false),
            None => {}
        }
    }
}

/// The thread settings' flags for a notification level (3: the channel's).
/// Bit 0 says you have been in it.
fn thread_flags(level: u8) -> u64 {
    1 | crate::store::THREAD_LEVELS.get(level as usize).copied().unwrap_or(0)
}

fn thread_row(act: ChannelAct) -> Row<ChannelAct> {
    let label = match act {
        ChannelAct::JoinThread => "Join Thread",
        ChannelAct::LeaveThread => "Leave Thread",
        ChannelAct::EditThread => "Edit Thread",
        ChannelAct::ArchiveThread(true) => "Close Thread",
        ChannelAct::ArchiveThread(false) => "Open Thread",
        ChannelAct::LockThread(true) => "Lock Thread",
        ChannelAct::LockThread(false) => "Unlock Thread",
        _ => "Delete Thread",
    };
    Row::Item { glyph: None, label: label.into(), sub: None, act, danger: act == ChannelAct::DeleteThread, enabled: true }
}

/// A thread as its menu sees it.
#[derive(Clone, Copy, Debug, Default)]
struct ThreadState {
    joined: bool,
    archived: bool,
    locked: bool,
    /// You started it / you have Manage Threads.
    mine: bool,
    moderates: bool,
}

/// What can be done to a thread, in the menu's order.
fn thread_acts(s: ThreadState) -> Vec<ChannelAct> {
    let edits = s.mine || s.moderates;
    [
        (if s.joined { ChannelAct::LeaveThread } else { ChannelAct::JoinThread }, true),
        // (A closed thread can't be edited.)
        (ChannelAct::EditThread, edits && !s.archived),
        (ChannelAct::ArchiveThread(!s.archived), if s.locked { s.moderates } else { edits }),
        (ChannelAct::LockThread(!s.locked), s.moderates),
        (ChannelAct::DeleteThread, s.moderates),
    ]
    .into_iter()
    .filter_map(|(act, offered)| offered.then_some(act))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_threads_level_is_read_back_as_it_was_set() {
        let mut store = crate::store::Store::default();
        for level in 0..=2 {
            store.thread_member(&json!({ "id": "7", "flags": thread_flags(level) }));
            assert_eq!(store.channel_notify.get(&Id(7)), Some(&level));
        }
        store.thread_member(&json!({ "id": "7", "flags": thread_flags(3) }));
        assert_eq!(store.channel_notify.get(&Id(7)), None);
    }

    #[test]
    fn a_threads_menu_follows_its_state_and_your_rights() {
        use ChannelAct::*;
        let reader = ThreadState { joined: true, ..Default::default() };
        assert_eq!(thread_acts(reader), [LeaveThread]);
        assert_eq!(thread_acts(ThreadState { joined: false, ..reader }), [JoinThread]);
        // Its author names and closes it; only a moderator locks or deletes it.
        let author = ThreadState { mine: true, ..reader };
        assert_eq!(thread_acts(author), [LeaveThread, EditThread, ArchiveThread(true)]);
        let moderator = ThreadState { moderates: true, ..reader };
        assert_eq!(thread_acts(moderator), [LeaveThread, EditThread, ArchiveThread(true), LockThread(true), DeleteThread]);
        // Closed: it opens again, unless it's locked and you're no moderator.
        assert_eq!(thread_acts(ThreadState { archived: true, ..author }), [LeaveThread, ArchiveThread(false)]);
        assert_eq!(thread_acts(ThreadState { archived: true, locked: true, ..author }), [LeaveThread]);
        assert_eq!(thread_acts(ThreadState { archived: true, locked: true, ..moderator }), [LeaveThread, ArchiveThread(false), LockThread(false), DeleteThread]);
    }
}
