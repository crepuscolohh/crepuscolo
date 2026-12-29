//! What's on in your servers: their scheduled events and the stages open now,
//! as Discord lists them and as its gateway changes them.

use discord::model::Id;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// A stage that has started.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    pub guild: Option<Id>,
    pub topic: String,
}

#[derive(Default)]
pub struct WhatsOn {
    /// Each server's scheduled and live events, as Discord describes them.
    events: HashMap<Id, Vec<Value>>,
    /// The events you said you're interested in.
    interested: HashSet<Id>,
    /// By stage channel.
    stages: HashMap<Id, Stage>,
}

impl WhatsOn {
    pub fn events(&self, guild: Id) -> &[Value] {
        self.events.get(&guild).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn event(&self, guild: Id, id: Id) -> Option<&Value> {
        self.events(guild).iter().find(|e| Id::from_value(&e["id"]) == Some(id))
    }

    pub fn interested(&self, event: Id) -> bool {
        self.interested.contains(&event)
    }

    pub fn stage(&self, channel: Id) -> Option<&Stage> {
        self.stages.get(&channel)
    }

    /// A server as READY or GUILD_CREATE describes it.
    pub fn guild(&mut self, guild: Id, g: &Value) {
        if g["guild_scheduled_events"].is_array() {
            self.listed(guild, &g["guild_scheduled_events"]);
        }
        if let Some(stages) = g["stage_instances"].as_array() {
            self.stages.retain(|_, s| s.guild != Some(guild));
            for s in stages {
                self.open_stage(s, Some(guild));
            }
        }
    }

    pub fn guild_gone(&mut self, guild: Id) {
        self.events.remove(&guild);
        self.stages.retain(|_, s| s.guild != Some(guild));
    }

    /// A server's events, asked for anew.
    pub fn listed(&mut self, guild: Id, list: &Value) {
        let list = list.as_array().into_iter().flatten().filter(|e| goes_on(e)).cloned().collect();
        self.events.insert(guild, list);
    }

    /// The events you're interested in, of those in `guild`.
    pub fn listed_interested(&mut self, guild: Id, list: &Value) {
        let here: HashSet<Id> = self.events(guild).iter().filter_map(|e| Id::from_value(&e["id"])).collect();
        self.interested.retain(|e| !here.contains(e));
        let whole = |r: &&Value| r["guild_scheduled_event_exception_id"].is_null() && r["response"].as_u64() != Some(0);
        self.interested.extend(list.as_array().into_iter().flatten().filter(whole).filter_map(|r| Id::from_value(&r["guild_scheduled_event_id"])));
    }

    /// Whether you're interested; the event's count goes along.
    pub fn set_interested(&mut self, guild: Id, event: Id, on: bool) {
        let changed = if on { self.interested.insert(event) } else { self.interested.remove(&event) };
        if changed {
            self.count(guild, event, on);
        }
    }

    fn count(&mut self, guild: Id, event: Id, more: bool) {
        let list = self.events.entry(guild).or_default();
        if let Some(e) = list.iter_mut().find(|e| Id::from_value(&e["id"]) == Some(event)) {
            if let Some(n) = e["user_count"].as_u64() {
                e["user_count"] = json!(if more { n + 1 } else { n.saturating_sub(1) });
            }
        }
    }

    fn open_stage(&mut self, s: &Value, guild: Option<Id>) {
        let Some(channel) = Id::from_value(&s["channel_id"]) else { return };
        let guild = Id::from_value(&s["guild_id"]).or(guild);
        self.stages.insert(channel, Stage { guild, topic: s["topic"].as_str().unwrap_or_default().to_string() });
    }

    /// A gateway event about a scheduled event or a stage; `me`: you.
    pub fn dispatch(&mut self, name: &str, d: &Value, me: Option<Id>) {
        let guild = Id::from_value(&d["guild_id"]);
        match name {
            "STAGE_INSTANCE_CREATE" | "STAGE_INSTANCE_UPDATE" => self.open_stage(d, guild),
            "STAGE_INSTANCE_DELETE" => {
                if let Some(c) = Id::from_value(&d["channel_id"]) {
                    self.stages.remove(&c);
                }
            }
            "GUILD_SCHEDULED_EVENT_CREATE" | "GUILD_SCHEDULED_EVENT_UPDATE" | "GUILD_SCHEDULED_EVENT_DELETE" => {
                let (Some(guild), Some(id)) = (guild, Id::from_value(&d["id"])) else { return };
                let list = self.events.entry(guild).or_default();
                let at = list.iter().position(|e| Id::from_value(&e["id"]) == Some(id));
                let keep = name != "GUILD_SCHEDULED_EVENT_DELETE" && goes_on(d);
                match (at, keep) {
                    (Some(at), true) => {
                        let mut new = d.clone();
                        if new["user_count"].is_null() {
                            new["user_count"] = list[at]["user_count"].take();
                        }
                        list[at] = new;
                    }
                    (None, true) => list.push(d.clone()),
                    (Some(at), false) => {
                        list.remove(at);
                        self.interested.remove(&id);
                    }
                    (None, false) => {}
                }
            }
            "GUILD_SCHEDULED_EVENT_USER_ADD" | "GUILD_SCHEDULED_EVENT_USER_REMOVE" => {
                // (An answer to one time of an event that repeats changes that time only.)
                if !d["guild_scheduled_event_exception_id"].is_null() {
                    return;
                }
                let (Some(guild), Some(event)) = (guild, Id::from_value(&d["guild_scheduled_event_id"])) else { return };
                let add = name.ends_with("_ADD");
                if me.is_some() && Id::from_value(&d["user_id"]) == me {
                    self.set_interested(guild, event, add);
                } else {
                    self.count(guild, event, add);
                }
            }
            _ => {}
        }
    }
}

/// Still to come, or on now (not over or called off).
fn goes_on(event: &Value) -> bool {
    matches!(event["status"].as_u64().unwrap_or(1), 1 | 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(on: &WhatsOn) -> Vec<String> {
        on.events(Id(1)).iter().map(|e| e["name"].as_str().unwrap().to_string()).collect()
    }

    fn event(id: &str, name: &str, status: u64) -> Value {
        json!({ "id": id, "guild_id": "1", "name": name, "status": status })
    }

    #[test]
    fn events_follow_the_gateway() {
        let mut on = WhatsOn::default();
        on.guild(Id(1), &json!({ "guild_scheduled_events": [event("10", "Meetup", 1)] }));
        on.dispatch("GUILD_SCHEDULED_EVENT_CREATE", &event("11", "Game night", 1), None);
        assert_eq!(names(&on), ["Meetup", "Game night"]);
        on.dispatch("GUILD_SCHEDULED_EVENT_UPDATE", &event("10", "Big meetup", 2), None);
        assert_eq!(names(&on), ["Big meetup", "Game night"]);
        // Over, called off, deleted.
        on.dispatch("GUILD_SCHEDULED_EVENT_UPDATE", &event("10", "Big meetup", 3), None);
        assert_eq!(names(&on), ["Game night"]);
        on.dispatch("GUILD_SCHEDULED_EVENT_DELETE", &event("11", "Game night", 1), None);
        assert!(names(&on).is_empty());
    }

    #[test]
    fn an_update_keeps_how_many_are_interested() {
        let mut on = WhatsOn::default();
        let mut e = event("10", "Meetup", 1);
        e["user_count"] = json!(7);
        on.listed(Id(1), &json!([e]));
        // (The gateway's copy has no count.)
        on.dispatch("GUILD_SCHEDULED_EVENT_UPDATE", &event("10", "Meetup!", 1), None);
        assert_eq!(on.event(Id(1), Id(10)).unwrap()["user_count"], 7);
    }

    #[test]
    fn interest_is_counted_once() {
        let mut on = WhatsOn::default();
        let mut e = event("10", "Meetup", 1);
        e["user_count"] = json!(7);
        on.listed(Id(1), &json!([e]));
        let count = |on: &WhatsOn| on.event(Id(1), Id(10)).unwrap()["user_count"].as_u64().unwrap();
        let who = |user: &str| json!({ "guild_id": "1", "guild_scheduled_event_id": "10", "user_id": user });
        on.dispatch("GUILD_SCHEDULED_EVENT_USER_ADD", &who("5"), Some(Id(2)));
        assert_eq!((count(&on), on.interested(Id(10))), (8, false));
        // You: at once when you press the button, and not again when Discord says so.
        on.set_interested(Id(1), Id(10), true);
        on.dispatch("GUILD_SCHEDULED_EVENT_USER_ADD", &who("2"), Some(Id(2)));
        assert_eq!((count(&on), on.interested(Id(10))), (9, true));
        on.dispatch("GUILD_SCHEDULED_EVENT_USER_REMOVE", &who("2"), Some(Id(2)));
        assert_eq!((count(&on), on.interested(Id(10))), (8, false));
        // Just one evening of an event that repeats: the event itself stays.
        let mut once = who("5");
        once["guild_scheduled_event_exception_id"] = json!("99");
        on.dispatch("GUILD_SCHEDULED_EVENT_USER_REMOVE", &once, Some(Id(2)));
        assert_eq!(count(&on), 8);
    }

    #[test]
    fn stages_open_and_close() {
        let mut on = WhatsOn::default();
        let stage = |topic: &str| json!({ "id": "70", "guild_id": "1", "channel_id": "20", "topic": topic });
        on.guild(Id(1), &json!({ "stage_instances": [stage("Q&A")] }));
        assert_eq!(on.stage(Id(20)).unwrap().topic, "Q&A");
        on.dispatch("STAGE_INSTANCE_UPDATE", &stage("Questions"), None);
        assert_eq!(on.stage(Id(20)).unwrap().topic, "Questions");
        on.dispatch("STAGE_INSTANCE_DELETE", &stage("Questions"), None);
        assert_eq!(on.stage(Id(20)), None);
        // A server coming back after an outage says what's open now.
        on.dispatch("STAGE_INSTANCE_CREATE", &stage("Late show"), None);
        on.guild(Id(1), &json!({ "stage_instances": [] }));
        assert_eq!(on.stage(Id(20)), None);
    }
}
