mod compute;
#[cfg(test)]
mod compute_tests;
mod workspace;
#[cfg(test)]
mod workspace_tests;

pub use compute::{
    CeilingOmitReason, CeilingWarning, PathOmitted, TrustedCeiling, compute_trusted_ceiling,
    compute_trusted_ceiling_with,
};
pub use workspace::{
    DeviceFn, ResolverInputs, Workspace, WorkspaceResolution, WorkspaceUnresolvedReason,
    resolve_workspace, resolve_workspace_with,
};
