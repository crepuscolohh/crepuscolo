//! Built-in Crepuscolo / Rencord plugins (60 total).

pub mod auto_correct;
mod clear_urls;
pub mod crepuscolo;
pub mod fix_social_embeds;
pub mod keyword_notify;
mod message_logger;
pub mod message_select;
mod no_reply_mention;
pub mod send_timestamps;
mod silent_typing;
pub mod split_large_messages;
mod text_replace;

pub use auto_correct::AutoCorrect;
pub use clear_urls::ClearUrls;
pub use crepuscolo::*;
pub use fix_social_embeds::FixSocialEmbeds;
pub use keyword_notify::KeywordNotify;
pub use message_logger::MessageLogger;
pub use message_select::MessageSelect;
pub use no_reply_mention::NoReplyMention;
pub use send_timestamps::SendTimestamps;
pub use silent_typing::SilentTyping;
pub use split_large_messages::SplitLargeMessages;
pub use text_replace::TextReplace;

use crate::Plugin;

pub fn builtin() -> Vec<Box<dyn Plugin>> {
    vec![
        // Core 6 Rencord plugins
        Box::new(MessageLogger),
        Box::new(ClearUrls),
        Box::new(MessageSelect),
        Box::new(SilentTyping),
        Box::new(NoReplyMention),
        Box::new(TextReplace),
        // 44 Crepuscolo plugins (50 total)
        Box::new(CustomTopBar),
        Box::new(TokenLogin),
        Box::new(MoreAccounts),
        Box::new(FakeDeafen),
        Box::new(CallTimer),
        Box::new(VoiceLogs),
        Box::new(VoiceEvents),
        Box::new(VoiceDisconnectAlert),
        Box::new(FollowVoiceUser),
        Box::new(AutoIdleMute),
        Box::new(AutoCorrect),
        Box::new(AutoCapitalize),
        Box::new(FixSocialEmbeds),
        Box::new(FixCodeblocks),
        Box::new(SendTimestamps),
        Box::new(SplitLargeMessages),
        Box::new(QuickCommands),
        Box::new(SpoilerAll),
        Box::new(SilentMessageToggle),
        Box::new(CharacterCounter),
        Box::new(BetterTimestamps),
        Box::new(ComposerButtons),
        Box::new(AntiZalgo),
        Box::new(KeywordNotify),
        Box::new(MessageClickActions),
        Box::new(CopyQuote),
        Box::new(TranslateMessage),
        Box::new(ReverseImageSearch),
        Box::new(ViewRaw),
        Box::new(CopyIDs),
        Box::new(NoBlockedMessages),
        Box::new(AnonymiseFileNames),
        Box::new(BypassLeavingWarning),
        Box::new(HideDMs),
        Box::new(BlurNSFW),
        Box::new(BetterFolders),
        Box::new(ReadAllNotifications),
        Box::new(ShowHiddenChannels),
        Box::new(ServerInfo),
        Box::new(MemberCount),
        Box::new(RelationshipNotifier),
        Box::new(RoleColorEverywhere),
        Box::new(ShowMeYourName),
        Box::new(CreationDate),
        // Crepuscolo Expansion Pack (51–60)
        Box::new(CustomRPC),
        Box::new(QuickSnippets),
        Box::new(ChatExporter),
        Box::new(QuickScreenshot),
        Box::new(FocusMode),
        Box::new(StreamQualityBoost),
        Box::new(QuickAudioControls),
        Box::new(UserNotes),
        Box::new(AntiSpamFilter),
        Box::new(TextTransformer),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn registers_all_60_unique_plugins() {
        let all = builtin();
        assert_eq!(all.len(), 60);
        let ids: HashSet<&str> = all.iter().map(|p| p.meta().id).collect();
        assert_eq!(ids.len(), 60);
    }
}
