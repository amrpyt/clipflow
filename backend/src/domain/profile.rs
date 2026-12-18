//! Reusable channel & production automation profile models.

use serde::{Deserialize, Serialize};

use crate::domain::clip::QualityPreset;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::hook_intro::HookIntroConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SilencePresetKind {
    #[default]
    Auto,
    Fast,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScheduleMode {
    #[default]
    Now,
    DailySlot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileAutoPublish {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_privacy")]
    pub privacy_status: String,
    #[serde(default)]
    pub schedule_mode: ScheduleMode,
    #[serde(default = "default_daily_hour")]
    pub daily_hour: String,
    #[serde(default)]
    pub default_description: String,
    #[serde(default)]
    pub default_tags: Vec<String>,
    #[serde(default = "default_true")]
    pub delete_local_after_upload: bool,
}

fn default_privacy() -> String {
    "unlisted".into()
}

fn default_daily_hour() -> String {
    "20:00".into()
}

fn default_true() -> bool {
    true
}

impl Default for ProfileAutoPublish {
    fn default() -> Self {
        Self {
            enabled: false,
            privacy_status: default_privacy(),
            schedule_mode: ScheduleMode::Now,
            daily_hour: default_daily_hour(),
            default_description: String::new(),
            default_tags: Vec::new(),
            delete_local_after_upload: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationProfile {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub template_id: Option<String>,
    #[serde(default)]
    pub quality: QualityPreset,
    #[serde(default)]
    pub silence_preset: SilencePresetKind,
    #[serde(default)]
    pub hook_intro: HookIntroConfig,
    #[serde(default)]
    pub auto_publish: ProfileAutoPublish,
    #[serde(default)]
    pub updated_at: String,
}

impl AutomationProfile {
    pub fn validate(&self) -> AppResult<()> {
        let trimmed = self.name.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 80 {
            return Err(DomainError::InvalidInput(
                "اسم البروفايل مطلوب (حتى 80 حرفاً)".into(),
            ));
        }
        if !matches!(
            self.auto_publish.privacy_status.as_str(),
            "private" | "unlisted" | "public"
        ) {
            return Err(DomainError::InvalidInput(
                "خصوصية النشر يجب أن تكون private أو unlisted أو public".into(),
            ));
        }
        let parts: Vec<&str> = self.auto_publish.daily_hour.trim().split(':').collect();
        let valid_hour = parts.len() == 2
            && parts[0].parse::<u32>().is_ok_and(|h| h < 24)
            && parts[1].parse::<u32>().is_ok_and(|m| m < 60);
        if !valid_hour {
            return Err(DomainError::InvalidInput(
                "ساعة الجدولة اليومية غير صحيحة (مثال: 20:00)".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::repository::StorePort;

    fn sample_profile(name: &str, is_default: bool) -> AutomationProfile {
        AutomationProfile {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            is_default,
            account_id: Some("acc-1".into()),
            template_id: None,
            quality: QualityPreset::Mp41080,
            silence_preset: SilencePresetKind::Fast,
            hook_intro: HookIntroConfig::default(),
            auto_publish: ProfileAutoPublish {
                enabled: true,
                privacy_status: "public".into(),
                schedule_mode: ScheduleMode::DailySlot,
                daily_hour: "20:00".into(),
                default_description: "وصف افتراضي".into(),
                default_tags: vec!["كليبس".into()],
                delete_local_after_upload: true,
            },
            updated_at: crate::domain::time::utc_now_rfc3339(),
        }
    }

    #[test]
    fn sqlite_profiles_crud_enforces_single_default_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let store =
            crate::adapters::sqlite_store::SqliteStore::open(&dir.path().join("test.db")).unwrap();
        let p1 = sample_profile("مناظرات 16:9", true);
        p1.validate().unwrap();
        store.upsert_profile(&p1).unwrap();
        let p2 = sample_profile("شورتس 9:16", true);
        store.upsert_profile(&p2).unwrap();

        let list = store.list_profiles().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list.iter().filter(|p| p.is_default).count(), 1);
        assert!(list.iter().find(|p| p.id == p2.id).unwrap().is_default);
        assert!(!list.iter().find(|p| p.id == p1.id).unwrap().is_default);

        store.delete_profile(&p2.id).unwrap();
        assert_eq!(store.list_profiles().unwrap().len(), 1);
    }

    #[test]
    fn profile_validation_rejects_bad_name_or_hour() {
        let mut bad = sample_profile("   ", false);
        assert!(bad.validate().is_err());
        bad.name = "Valid".into();
        bad.auto_publish.daily_hour = "25:99".into();
        assert!(bad.validate().is_err());
    }
}
