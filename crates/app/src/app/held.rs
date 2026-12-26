//! Channel settings that outlast the apps they belong to. A closed app's channel can still be turned
//! up, down or muted, and the app gets those settings when it starts again.

use super::*;
use crate::prefs::Held;

impl MixerCraft {
    /// The app programs a channel names outright. Focus is left out: it means a different app from
    /// one moment to the next, so there is nothing to remember for it.
    fn channel_apps(&self, group: usize) -> Vec<String> {
        self.engine
            .target(group)
            .members()
            .into_iter()
            .filter_map(|t| match t {
                Target::Session(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    /// What is remembered for a channel, if it still controls the same thing.
    pub(super) fn held(&self, group: usize) -> Option<Held> {
        let target = encode(self.engine.target(group));
        self.store
            .get()
            .mixer
            .held
            .get(&self.group_key(group))
            .filter(|h| h.target == target)
            .cloned()
    }

    /// Change what is remembered for a channel. Channels without apps remember nothing.
    pub(super) fn hold(&mut self, group: usize, change: impl FnOnce(&mut Held)) {
        if self.channel_apps(group).is_empty() {
            return;
        }
        let before = self.held(group);
        let mut held = before.clone().unwrap_or_else(|| Held {
            target: encode(self.engine.target(group)),
            position: self.engine.view(group).0,
            muted: false,
        });
        change(&mut held);
        // Only write when something differs: this is looked at on every frame.
        if before.as_ref() != Some(&held) {
            let key = self.group_key(group);
            self.store.update(|p| {
                p.mixer.held.insert(key, held);
            });
        }
    }

    /// Give any of a channel's apps that have just started the settings remembered for it.
    pub(super) fn restore_returned_apps(&mut self, group: usize) {
        // Until the apps have been read once, "not there" means nothing.
        if !self.apps_read {
            return;
        }
        let here: Vec<String> = self
            .channel_apps(group)
            .into_iter()
            .filter(|id| self.sessions.iter().any(|s| s.id == *id))
            .collect();
        // The first look at what a channel controls takes things as they are (assigning a running
        // app must not change it); only later arrivals are changed.
        let target = encode(self.engine.target(group));
        let before = self
            .present
            .insert(self.group_key(group), (target.clone(), here.clone()));
        let Some((_, before)) = before.filter(|(t, _)| *t == target) else {
            return;
        };
        let Some(held) = self.held(group) else {
            return;
        };
        let volume = (held.position * self.gain_of(group)).clamp(0.0, 1.0);
        for id in here.iter().filter(|id| !before.contains(id)) {
            let app = Target::Session(id.clone());
            let silenced = self.solo_silences(&app);
            self.remember_fader(group, held.position);
            let done = self
                .set_leaf_volume(&app, volume)
                .and_then(|()| self.set_leaf_mute(&app, held.muted || silenced));
            if let Err(e) = done {
                crate::log_warn!("Couldn't restore the settings of {id}. Details: {e}");
            }
        }
    }

    /// Note how a channel's apps are set now, ready for when they close.
    pub(super) fn note_channel(&mut self, group: usize, position: f32, muted: bool) {
        // What a solo has muted is not the user's own choice, so it isn't remembered.
        let silenced = self.is_silenced_by_solo(group);
        self.hold(group, |h| {
            h.position = position;
            if !silenced {
                h.muted = muted;
            }
        });
    }
}
