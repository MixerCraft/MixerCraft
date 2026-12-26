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
        let keep = self.leaves(&decode(target));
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
        });
        Ok(())
    }

    /// Unmute what a solo muted. Does nothing when no solo is on.
    pub(super) fn end_solo(&mut self) -> Result<(), String> {
        let Some(solo) = self.solo.take() else {
            return Ok(());
        };
        let mut problem = Ok(());
        for leaf in &solo.muted {
            // Carry on past a failure: everything that can be unmuted should be.
            if let Err(e) = self.set_leaf_mute(leaf, false) {
                problem = Err(e);
            }
        }
        problem
    }

    /// The other things of the same kind as `leaf`: other apps, other devices pointing the same
    /// way, other monitors, or a plugin's other channels in the same sub-menu.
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
                ids.iter()
                    .zip(&places)
                    // A light's colour knobs have no switch of their own, so only its
                    // brightness channel stands for it.
                    .filter(|(id, place)| {
                        place.path == places[own].path
                            && (!p.is_light_channel(id) || id.ends_with(":bri"))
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
