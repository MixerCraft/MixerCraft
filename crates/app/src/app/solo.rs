//! "Solo": hear one app, device or plugin channel by muting the others of its kind, and put them
//! back exactly as they were on the next press.

use super::mixer_page::is_virtual_device;
use super::*;

/// The solo that is on.
pub(super) struct Solo {
    /// What was soloed, as saved in the button step. Pressing for it again ends the solo.
    target: String,
    /// What was muted to do it. Things that were muted already are not here, so they stay muted.
    muted: Vec<Target>,
    /// What is being heard.
    kept: Vec<Target>,
    /// Every app that was running when the solo began, or has started since.
    seen: Vec<String>,
}

impl MixerCraft {
    /// Start a solo, or end it when it is already on for this target. A solo of something else is
    /// ended first.
    pub(super) fn solo_step(&mut self, target: &str) -> Result<(), String> {
        let again = self.solo.as_ref().is_some_and(|s| s.target == target);
        self.end_solo()?;
        if again {
            return Ok(());
        }
        self.start_solo(target)
    }

    /// The Solo button on a mixer channel: solo it, or end the solo that has it.
    pub(super) fn toggle_channel_solo(&mut self, group: usize) -> Result<(), String> {
        let lit = self.is_soloed(group);
        self.end_solo()?;
        if lit {
            return Ok(());
        }
        let target = encode(self.engine.target(group));
        self.start_solo(&target)
    }

    /// The Solo button on a strip of a plugin's own page.
    pub(super) fn toggle_plugin_solo(&mut self, plugin: &str, channel: &str) -> Result<(), String> {
        let leaf = Target::Plugin {
            plugin_id: plugin.to_string(),
            assignment_id: channel.to_string(),
        };
        let lit = self.is_heard_by_solo(&leaf);
        self.end_solo()?;
        if lit {
            return Ok(());
        }
        self.start_solo(&encode(&leaf))
    }

    /// Whether this is one of the things being soloed.
    pub(super) fn is_heard_by_solo(&self, leaf: &Target) -> bool {
        self.solo.as_ref().is_some_and(|s| s.kept.contains(leaf))
    }

    /// Whether this was muted by the solo that is on.
    pub(super) fn is_muted_by_solo(&self, leaf: &Target) -> bool {
        self.solo.as_ref().is_some_and(|s| s.muted.contains(leaf))
    }

    /// Whether everything the channel has is being soloed.
    pub(super) fn is_soloed(&self, group: usize) -> bool {
        let leaves = self.present_leaves(group);
        self.solo
            .as_ref()
            .is_some_and(|s| !leaves.is_empty() && leaves.iter().all(|l| s.kept.contains(l)))
    }

    /// Whether the channel is quiet because something else is soloed.
    pub(super) fn is_silenced_by_solo(&self, group: usize) -> bool {
        let leaves = self.present_leaves(group);
        self.solo
            .as_ref()
            .is_some_and(|s| !leaves.is_empty() && leaves.iter().all(|l| s.muted.contains(l)))
    }

    /// Whether a solo of apps means this app should be quiet.
    pub(super) fn solo_silences(&self, app: &Target) -> bool {
        self.solo.as_ref().is_some_and(|s| {
            !s.kept.contains(app) && s.kept.iter().any(|k| matches!(k, Target::Session(_)))
        })
    }

    /// An app that starts while another app is soloed is muted with the rest.
    pub(super) fn mute_new_apps_during_solo(&mut self) {
        let Some(solo) = &self.solo else {
            return;
        };
        let new: Vec<String> = self
            .sessions
            .iter()
            .filter(|s| !solo.seen.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        for id in new {
            let app = Target::Session(id.clone());
            let mute = self.solo_silences(&app) && !self.muted_of(&app);
            if mute && let Err(e) = self.set_leaf_mute(&app, true) {
                crate::log_warn!("Couldn't mute {id} for the solo. Details: {e}");
                continue;
            }
            if let Some(solo) = &mut self.solo {
                solo.seen.push(id);
                if mute {
                    solo.muted.push(app);
                }
            }
        }
    }

    /// Mute everything of the same kind as `target`, except `target` itself.
    fn start_solo(&mut self, target: &str) -> Result<(), String> {
        let mut keep = self.leaves(&decode(target));
        keep.retain(|l| !self.is_missing(l));
        if keep.is_empty() {
            return Err("There is nothing to solo: that app or device isn't available".into());
        }
        let mut others: Vec<Target> = Vec::new();
        for leaf in &keep {
            for other in self.peers(leaf) {
                if !keep.contains(&other) && !others.contains(&other) {
                    others.push(other);
                }
            }
        }
        // What is kept must be heard.
        for leaf in &keep {
            self.set_leaf_mute(leaf, false)?;
        }
        others.retain(|o| !self.muted_of(o));
        for other in &others {
            self.set_leaf_mute(other, true)?;
        }
        self.solo = Some(Solo {
            target: target.to_string(),
            muted: others,
            kept: keep,
            seen: self.sessions.iter().map(|s| s.id.clone()).collect(),
        });
        Ok(())
    }

    /// Unmute what a solo muted. Does nothing when no solo is on.
    pub(super) fn end_solo(&mut self) -> Result<(), String> {
        let Some(solo) = self.solo.take() else {
            return Ok(());
        };
        let mut problem = Ok(());
        // A closed app gets its own settings back when it starts again.
        let here: Vec<&Target> = solo.muted.iter().filter(|l| !self.is_missing(l)).collect();
        for leaf in here {
            // Carry on past a failure: everything that can be unmuted should be.
            if let Err(e) = self.set_leaf_mute(leaf, false) {
                problem = Err(e);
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
