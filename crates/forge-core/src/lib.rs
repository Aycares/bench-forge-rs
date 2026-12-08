pub mod diff;
pub mod error;
pub mod task;

pub use diff::{is_test_file, split_unified_diff, SplitDiff};
pub use error::{ForgeError, ForgeResult};
pub use task::{
    Language, TaskCandidate, TestFramework, TestOutcomeMap, TestStatus, VerificationReport,
    VerifiedTask,
};
