//! "Solo": hear one app, device or plugin channel by muting the others of its kind, and put them
//! back exactly as they were afterwards.
//!
//! What a second Solo does is the user's choice ([`SoloMode`]): move the solo to it, or add it to what
//! is being heard. Solos of different kinds (apps, microphones, one plugin's channels, lights) do not
//! touch each other.

use super::mixer_page::is_virtual_device;
use super::*;
use crate::prefs::SoloMode;

/// One solo press: what was asked for, and the things it stands for.
#[derive(Clone)]
struct Pick {
    /// As saved in the button step. Pressing for it again ends it.
    target: String,
    leaves: Vec<Target>,
}

/// One thing a solo looks after.
#[derive(Clone)]
struct Entry {
    leaf: Target,
    /// Whether it was muted before the solo, which is how it goes back.
    before: bool,
    /// What the solo last set it to. If it is no longer that, the user has changed it since.
    set: bool,
}

/// A solo that is on, covering one kind of thing.
pub(super) struct Solo {
    /// What is being heard.
    picks: Vec<Pick>,
    /// What is being heard and what is muted for it.
    entries: Vec<Entry>,
    /// Every app that was running when the solo began, or has started since.
    seen: Vec<String>,
}

impl Solo {
    fn hears(&self, leaf: &Target) -> bool {
        self.picks.iter().any(|p| p.leaves.contains(leaf))
    }

    fn of_apps(&self) -> bool {
        self.picks
            .iter()
            .flat_map(|p| &p.leaves)
            .any(|l| matches!(l, Target::Session(_)))
    }
}

impl MixerCraft {
    /// A button's Solo step.
    pub(super) fn solo_step(&mut self, target: &str) -> Result<(), String> {
        let lit = self
            .solos
            .iter()
            .any(|s| s.picks.iter().any(|p| p.target == target));
        self.press_solo(target.to_string(), lit)
    }

    /// The Solo button on a mixer channel.
    pub(super) fn toggle_channel_solo(&mut self, group: usize) -> Result<(), String> {
        let lit = self.is_soloed(group);
        let target = encode(self.engine.target(group));
        self.press_solo(target, lit)
    }

    /// The Solo button on a strip of a plugin's own page.
    pub(super) fn toggle_plugin_solo(&mut self, plugin: &str, channel: &str) -> Result<(), String> {
        let leaf = Target::Plugin {
            plugin_id: plugin.to_string(),
            assignment_id: channel.to_string(),
        };
        let lit = self.is_heard_by_solo(&leaf);
        self.press_solo(encode(&leaf), lit)
    }

    /// Whether this is one of the things being soloed.
    pub(super) fn is_heard_by_solo(&self, leaf: &Target) -> bool {
        self.solos.iter().any(|s| s.hears(leaf))
    }

    /// Whether this was muted by a solo that is on.
    pub(super) fn is_muted_by_solo(&self, leaf: &Target) -> bool {
        self.solos
            .iter()
            .flat_map(|s| &s.entries)
            .any(|e| e.leaf == *leaf && e.set && !e.before)
    }

    /// Whether everything the channel has is being soloed.
    pub(super) fn is_soloed(&self, group: usize) -> bool {
        let leaves = self.present_leaves(group);
        !leaves.is_empty() && leaves.iter().all(|l| self.is_heard_by_solo(l))
    }

    /// Whether the channel is quiet because something else is soloed.
    pub(super) fn is_silenced_by_solo(&self, group: usize) -> bool {
        let leaves = self.present_leaves(group);
        !leaves.is_empty() && leaves.iter().all(|l| self.is_muted_by_solo(l))
    }

    /// Whether a solo of apps means this app should be quiet.
    pub(super) fn solo_silences(&self, app: &Target) -> bool {
        self.solos.iter().any(|s| s.of_apps() && !s.hears(app))
    }

    /// An app that starts while another app is soloed is muted with the rest.
    pub(super) fn mute_new_apps_during_solo(&mut self) {
        let Some(at) = self.solos.iter().position(Solo::of_apps) else {
            return;
        };
        let new: Vec<String> = self
            .sessions
            .iter()
            .filter(|s| !self.solos[at].seen.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        for id in new {
            let app = Target::Session(id.clone());
            let before = self.muted_of(&app);
            let mute = self.solo_silences(&app);
            if mute
                && !before
                && let Err(e) = self.set_leaf_mute(&app, true)
            {
                crate::log_warn!("Couldn't mute {id} for the solo. Details: {e}");
                continue;
            }
            let solo = &mut self.solos[at];
            solo.seen.push(id);
            if mute && !solo.entries.iter().any(|e| e.leaf == app) {
                solo.entries.push(Entry {
                    leaf: app,
                    before,
                    set: true,
                });
            }
        }
    }

    /// End every solo, putting things back. Does nothing when none is on.
    pub(super) fn end_solo(&mut self) -> Result<(), String> {
        let mut problem = Ok(());
        for solo in std::mem::take(&mut self.solos) {
            // Carry on past a failure: everything that can be put back should be.
            problem = self.restore(&solo.entries).and(problem);
        }
        problem
    }

    /// Solo was pressed for `target`; `lit` when its S is already lit.
    fn press_solo(&mut self, target: String, lit: bool) -> Result<(), String> {
        let mut leaves = self.leaves(&decode(&target));
        leaves.retain(|l| !self.is_missing(l));
        if leaves.is_empty() {
            return Err("There is nothing to solo: that app or device isn't available".into());
        }
        // The solos of the same kind of thing as this one.
        let mut reach = leaves.clone();
        reach.extend(leaves.iter().flat_map(|l| self.peers(l)));
        let (same, other): (Vec<Solo>, Vec<Solo>) = std::mem::take(&mut self.solos)
            .into_iter()
            .partition(|s| s.entries.iter().any(|e| reach.contains(&e.leaf)));
        self.solos = other;
        let mut solo = Solo {
            picks: Vec::new(),
            entries: Vec::new(),
            seen: self.sessions.iter().map(|s| s.id.clone()).collect(),
        };
        for old in same {
            solo.picks.extend(old.picks);
            solo.entries.extend(old.entries);
        }
        match self.store.get().mixer.solo_mode {
            SoloMode::Move => {
                solo.picks.clear();
                if !lit {
                    solo.picks.push(Pick { target, leaves });
                }
            }
            SoloMode::Add if lit => {
                solo.picks
                    .retain(|p| !p.leaves.iter().any(|l| leaves.contains(l)));
            }
            SoloMode::Add => solo.picks.push(Pick { target, leaves }),
        }
        if solo.picks.is_empty() {
            return self.restore(&solo.entries);
        }

        // What should be heard, and what should be muted so that it is.
        let heard: Vec<Target> = solo.picks.iter().flat_map(|p| p.leaves.clone()).collect();
        let mut wanted: Vec<(Target, bool)> = heard.iter().map(|l| (l.clone(), false)).collect();
        for other in heard.iter().flat_map(|l| self.peers(l)) {
            if !wanted.iter().any(|(l, _)| *l == other) {
                wanted.push((other, true));
            }
        }
        // Anything no longer of concern goes back first.
        let (mut entries, gone): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut solo.entries)
            .into_iter()
            .partition(|e| wanted.iter().any(|(l, _)| *l == e.leaf));
        let mut problem = self.restore(&gone);
        for (leaf, mute) in wanted {
            let now = self.muted_of(&leaf);
            match entries.iter_mut().find(|e| e.leaf == leaf) {
                Some(entry) => entry.set = mute,
                None => entries.push(Entry {
                    leaf: leaf.clone(),
                    before: now,
                    set: mute,
                }),
            }
            if now != mute && !self.is_missing(&leaf) {
                problem = self.set_leaf_mute(&leaf, mute).and(problem);
            }
        }
        solo.entries = entries;
        self.solos.push(solo);
        problem
    }

    /// Put back what a solo changed, leaving alone anything the user has changed since.
    fn restore(&mut self, entries: &[Entry]) -> Result<(), String> {
        let mut problem = Ok(());
        for e in entries {
            // A closed app gets its own settings back when it starts again.
            if e.set != e.before && !self.is_missing(&e.leaf) && self.muted_of(&e.leaf) == e.set {
                problem = self.set_leaf_mute(&e.leaf, e.before).and(problem);
            }
        }
        problem
    }

    /// The other things of the same kind as `leaf`: other apps, other devices pointing the same
    /// way, other monitors, or a plugin's other channels in the same sub-menu. For a light they are
    /// the plugin's other lights of the same sort (lights with lights, rooms with rooms).
    fn peers(&self, leaf: &Target) -> Vec<Target> {
        match leaf {
            Target::Session(_) => self
                .sessions
                .iter()
                .map(|s| Target::Session(s.id.clone()))
                .collect(),
            Target::Device(id) => {
                let Some(flow) = self.devices.iter().find(|d| d.id == *id).map(|d| d.flow) else {
                    return Vec::new();
                };
                // Virtual cables carry sound between programs; muting one would break that.
                self.devices
                    .iter()
                    .filter(|d| d.flow == flow && !is_virtual_device(&d.name))
                    .map(|d| Target::Device(d.id.clone()))
                    .collect()
            }
            Target::Monitor(_) => self
                .monitors
                .all()
                .iter()
                .map(|m| Target::Monitor(m.id.clone()))
                .collect(),
            Target::Plugin {
                plugin_id,
                assignment_id,
            } => {
                let Some(p) = self.plugins.iter().find(|p| p.id() == plugin_id) else {
                    return Vec::new();
                };
                let ids: Vec<&String> = p.assignments.keys().collect();
                let places = p.places(
                    p.assignments
                        .iter()
                        .map(|(id, a)| (id.as_str(), a.name.as_str())),
                );
                let Some(own) = ids.iter().position(|id| *id == assignment_id) else {
                    return Vec::new();
                };
                let light = p.is_light_channel(assignment_id);
                let wanted = solo_level(&places[own].path, light);
                ids.iter()
                    .zip(&places)
                    .filter(|(id, place)| {
                        solo_level(&place.path, light) == wanted && (!light || p.can_solo(id))
                    })
                    .map(|(id, _)| Target::Plugin {
                        plugin_id: plugin_id.clone(),
                        assignment_id: (*id).clone(),
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// The part of a channel's sub-menu path that its neighbours in a solo share. A light has a menu of
/// its own, so its neighbours are one level up.
pub(super) fn solo_level(path: &[String], light: bool) -> &[String] {
    &path[..path.len() - usize::from(light && !path.is_empty())]
}
