//! Native fields used by both the UI catalog and the runtime.
use crate::SkillStatSetRecord;

pub const DEMON_DAMAGE: &str = "demon_form_spell_damage_+%_final_per_stack";
pub const WARCRY_STEP: &str = "warcry_empowers_per_X_monster_power";
pub const WOLF_MARK: &str = "skill_wolf_mark_damage_taken_+%_per_nearby_enemy";
pub const FREEZING_MARK: &str = "freezing_mark_damage_buff_damage_%_to_gain_as_cold";
pub const VOLTAIC_MARK: &str = "thaumaturgist_mark_damage_buff_damage_%_to_gain_as_lightning";
pub const SNIPERS_MARK: &str = "enemy_additional_critical_strike_multiplier_against_self";
pub const ASSASSINS_MARK: &str = "apply_X_critical_weakness_when_your_marks_activate";
pub const BLOODHOUNDS_MARK: &str = "hunters_mark_%_of_max_threshold_to_trigger_explosion_on_death";
pub const TEMPEST: &str = "mana_tempest_effects_linger_X_ms";
pub const POWER: &str = "elemental_power_buff_base_duration_ms";
pub const SIGIL: &str = "circle_of_power_max_stages";
pub const FROST_BOMB: &str = "active_skill_all_elemental_exposure_magnitude";
pub const ROD: &str = "electrocuting_arrow_%_damage_gained_as_extra_lightning_on_debuffed_target";
pub const DRENCHED: &str = "thunderstorm_wet_debuff_hit_damage_freeze_multiplier_+%_final";

pub fn has_ci(xs: &[String], k: &str) -> bool {
    xs.iter().any(|x| x.eq_ignore_ascii_case(k))
}

impl SkillStatSetRecord {
    pub fn empowering_cry(&self) -> bool {
        self.constant(WARCRY_STEP) > 0.
            && self.skill_types.iter().any(|t| t == "Duration")
            && !self.skill_types.iter().any(|t| t == "Hit")
    }

    pub fn supported_mark(&self) -> bool {
        self.skill_types.iter().any(|t| t == "Mark")
            && ([WOLF_MARK, FREEZING_MARK, VOLTAIC_MARK, SNIPERS_MARK]
                .iter()
                .any(|id| self.constant(id) > 0.)
                || self
                    .quality_stats
                    .iter()
                    .any(|(id, v)| id == SNIPERS_MARK && *v > 0))
    }

    pub fn spell_buff(&self) -> bool {
        self.constant_stats
            .iter()
            .any(|(id, v)| *v > 0. && matches!(id.as_str(), TEMPEST | POWER | SIGIL))
    }

    pub fn target_effect(&self) -> Option<&'static str> {
        [FROST_BOMB, ROD, DRENCHED]
            .into_iter()
            .find(|id| self.constant(id) > 0.)
    }
}
