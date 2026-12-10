pub mod core;
mod cwd;
pub mod git_target;
#[cfg(test)]
mod git_target_plan_cd_tests;
#[cfg(test)]
mod git_target_plan_tests;
pub mod prepare;
mod restore_first;
#[cfg(test)]
mod restore_first_tests;
pub mod types;

pub use cwd::CwdState;
pub use git_target::{GitTarget, GitTargetPlan, GitTargetUnresolved};

pub use core::plan_with_context_async;
pub use prepare::{PreparedPlanner, prepare_planner, setup_failure_from_runtime_error};
pub use types::disposition;
pub use types::{
    DecisionContext, ExecutionDisposition, InterceptionPlan, PlanningOutcome, PlanningRequest,
    SetupFailurePlan, SnapshotPlan,
};
