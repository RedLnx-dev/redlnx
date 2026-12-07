// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

//! `job_policy`: per-stage consent and scheduling for background jobs. The
//! Governor's idle scheduler reads it; the Settings/job-panel UI writes it.
//!
//! Defaults (absent row): the non-ML stages (`previews`, `fingerprint:blake3`)
//! are enabled and idle-scheduled, needing no consent. The ML embedding stage is
//! enabled but manual: the content-search consent or the user sets it to idle,
//! and the idle scheduler then downloads the search model and indexes. The faces
//! stages are off and manual: the user's start turns one on.

use sqlx::FromRow;

use crate::error::Result;
use crate::store::Store;

/// When a stage is allowed to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobSchedule {
    /// Button only.
    Manual,
    /// Starts by itself when the app is idle (D-ii: communicated, not mute).
    Idle,
}

impl JobSchedule {
    fn from_db(value: &str) -> JobSchedule {
        match value {
            "idle" => JobSchedule::Idle,
            _ => JobSchedule::Manual,
        }
    }

    fn as_db(self) -> &'static str {
        match self {
            JobSchedule::Manual => "manual",
            JobSchedule::Idle => "idle",
        }
    }
}

/// One stage's policy row (defaults applied when the table has no row).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobPolicy {
    pub stage: String,
    pub enabled: bool,
    pub schedule: JobSchedule,
    #[serde(default)]
    pub user_paused: bool,
    pub rate: Option<i32>,
    pub scope: Option<String>,
    pub duty_cycle: Option<i32>,
}

impl JobPolicy {
    /// Built-in default for a stage key (absent row).
    pub fn default_for(stage: &str) -> JobPolicy {
        let faces = stage.starts_with(crate::face_queue::FACES_STAGE_PREFIX);
        let schedule = if faces
            || stage.starts_with("embedding")
            || stage.starts_with("auto_crop")
            || stage == crate::semantic::SEMANTIC_STAGE
            || stage == "catalog_backup"
        {
            JobSchedule::Manual
        } else {
            JobSchedule::Idle
        };
        JobPolicy {
            stage: stage.to_string(),
            enabled: !faces,
            schedule,
            user_paused: false,
            rate: None,
            scope: None,
            duty_cycle: None,
        }
    }
}

#[derive(FromRow)]
struct PolicyRow {
    stage: String,
    enabled: bool,
    schedule: String,
    user_paused: bool,
    rate: Option<i32>,
    scope: Option<String>,
    duty_cycle: Option<i32>,
}

impl From<PolicyRow> for JobPolicy {
    fn from(row: PolicyRow) -> JobPolicy {
        JobPolicy {
            schedule: JobSchedule::from_db(&row.schedule),
            stage: row.stage,
            enabled: row.enabled,
            user_paused: row.user_paused,
            rate: row.rate,
            scope: row.scope,
            duty_cycle: row.duty_cycle,
        }
    }
}

impl Store {
    /// The effective policy for one stage: stored row, or the built-in
    /// default when absent.
    pub async fn job_policy(&self, stage: &str) -> Result<JobPolicy> {
        let row: Option<PolicyRow> = sqlx::query_as(
            "SELECT stage, enabled, schedule, user_paused, rate, scope, duty_cycle \
             FROM job_policy WHERE stage = $1",
        )
        .bind(stage)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row
            .map(JobPolicy::from)
            .unwrap_or_else(|| JobPolicy::default_for(stage)))
    }

    /// Every stored policy row (stages with defaults-only have no row).
    pub async fn job_policy_list(&self) -> Result<Vec<JobPolicy>> {
        let rows: Vec<PolicyRow> = sqlx::query_as(
            "SELECT stage, enabled, schedule, user_paused, rate, scope, duty_cycle \
             FROM job_policy ORDER BY stage",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(JobPolicy::from).collect())
    }

    /// Upsert one stage's policy.
    pub async fn job_policy_set(&self, policy: &JobPolicy) -> Result<()> {
        sqlx::query(
            "INSERT INTO job_policy (stage, enabled, schedule, user_paused, rate, scope, duty_cycle) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (stage) DO UPDATE SET enabled = EXCLUDED.enabled, \
                 schedule = EXCLUDED.schedule, user_paused = EXCLUDED.user_paused, \
                 rate = EXCLUDED.rate, \
                 scope = EXCLUDED.scope, duty_cycle = EXCLUDED.duty_cycle",
        )
        .bind(&policy.stage)
        .bind(policy.enabled)
        .bind(policy.schedule.as_db())
        .bind(policy.user_paused)
        .bind(policy.rate)
        .bind(&policy.scope)
        .bind(policy.duty_cycle)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn job_policy_set_user_paused(&self, stage: &str, user_paused: bool) -> Result<()> {
        let defaults = JobPolicy::default_for(stage);
        sqlx::query(
            "INSERT INTO job_policy (stage, enabled, schedule, user_paused) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (stage) DO UPDATE SET user_paused = EXCLUDED.user_paused",
        )
        .bind(stage)
        .bind(defaults.enabled)
        .bind(defaults.schedule.as_db())
        .bind(user_paused)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
