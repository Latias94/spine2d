use super::*;
use crate::Error;
/// Active skin attached to a [`Skeleton`], supporting both named skins from [`SkeletonData`]
/// and runtime mix-and-match custom skins via [`Arc<SkinData>`].
#[derive(Clone, Debug, Default)]
pub enum ActiveSkin {
    /// No explicitly selected skin. Attachment lookup can still use the default skin.
    #[default]
    None,
    /// Skin selected by its index in [`SkeletonData::skins`].
    Named(usize),
    /// Shared runtime skin, such as one assembled from multiple asset skins.
    Custom(Arc<SkinData>),
}
impl Skeleton {
    pub(crate) fn active_skin_ref(&self) -> Option<&SkinData> {
        match &self.active_skin {
            ActiveSkin::None => None,
            ActiveSkin::Named(idx) => self.data.skins.get(*idx),
            ActiveSkin::Custom(skin) => Some(skin.as_ref()),
        }
    }

    pub(crate) fn fallback_default_skin_ref(&self) -> Option<&SkinData> {
        match &self.active_skin {
            ActiveSkin::Named(idx) if Some(*idx) == self.data.default_skin => None,
            _ => self.data.default_skin(),
        }
    }

    /// Borrows the explicitly selected skin, if any.
    pub fn skin(&self) -> Option<&SkinData> {
        self.active_skin_ref()
    }

    /// Returns the skin selection as an asset index, custom skin, or empty selection.
    pub fn active_skin(&self) -> &ActiveSkin {
        &self.active_skin
    }

    /// Sets the active skin by name from [`SkeletonData::skins`] and refreshes the update order.
    /// Returns [`Error::UnknownSkin`] if the name is absent.
    pub fn set_skin(&mut self, skin_name: &str) -> Result<(), Error> {
        let Some(new_idx) = self.data.find_skin_index(skin_name) else {
            return Err(Error::UnknownSkin {
                name: skin_name.to_string(),
            });
        };
        if matches!(self.active_skin, ActiveSkin::Named(idx) if idx == new_idx) {
            return Ok(());
        }
        self.apply_skin_transition(ActiveSkin::Named(new_idx));
        Ok(())
    }

    /// Clears the active skin (falling back to the default skin for attachment lookups).
    pub fn clear_skin(&mut self) {
        if matches!(self.active_skin, ActiveSkin::None) {
            return;
        }
        self.apply_skin_transition(ActiveSkin::None);
    }

    /// Activates a shared runtime skin assembled with methods such as [`SkinData::add_skin`].
    ///
    /// Rejects skins bound to a different [`crate::SkeletonDataId`].
    pub fn set_custom_skin(&mut self, skin: Arc<SkinData>) -> Result<(), Error> {
        if let Some(id) = skin.skeleton_data_id()
            && id != self.data.id()
        {
            return Err(Error::SkeletonDataMismatch {
                context: "Skeleton::set_custom_skin",
            });
        }
        if matches!(&self.active_skin, ActiveSkin::Custom(cur) if Arc::ptr_eq(cur, &skin)) {
            return Ok(());
        }
        self.apply_skin_transition(ActiveSkin::Custom(skin));
        Ok(())
    }

    fn apply_skin_transition(&mut self, new_active: ActiveSkin) {
        let old_active = std::mem::replace(&mut self.active_skin, new_active);

        let new_skin_opt: Option<(Arc<str>, &SkinData)> = match &self.active_skin {
            ActiveSkin::None => None,
            ActiveSkin::Named(idx) => self
                .data
                .skins
                .get(*idx)
                .map(|s| (Arc::clone(s.name_arc()), s)),
            ActiveSkin::Custom(s) => Some((Arc::clone(s.name_arc()), s.as_ref())),
        };

        match old_active {
            ActiveSkin::None => {
                // Switching from no skin to a skin: apply setup attachment names from the new skin.
                if let Some((new_skin_name, new_skin)) = new_skin_opt {
                    let data = Arc::clone(&self.data);
                    for slot_index in 0..self.slots.len() {
                        let Some(setup_name) = data
                            .slots
                            .get(slot_index)
                            .and_then(|s| s.attachment_name_arc())
                        else {
                            continue;
                        };
                        if let Some(att) = new_skin.attachment_arc(slot_index, setup_name) {
                            let att = Arc::clone(att);
                            self.slots[slot_index].pose_mut().set_attachment_resolved(
                                Some(att),
                                Some(Arc::clone(setup_name)),
                                Some(Arc::clone(&new_skin_name)),
                            );
                        }
                    }
                }
            }
            old_skin_state => {
                // Switching skin -> skin: upstream `Skin::attachAll` replaces attachments that
                // came from the old skin with same-placeholder attachments from the new skin.
                let old_skin_ref: Option<&SkinData> = match &old_skin_state {
                    ActiveSkin::None => None,
                    ActiveSkin::Named(idx) => self.data.skins.get(*idx),
                    ActiveSkin::Custom(s) => Some(s.as_ref()),
                };
                if let (Some(old_skin), Some((new_skin_name, new_skin))) =
                    (old_skin_ref, new_skin_opt)
                {
                    for entry in old_skin.attachments() {
                        let slot_index = entry.slot_index();
                        if slot_index >= self.slots.len() {
                            continue;
                        }
                        let matches_old =
                            self.slots[slot_index].pose().attachment().is_some_and(|a| {
                                a.attachment_id() == entry.attachment().attachment_id()
                            });
                        if !matches_old {
                            continue;
                        }
                        if let Some(new_att) =
                            new_skin.attachment_arc(slot_index, entry.placeholder())
                        {
                            let new_att = Arc::clone(new_att);
                            let key = Arc::<str>::from(entry.placeholder());
                            self.slots[slot_index].pose_mut().set_attachment_resolved(
                                Some(new_att),
                                Some(key),
                                Some(Arc::clone(&new_skin_name)),
                            );
                        }
                    }
                }
            }
        }

        self.update_cache();
    }

    /// Resolves an attachment for `slot_index` and `attachment_name` from the active skin
    /// (falling back to the default skin).
    pub fn attachment(&self, slot_index: usize, attachment_name: &str) -> Option<&AttachmentData> {
        if attachment_name.is_empty() {
            return None;
        }
        if let Some(skin) = self.active_skin_ref()
            && let Some(att) = skin.attachment(slot_index, attachment_name)
        {
            return Some(att);
        }
        if let Some(def) = self.fallback_default_skin_ref()
            && let Some(att) = def.attachment(slot_index, attachment_name)
        {
            return Some(att);
        }
        None
    }

    pub(crate) fn resolve_attachment_arc(
        &self,
        slot_index: usize,
        attachment_name: &str,
    ) -> Option<(Arc<AttachmentData>, Arc<str>)> {
        if attachment_name.is_empty() {
            return None;
        }
        if let Some(skin) = self.active_skin_ref()
            && let Some(att) = skin.attachment_arc(slot_index, attachment_name)
        {
            return Some((Arc::clone(att), Arc::clone(skin.name_arc())));
        }
        if let Some(def) = self.fallback_default_skin_ref()
            && let Some(att) = def.attachment_arc(slot_index, attachment_name)
        {
            return Some((Arc::clone(att), Arc::clone(def.name_arc())));
        }
        None
    }

    /// Resolves an attachment by slot name and placeholder, checking the active skin then the
    /// default.
    pub fn attachment_by_slot_name(
        &self,
        slot_name: &str,
        attachment_name: &str,
    ) -> Option<&AttachmentData> {
        let slot_index = self.data.find_slot_index(slot_name)?;
        self.attachment(slot_index, attachment_name)
    }

    /// Resolves a placeholder against the active and default skins and sets it on the named slot.
    ///
    /// `None`, an empty name, or an unresolved placeholder clears the slot. Returns
    /// [`Error::UnknownSlot`] if `slot_name` does not exist.
    pub fn set_attachment(
        &mut self,
        slot_name: &str,
        attachment_name: Option<&str>,
    ) -> Result<(), Error> {
        let Some(slot_index) = self.data.find_slot_index(slot_name) else {
            return Err(Error::UnknownSlot {
                name: slot_name.to_string(),
            });
        };
        let key = attachment_name.filter(|s| !s.is_empty());
        self.set_slot_attachment_by_index(slot_index, key.map(Arc::<str>::from), false);
        Ok(())
    }

    /// Zero-allocation internal attachment setter used by `AttachmentTimeline` & `AnimationState`.
    pub(crate) fn set_slot_attachment_by_index(
        &mut self,
        slot_index: usize,
        attachment_name: Option<Arc<str>>,
        applied_pose: bool,
    ) {
        if slot_index >= self.slots.len() {
            return;
        }
        let Some(name) = attachment_name else {
            self.slots[slot_index]
                .pose_mut_for(applied_pose)
                .set_attachment_resolved(None, None, None);
            return;
        };
        if let Some((att, skin_name)) = self.resolve_attachment_arc(slot_index, &name) {
            self.slots[slot_index]
                .pose_mut_for(applied_pose)
                .set_attachment_resolved(Some(att), Some(name), Some(skin_name));
        } else {
            // Matching spine-cpp: resolving a missing attachment name yields NULL.
            self.slots[slot_index]
                .pose_mut_for(applied_pose)
                .set_attachment_resolved(None, None, None);
        }
    }
}
